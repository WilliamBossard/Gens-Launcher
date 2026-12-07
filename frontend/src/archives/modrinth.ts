import { store } from "../store.js";
import { existsSafe, hideLoading, isValidVersionId, nextAvailableInstanceName, safeDir, safeWriteJSONAsync, showLoading, showToast, t, updateLoadingPercent, yieldUI } from "../utils";
import { fsUtils, getBootInfo, ipcInvoke, ipcOn, pathUtils } from "../tauri/client";
import { checkAchievement } from "../achievements";
import { renderUI, updateIconCache } from "../ui/InstancesUI";
import { writeInstanceMetaForCloud } from "../launch/launchUI";

let _doMrPackUpdate: (...args: any[]) => any = () => {};
export function doMrPackUpdate(...args: any[]): any {
    return _doMrPackUpdate(...args);
}
let _handleMrPackImport: (...args: any[]) => any = () => {};
export function handleMrPackImport(...args: any[]): any {
    return _handleMrPackImport(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

async function ensureZipInSandbox(zipPath: string): Promise<{ path: string; isTemp: boolean }> {
    const resolved = path.resolve(zipPath);
    const sandboxRoot = path.resolve(store.dataDir);
    const sep = (path as unknown as { sep?: string }).sep || (resolved.includes("/") ? "/" : "\\");
    const isWin = getBootInfo().platform === "win32";
    const r = isWin ? resolved.toLowerCase() : resolved;
    const s = isWin ? sandboxRoot.toLowerCase() : sandboxRoot;
    const isInSandbox = r.startsWith(s + (s.endsWith(sep) ? "" : sep)) || r === s;
    if (isInSandbox) return { path: zipPath, isTemp: false };
    const destName = "temp_mrpack_import_" + Date.now() + ".mrpack";
    const res = await ipcInvoke("copy-file-to-sandbox", { srcPath: zipPath, destName });
    if (!res?.success) {
        throw new Error((res?.error) || "Impossible de copier le fichier dans le sandbox.");
    }
    return { path: res.destPath, isTemp: true };
}

async function downloadMrpackFilesViaRust(
    instDir: string,
    files: any[],
    blockedRoots: string[],
): Promise<{ downloaded: number; failed: number; total: number }> {
    const filtered = (Array.isArray(files) ? files : []).filter((f) => !(f.env && f.env.client === "unsupported"));
    const total = filtered.length;
    const progressId = `mrpack_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
    showLoading(`${t("msg_dl_mods_pack", "Téléchargement des mods")} (0/${total})...`, 0);
    const unsub = ipcOn("download-progress", (ev: any) => {
        if (!ev || ev.progressId !== progressId) return;
        const done = Number(ev.done || 0);
        const tot = Number(ev.total || total);
        const pct = Number(ev.percent ?? (tot > 0 ? Math.round((done / tot) * 100) : 100));
        updateLoadingPercent(pct, `${t("msg_dl_mods_pack", "Téléchargement des mods")} (${done}/${tot})...`);
    });
    try {
        const res = await ipcInvoke("download-mrpack-files", {
            instDir,
            files: filtered,
            blockedRoots,
            progressId,
        });
        return {
            downloaded: Number(res?.downloaded || 0),
            failed: Number(res?.failed || 0),
            total: Number(res?.total || total),
        };
    } finally {
        if (typeof unsub === "function") unsub();
    }
}

export function setup(): void {
    _doMrPackUpdate = async (packPath: string, inst: any) => {
        showLoading(t("msg_extract", "Extraction..."), 0);
        await yieldUI();
        const tempExtractDir = path.join(store.dataDir, "temp_mrpack_" + Date.now());
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        try {
            const sandboxZip = await ensureZipInSandbox(packPath);
            let exRes: any;
            try {
                exRes = await ipcInvoke("extract-zip", { zipPath: sandboxZip.path, destDir: tempExtractDir });
            } finally {
                if (sandboxZip.isTemp) {
                    try {
                        await fs.promises.unlink(sandboxZip.path);
                    } catch (_) {}
                }
            }
            if (exRes && !exRes.success) throw new Error(exRes.error || "Erreur extraction ZIP");
            const indexPath = path.join(tempExtractDir, "modrinth.index.json");
            if (!(await existsSafe(indexPath))) throw new Error(t("msg_err_mrpack_invalid", "Ce n'est pas un fichier .mrpack valide."));
            const index = JSON.parse(await fs.promises.readFile(indexPath, "utf8"));
            const rawMcVer = String(index?.dependencies?.minecraft || "").trim();
            if (!isValidVersionId(rawMcVer)) {
                throw new Error(t("msg_err_mrpack_invalid", "Version Minecraft invalide dans modrinth.index.json."));
            }
            const prevVersion = inst.version;
            const prevLoader = inst.loader;
            const prevLoaderVer = inst.loaderVersion;
            let nextLoader = "vanilla";
            let nextLoaderVer = "";
            if (index.dependencies["fabric-loader"]) { nextLoader = "fabric"; nextLoaderVer = String(index.dependencies["fabric-loader"]).trim(); }
            else if (index.dependencies["quilt-loader"]) { nextLoader = "quilt"; nextLoaderVer = String(index.dependencies["quilt-loader"]).trim(); }
            else if (index.dependencies.forge) { nextLoader = "forge"; nextLoaderVer = String(index.dependencies.forge).trim(); }
            else if (index.dependencies.neoforge) { nextLoader = "neoforge"; nextLoaderVer = String(index.dependencies.neoforge).trim(); }
            if (nextLoaderVer && !isValidVersionId(nextLoaderVer)) {
                throw new Error(t("msg_err_mrpack_invalid", "Version de loader invalide dans modrinth.index.json."));
            }
            inst.version = rawMcVer;
            inst.loader = nextLoader;
            inst.loaderVersion = nextLoaderVer;

            const modsDir = path.join(instDir, "mods");
            const modsBackupDir = path.join(instDir, `.mods_backup_${Date.now()}`);
            let hasModsBackup = false;
            if (await existsSafe(modsDir)) {
                await fs.promises.rename(modsDir, modsBackupDir);
                hasModsBackup = true;
            }
            await fs.promises.mkdir(modsDir, { recursive: true });
            const BLOCKED_OVERRIDE_ROOTS = ["saves", "resourcepacks", "gens", "instance.json", "instance.lock"];
            const processOverrides = async (folderName: string) => {
                await ipcInvoke("copy-filtered-overrides", {
                    srcDir: path.join(tempExtractDir, folderName),
                    destDir: instDir,
                    blockedNames: BLOCKED_OVERRIDE_ROOTS,
                });
            };
            try {
                await processOverrides("overrides");
                await processOverrides("client-overrides");
                const { failed: failedCount } = await downloadMrpackFilesViaRust(instDir, index.files, BLOCKED_OVERRIDE_ROOTS);
                if (failedCount > 0) {
                    throw new Error(`${failedCount} fichier(s) du modpack ont échoué à la vérification ou au téléchargement.`);
                }
                if (hasModsBackup) {
                    await fs.promises.rm(modsBackupDir, { recursive: true, force: true }).catch(() => {});
                }
            } catch (updateErr) {
                inst.version = prevVersion;
                inst.loader = prevLoader;
                inst.loaderVersion = prevLoaderVer;
                if (hasModsBackup && (await existsSafe(modsBackupDir))) {
                    await fs.promises.rm(modsDir, { recursive: true, force: true }).catch(() => {});
                    await fs.promises.rename(modsBackupDir, modsDir).catch(() => {});
                }
                throw updateErr;
            }
            inst._localConfigUpdatedAt = Date.now();
            try {
                await fs.promises.writeFile(path.join(instDir, "instance.json"), JSON.stringify(inst, null, 2));
            } catch (e: any) {
                if (e && e.code !== "ENOENT") console.warn("Ignored error in modrinth.ts:", e);
            }
            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            await writeInstanceMetaForCloud(inst, { preserveTimestamp: true });
            await updateIconCache(inst);
            showToast(t("msg_modpack_updated", "Modpack mis à jour avec succès !"), "success");
        } catch (err: any) {
            showToast(t("msg_err_mrpack", "Erreur Modpack : ") + err.message, "error");
        } finally {
            try {
                if (await existsSafe(tempExtractDir)) await fs.promises.rm(tempExtractDir, { recursive: true, force: true });
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in modrinth.ts:", _);
            }
            hideLoading();
            renderUI();
        }
    };

    _handleMrPackImport = async (
        packPath: string,
        projectId: string | null = null,
        updateTargetInstIdx: number | null = null,
        versionNumber: string | null = null,
    ) => {
        showLoading(t("msg_extract", "Extraction..."), 0);
        await yieldUI();
        const tempExtractDir = path.join(store.dataDir, "temp_mrpack_" + Date.now());
        try {
            const sandboxZip = await ensureZipInSandbox(packPath);
            let exRes: any;
            try {
                exRes = await ipcInvoke("extract-zip", { zipPath: sandboxZip.path, destDir: tempExtractDir });
            } finally {
                if (sandboxZip.isTemp) {
                    try {
                        await fs.promises.unlink(sandboxZip.path);
                    } catch (_) {}
                }
            }
            if (exRes && !exRes.success) throw new Error(exRes.error || "Erreur extraction ZIP");
            const indexPath = path.join(tempExtractDir, "modrinth.index.json");
            if (!(await existsSafe(indexPath))) {
                throw new Error(t("msg_err_mrpack_invalid", "Ce n'est pas un fichier .mrpack valide (modrinth.index.json manquant)."));
            }
            const index = JSON.parse(await fs.promises.readFile(indexPath, "utf8"));
            const packName = index.name || t("lbl_modpack_imported", "Modpack Importé");
            const mcVer = String(index?.dependencies?.minecraft || "").trim();
            if (!isValidVersionId(mcVer)) {
                throw new Error(t("msg_err_mrpack_invalid", "Version Minecraft invalide dans modrinth.index.json."));
            }
            let loaderType = "vanilla";
            let loaderVer = "";
            if (index.dependencies["fabric-loader"]) { loaderType = "fabric"; loaderVer = String(index.dependencies["fabric-loader"]).trim(); }
            else if (index.dependencies["quilt-loader"]) { loaderType = "quilt"; loaderVer = String(index.dependencies["quilt-loader"]).trim(); }
            else if (index.dependencies.forge) { loaderType = "forge"; loaderVer = String(index.dependencies.forge).trim(); }
            else if (index.dependencies.neoforge) { loaderType = "neoforge"; loaderVer = String(index.dependencies.neoforge).trim(); }
            if (loaderVer && !isValidVersionId(loaderVer)) {
                throw new Error(t("msg_err_mrpack_invalid", "Version de loader invalide dans modrinth.index.json."));
            }
            let finalName = packName;
            let modsBackupDir: string | null = null;
            if (updateTargetInstIdx !== null) {
                finalName = store.allInstances[updateTargetInstIdx].name;
                const targetDir = path.join(store.instancesRoot, safeDir(finalName));
                const modsDir = path.join(targetDir, "mods");
                if (await existsSafe(modsDir)) {
                    modsBackupDir = path.join(targetDir, `.mods_backup_${Date.now()}`);
                    await fs.promises.rename(modsDir, modsBackupDir);
                }
            } else {
                finalName = nextAvailableInstanceName(packName);
            }
            let newInst: any;
            let prevInstMeta: { version: any; loader: any; loaderVersion: any; modrinthId: any; modpackVersion: any } | null = null;
            if (updateTargetInstIdx !== null) {
                newInst = store.allInstances[updateTargetInstIdx];
                prevInstMeta = {
                    version: newInst.version,
                    loader: newInst.loader,
                    loaderVersion: newInst.loaderVersion,
                    modrinthId: newInst.modrinthId,
                    modpackVersion: newInst.modpackVersion,
                };
                newInst.version = mcVer;
                newInst.loader = loaderType;
                newInst.loaderVersion = loaderVer;
            } else {
                newInst = {
                    name: finalName,
                    version: mcVer,
                    loader: loaderType,
                    loaderVersion: loaderVer,
                    ram: store.globalSettings.defaultRam.toString(),
                    javaPath: "",
                    jvmArgs: "",
                    jvmProfile: "none",
                    sessionHistory: [],
                    notes: "Modpack: " + packName,
                    icon: "",
                    resW: "",
                    resH: "",
                    playTime: 0,
                    lastPlayed: 0,
                    group: t("opt_modpack", "Modpacks"),
                    servers: [],
                    backupMode: "none",
                    backupLimit: 5,
                };
            }
            if (projectId) newInst.modrinthId = projectId;
            if (versionNumber) newInst.modpackVersion = versionNumber;
            const instDir = path.join(store.instancesRoot, safeDir(finalName));
            if (!(await existsSafe(instDir))) await fs.promises.mkdir(instDir, { recursive: true });
            const BLOCKED_OVERRIDE_ROOTS = ["saves", "resourcepacks", "gens", "instance.json", "instance.lock"];
            const processOverrides = async (folderName: string) => {
                await ipcInvoke("copy-filtered-overrides", {
                    srcDir: path.join(tempExtractDir, folderName),
                    destDir: instDir,
                    blockedNames: BLOCKED_OVERRIDE_ROOTS,
                });
            };
            await processOverrides("overrides");
            await processOverrides("client-overrides");
            const { failed: failedCount } = await downloadMrpackFilesViaRust(instDir, index.files, BLOCKED_OVERRIDE_ROOTS);
            if (failedCount > 0 && updateTargetInstIdx !== null && modsBackupDir && (await existsSafe(modsBackupDir))) {
                if (prevInstMeta) Object.assign(newInst, prevInstMeta);
                const modsDir = path.join(instDir, "mods");
                await fs.promises.rm(modsDir, { recursive: true, force: true }).catch(() => {});
                await fs.promises.rename(modsBackupDir, modsDir).catch(() => {});
                throw new Error(`${failedCount} fichier(s) du modpack ont échoué au téléchargement.`);
            }
            if (modsBackupDir && (await existsSafe(modsBackupDir))) {
                await fs.promises.rm(modsBackupDir, { recursive: true, force: true }).catch(() => {});
            }
            const defaultOpt = path.join(store.dataDir, "default_options.txt");
            const instOpt = path.join(instDir, "options.txt");
            if ((await existsSafe(defaultOpt)) && !(await existsSafe(instOpt))) {
                try {
                    await fs.promises.copyFile(defaultOpt, instOpt);
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in modrinth.ts:", e);
                }
            }
            if (updateTargetInstIdx === null) {
                store.allInstances.push(newInst);
                store.globalSettings.totalInstancesCreated = (store.globalSettings.totalInstancesCreated || 0) + 1;
            }
            newInst._localConfigUpdatedAt = Date.now();
            await updateIconCache(newInst);
            try {
                await fs.promises.writeFile(path.join(instDir, "instance.json"), JSON.stringify(newInst, null, 2));
            } catch (e: any) {
                if (e && e.code !== "ENOENT") console.warn("Ignored error in modrinth.ts:", e);
            }
            safeWriteJSONAsync(store.settingsFile, store.globalSettings);
            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            await writeInstanceMetaForCloud(newInst, { preserveTimestamp: true });
            if (updateTargetInstIdx === null) {
                showToast(t("msg_mrpack_success", "Modpack installé avec succès !"), "success");
            }
            checkAchievement("modder");
            return { success: failedCount === 0, failedCount };
        } catch (err: any) {
            showToast(t("msg_err_mrpack", "Erreur Modpack : ") + err.message, "error");
            console.error(err);
            return { success: false, error: err?.message || String(err) };
        } finally {
            try {
                if (await existsSafe(tempExtractDir)) await fs.promises.rm(tempExtractDir, { recursive: true, force: true });
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in modrinth.ts:", _);
            }
            hideLoading();
            renderUI();
        }
    };
}
