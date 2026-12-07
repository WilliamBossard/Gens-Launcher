import { store } from "../store.js";
import { existsSafe, hideLoading, isPathInsideDir, isSafeIconDataUri, isValidVersionId, nextAvailableInstanceName, safeDir, safeWriteJSONAsync, showLoading, showToast, sysLog, t, updateLoadingPercent, yieldUI } from "../utils";
import { fsUtils, getBootInfo, ipcInvoke, ipcOn, pathUtils } from "../tauri/client";
import { checkAchievement } from "../achievements";
import { renderUI, updateIconCache } from "../ui/InstancesUI";
import { writeInstanceMetaForCloud } from "../launch/launchUI";
import { handlePrismImport } from "./prism";

let _doCurseForgeUpdate: (...args: any[]) => any = () => {};
export function doCurseForgeUpdate(...args: any[]): any {
    return _doCurseForgeUpdate(...args);
}
let _handleCurseForgeImport: (...args: any[]) => any = () => {};
export function handleCurseForgeImport(...args: any[]): any {
    return _handleCurseForgeImport(...args);
}
let _handleZipImport: (...args: any[]) => any = () => {};
export function handleZipImport(...args: any[]): any {
    return _handleZipImport(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

interface CurseForgeDownloadParams {
    filesToDownload: unknown[];
    apiKey: string;
    instDir: string;
    mcVersion: string;
    loaderType: string;
    onProgress?: (count: number, tot: number, safeName?: string) => void;
}

async function ensureZipInSandbox(zipPath: string): Promise<{ sandboxPath: string; wasCopied: boolean }> {
    const resolved = path.resolve(zipPath);
    const sandboxRoot = path.resolve(store.dataDir);
    const sep = (path as unknown as { sep?: string }).sep || (resolved.includes("/") ? "/" : "\\");
    const isWin = getBootInfo().platform === "win32";
    const r = isWin ? resolved.toLowerCase() : resolved;
    const s = isWin ? sandboxRoot.toLowerCase() : sandboxRoot;
    const isInSandbox = r.startsWith(s + (s.endsWith(sep) ? "" : sep)) || r === s;
    if (isInSandbox) return { sandboxPath: zipPath, wasCopied: false };
    const destName = "temp_cf_import_" + Date.now() + ".zip";
    const res = await ipcInvoke("copy-file-to-sandbox", { srcPath: zipPath, destName });
    if (!res?.success) throw new Error(res?.error || "Impossible de copier le fichier dans le sandbox.");
    return { sandboxPath: res.destPath, wasCopied: true };
}

async function detectLoaderFromFolder(instDir: string): Promise<{ loader: string; loaderVersion: string }> {
    try {
        const res = await ipcInvoke("detect-loader-from-folder", { instDir });
        if (res && typeof res.loader === "string") {
            return { loader: res.loader, loaderVersion: String(res.loaderVersion || "") };
        }
    } catch (e: unknown) {
        const msg = e instanceof Error ? e.message : String(e);
        sysLog(`[IMPORT] Détection loader échouée : ${msg}`, true);
    }
    return { loader: "vanilla", loaderVersion: "" };
}

export function getCurseForgeCdnUrls(fileId: unknown, fileName: string): string[] {
    if (!fileId || !fileName) return [];
    const id = Number(fileId);
    if (!Number.isFinite(id) || id <= 0) return [];
    const p1 = Math.floor(id / 1000);
    const p2 = id % 1000;
    const encName = encodeURIComponent(fileName);
    const urls = [
        `https://edge.forgecdn.net/files/${p1}/${p2}/${encName}`,
        `https://mediafilez.forgecdn.net/files/${p1}/${p2}/${encName}`,
    ];
    if (p2 < 100) {
        const p2Pad = String(p2).padStart(3, "0");
        urls.push(`https://edge.forgecdn.net/files/${p1}/${p2Pad}/${encName}`);
        urls.push(`https://mediafilez.forgecdn.net/files/${p1}/${p2Pad}/${encName}`);
    }
    return urls;
}

export function determineTargetFolder(fileName: string, projectClassId?: number): string {
    if (projectClassId === 6552) return "shaderpacks";
    if (projectClassId === 12) return "resourcepacks";
    if (projectClassId === 6) return "mods";
    if (!fileName) return "mods";
    const lower = String(fileName).toLowerCase();
    if (lower.endsWith(".jar")) return "mods";
    if (lower.endsWith(".zip")) {
        if (/shader|bsl|complementary|solas|makeup|chocapic|sildur|astralex|kappa|vanilla.*plus|nostalgia|rethinking/i.test(lower)) {
            return "shaderpacks";
        }
        return "resourcepacks";
    }
    return "mods";
}

async function downloadCurseForgeFiles({
    filesToDownload,
    apiKey,
    instDir,
    mcVersion,
    loaderType,
    onProgress,
}: CurseForgeDownloadParams): Promise<void> {
    const files = Array.isArray(filesToDownload) ? filesToDownload : [];
    const total = files.length;
    const progressId = `cf_${Date.now()}_${Math.random().toString(36).slice(2, 8)}`;
    const unsub = ipcOn("download-progress", (ev: unknown) => {
        const data = ev as { progressId?: string; done?: number; total?: number; fileName?: string } | null;
        if (!data || data.progressId !== progressId) return;
        if (onProgress) onProgress(Number(data.done || 0), Number(data.total || total), data.fileName || undefined);
    });
    try {
        await ipcInvoke("download-curseforge-files", {
            instDir,
            files,
            apiKey,
            mcVersion,
            loaderType,
            progressId,
        });
    } finally {
        if (typeof unsub === "function") unsub();
    }
}

export function setup(): void {
    _doCurseForgeUpdate = async (zipPath: string, inst: any) => {
        const apiKey = store.globalSettings.cfApiKey;
        if (!apiKey || apiKey.trim() === "") {
            showToast(t("msg_cf_api_req", "Clé API CurseForge manquante."), "error");
            return;
        }
        showLoading(t("msg_analyze_cf", "Analyse du Modpack CurseForge..."), 0);
        await yieldUI();
        let sandboxZip: string | null = null;
        let wasCopied = false;
        const tempExtractDir = path.join(store.dataDir, "temp_cf_" + Date.now());
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        try {
            ({ sandboxPath: sandboxZip, wasCopied } = await ensureZipInSandbox(zipPath));
            const exRes = await ipcInvoke("extract-zip", { zipPath: sandboxZip, destDir: tempExtractDir });
            if (exRes && !exRes.success) throw new Error(exRes.error || "Erreur extraction ZIP");
            const manifestText = await fs.promises.readFile(path.join(tempExtractDir, "manifest.json"), "utf8");
            const manifest = JSON.parse(manifestText);
            const cfMcVer = String(manifest?.minecraft?.version || "").trim();
            if (!isValidVersionId(cfMcVer)) {
                throw new Error(t("msg_err_import_invalid", "Version Minecraft invalide dans manifest.json."));
            }
            let cfLoader = "vanilla";
            let cfLoaderVer = "";
            if (manifest.minecraft.modLoaders && manifest.minecraft.modLoaders.length > 0) {
                const loaderString = String(manifest.minecraft.modLoaders[0].id || "").trim();
                if (loaderString.startsWith("forge-")) { cfLoader = "forge"; cfLoaderVer = loaderString.replace("forge-", ""); }
                else if (loaderString.startsWith("fabric-")) { cfLoader = "fabric"; cfLoaderVer = loaderString.replace("fabric-", ""); }
                else if (loaderString.startsWith("neoforge-")) { cfLoader = "neoforge"; cfLoaderVer = loaderString.replace("neoforge-", ""); }
                else if (loaderString.startsWith("quilt-")) { cfLoader = "quilt"; cfLoaderVer = loaderString.replace("quilt-", ""); }
            }
            if (cfLoaderVer && !isValidVersionId(cfLoaderVer)) {
                throw new Error(t("msg_err_import_invalid", "Version de loader invalide dans manifest.json."));
            }
            const prevCfVer = inst.version;
            const prevCfLoader = inst.loader;
            const prevCfLoaderVer = inst.loaderVersion;
            inst.version = cfMcVer;
            inst.loader = cfLoader;
            inst.loaderVersion = cfLoaderVer;
            const modsDir = path.join(instDir, "mods");
            const modsBackupDir = path.join(instDir, `.mods_backup_${Date.now()}`);
            let hasModsBackup = false;
            if (await existsSafe(modsDir)) {
                await fs.promises.rename(modsDir, modsBackupDir);
                hasModsBackup = true;
            }
            await fs.promises.mkdir(modsDir, { recursive: true });
            const BLOCKED_CF_OVERRIDES = ["saves", "resourcepacks", "manifest.json", "instance.json", "instance.lock", "gens"];
            try {
                const overridesDir = manifest.overrides || "overrides";
                const resolvedTempExtract = path.resolve(tempExtractDir);
                const srcOverrides = path.resolve(resolvedTempExtract, overridesDir);
                if (!isPathInsideDir(srcOverrides, resolvedTempExtract)) {
                    throw new Error("Chemin overrides invalide dans manifest.json (traversée bloquée).");
                }
                await ipcInvoke("copy-filtered-overrides", {
                    srcDir: srcOverrides,
                    destDir: instDir,
                    blockedNames: BLOCKED_CF_OVERRIDES,
                });
                const filesToDownload = Array.isArray(manifest.files) ? manifest.files : [];
                const total = filesToDownload.length;
                showLoading(t("msg_dl_mods_pack", "Téléchargement des mods") + ` (0/${total})...`, 0);
                await downloadCurseForgeFiles({
                    filesToDownload,
                    apiKey,
                    instDir,
                    mcVersion: inst.version,
                    loaderType: inst.loader,
                    onProgress: (count, tot) => {
                        updateLoadingPercent(
                            tot > 0 ? Math.round((count / tot) * 100) : 0,
                            t("msg_dl_mods_pack", "Téléchargement des mods") + ` (${count}/${tot})...`,
                        );
                    },
                });
                if (hasModsBackup) {
                    await fs.promises.rm(modsBackupDir, { recursive: true, force: true }).catch(() => {});
                }
            } catch (cfUpdErr) {
                inst.version = prevCfVer;
                inst.loader = prevCfLoader;
                inst.loaderVersion = prevCfLoaderVer;
                if (hasModsBackup && (await existsSafe(modsBackupDir))) {
                    await fs.promises.rm(modsDir, { recursive: true, force: true }).catch(() => {});
                    await fs.promises.rename(modsBackupDir, modsDir).catch(() => {});
                }
                throw cfUpdErr;
            }
            inst._localConfigUpdatedAt = Date.now();
            try {
                await fs.promises.writeFile(path.join(instDir, "instance.json"), JSON.stringify(inst, null, 2));
            } catch (e: any) {
                if (e && e.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", e);
            }
            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            await writeInstanceMetaForCloud(inst, { preserveTimestamp: true });
            showToast(t("msg_modpack_updated", "Modpack mis à jour avec succès !"), "success");
        } catch (err: any) {
            showToast(t("msg_err_cf_install", "Erreur Modpack CurseForge : ") + err.message, "error");
        } finally {
            try {
                if (wasCopied && sandboxZip && (await existsSafe(sandboxZip))) await fs.promises.unlink(sandboxZip);
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", _);
            }
            try {
                if (await existsSafe(tempExtractDir)) await fs.promises.rm(tempExtractDir, { recursive: true, force: true });
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", _);
            }
            hideLoading();
            renderUI();
        }
    };

    _handleCurseForgeImport = async (zipPath: string, manifestText: string | null = null) => {
        sysLog(`[IMPORT CF] Démarrage import Modpack CurseForge : ${zipPath}`);
        const apiKey = store.globalSettings.cfApiKey;
        if (!apiKey || apiKey.trim() === "") {
            showToast(t("msg_cf_api_req", "Clé API CurseForge manquante. Configurez-la dans les paramètres pour importer des modpacks CurseForge."), "error");
            return;
        }
        showLoading(t("msg_analyze_cf", "Analyse du Modpack CurseForge..."), 0);
        await yieldUI();
        let sandboxZip: string | null = null;
        let wasCopied = false;
        const tempExtractDir = path.join(store.dataDir, "temp_cf_import_" + Date.now());
        try {
            ({ sandboxPath: sandboxZip, wasCopied } = await ensureZipInSandbox(zipPath));
            let manifest: any;
            if (manifestText) {
                try {
                    manifest = JSON.parse(manifestText);
                } catch (_) {}
            }
            showLoading(t("msg_extract", "Extraction..."), 0);
            await yieldUI();
            const exRes = await ipcInvoke("extract-zip", { zipPath: sandboxZip, destDir: tempExtractDir });
            if (exRes && !exRes.success) throw new Error(exRes.error || "Erreur extraction ZIP");
            if (!manifest) {
                const text = await fs.promises.readFile(path.join(tempExtractDir, "manifest.json"), "utf8");
                manifest = JSON.parse(text);
            }
            if (!manifest?.minecraft) throw new Error(t("msg_err_import_invalid", "manifest.json invalide ou corrompu."));
            const mcVersion = String(manifest.minecraft.version || "").trim();
            if (!isValidVersionId(mcVersion)) {
                throw new Error(t("msg_err_import_invalid", "Version Minecraft invalide dans manifest.json."));
            }
            let loaderType = "vanilla";
            let loaderVersion = "";
            if (manifest.minecraft.modLoaders && manifest.minecraft.modLoaders.length > 0) {
                const loaderStr = String(manifest.minecraft.modLoaders[0].id || "").trim();
                if (loaderStr.startsWith("forge-")) { loaderType = "forge"; loaderVersion = loaderStr.replace("forge-", ""); }
                else if (loaderStr.startsWith("fabric-")) { loaderType = "fabric"; loaderVersion = loaderStr.replace("fabric-", ""); }
                else if (loaderStr.startsWith("neoforge-")) { loaderType = "neoforge"; loaderVersion = loaderStr.replace("neoforge-", ""); }
                else if (loaderStr.startsWith("quilt-")) { loaderType = "quilt"; loaderVersion = loaderStr.replace("quilt-", ""); }
            }
            if (loaderVersion && !isValidVersionId(loaderVersion)) {
                throw new Error(t("msg_err_import_invalid", "Version de loader invalide dans manifest.json."));
            }
            const packName = String(manifest.name || t("lbl_modpack_imported", "Modpack Importé")).substring(0, 128);
            const finalName = nextAvailableInstanceName(packName);
            const instDir = path.join(store.instancesRoot, safeDir(finalName));
            if (!(await existsSafe(instDir))) await fs.promises.mkdir(instDir, { recursive: true });
            const overridesDir = manifest.overrides || "overrides";
            const resolvedTempExtract = path.resolve(tempExtractDir);
            const srcOverrides = path.resolve(resolvedTempExtract, overridesDir);
            if (!isPathInsideDir(srcOverrides, resolvedTempExtract)) {
                throw new Error("Chemin overrides invalide dans manifest.json (traversée bloquée).");
            }
            const BLOCKED_CF_IMPORT_OVERRIDES = ["manifest.json", "instance.json", "instance.lock", "gens"];
            await ipcInvoke("copy-filtered-overrides", {
                srcDir: srcOverrides,
                destDir: instDir,
                blockedNames: BLOCKED_CF_IMPORT_OVERRIDES,
            });
            const filesToDownload = Array.isArray(manifest.files) ? manifest.files : [];
            const total = filesToDownload.length;
            showLoading(t("msg_dl_mods_pack", "Téléchargement des mods") + ` (0/${total})...`, 0);
            await yieldUI();
            await downloadCurseForgeFiles({
                filesToDownload,
                apiKey,
                instDir,
                mcVersion,
                loaderType,
                onProgress: (count, tot) => {
                    updateLoadingPercent(
                        tot > 0 ? Math.round((count / tot) * 100) : 0,
                        t("msg_dl_mods_pack", "Téléchargement des mods") + ` (${count}/${tot})...`,
                    );
                },
            });
            const newInst: any = {
                name: finalName,
                version: mcVersion,
                loader: loaderType,
                loaderVersion,
                ram: store.globalSettings.defaultRam ? store.globalSettings.defaultRam.toString() : "4096",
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
                _localConfigUpdatedAt: Date.now(),
            };
            store.allInstances.push(newInst);
            store.selectedInstanceIdx = store.allInstances.length - 1;
            await ipcInvoke("inject-default-instance-files", {
                instanceDir: instDir,
                overwrite: false,
                includeServers: false,
            }).catch(() => false);
            await updateIconCache(newInst);
            try {
                await fs.promises.writeFile(path.join(instDir, "instance.json"), JSON.stringify(newInst, null, 2));
            } catch (e: any) {
                if (e && e.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", e);
            }
            store.globalSettings.totalInstancesCreated = (store.globalSettings.totalInstancesCreated || 0) + 1;
            safeWriteJSONAsync(store.settingsFile, store.globalSettings);
            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            await writeInstanceMetaForCloud(newInst, { preserveTimestamp: true });
            if (store.allInstances.length >= 5 && checkAchievement) checkAchievement("architect");
            showToast(t("msg_install_success", "Installation réussie !"), "success");
        } catch (err: any) {
            sysLog("Erreur Import CurseForge : " + err.message, true);
            showToast(t("msg_err_cf_install", "Erreur Modpack CurseForge : ") + err.message, "error");
        } finally {
            try {
                if (wasCopied && sandboxZip && (await existsSafe(sandboxZip))) await fs.promises.unlink(sandboxZip);
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", _);
            }
            try {
                if (await existsSafe(tempExtractDir)) await fs.promises.rm(tempExtractDir, { recursive: true, force: true });
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", _);
            }
            hideLoading();
            renderUI();
        }
    };

    _handleZipImport = async (zipPath: string) => {
        sysLog(`[IMPORT] Démarrage import ZIP : ${zipPath}`);
        showLoading(t("msg_extract", "Extraction..."), 0);
        await yieldUI();
        let sandboxZip: string | null = null;
        let wasCopied = false;
        const tempExtractDir = path.join(store.dataDir, "temp_import_" + Date.now());
        try {
            ({ sandboxPath: sandboxZip, wasCopied } = await ensureZipInSandbox(zipPath));
            // Inspection rapide sans extraction pour détecter un modpack CurseForge et éviter une double extraction complète
            const probe = await ipcInvoke("read-zip-text", {
                zipPath: sandboxZip,
                entryNames: ["instance.json", "manifest.json", "mmc-pack.json"],
            }).catch(() => null);
            if (probe?.success && probe.file === "manifest.json" && typeof probe.text === "string") {
                sysLog("[IMPORT] Modpack CurseForge détecté avant extraction — redirection directe.");
                hideLoading();
                return await handleCurseForgeImport(sandboxZip, probe.text);
            }
            if (probe?.success && probe.file === "mmc-pack.json" && typeof probe.text === "string" && handlePrismImport) {
                sysLog("[IMPORT] Instance Prism/MultiMC détectée avant extraction — redirection directe.");
                hideLoading();
                return await handlePrismImport(sandboxZip, probe.text);
            }
            const exRes = await ipcInvoke("extract-zip", { zipPath: sandboxZip, destDir: tempExtractDir });
            if (exRes && !exRes.success) throw new Error(exRes.error || "Erreur extraction ZIP");

            let extractRoot = tempExtractDir;
            let instanceJsonPath = path.join(extractRoot, "instance.json");
            if (!(await existsSafe(instanceJsonPath))) {
                const items = await fs.promises.readdir(tempExtractDir);
                if (items.length === 1) {
                    const subDir = path.join(tempExtractDir, items[0]);
                    const stat = await fs.promises.stat(subDir);
                    const isDir = typeof stat.isDirectory === "function" ? stat.isDirectory() : Boolean(stat.isDirectory);
                    if (isDir) {
                        extractRoot = subDir;
                        instanceJsonPath = path.join(extractRoot, "instance.json");
                    }
                }
            }
            if (!(await existsSafe(instanceJsonPath))) {
                const manifestPath = path.join(extractRoot, "manifest.json");
                if (await existsSafe(manifestPath)) {
                    const manifestText = await fs.promises.readFile(manifestPath, "utf8");
                    sysLog("[IMPORT] Redirection vers l'importateur CurseForge.");
                    hideLoading();
                    return await handleCurseForgeImport(sandboxZip, manifestText);
                }
                throw new Error(t("msg_err_import_invalid", "Fichier instance.json introuvable. Ce n'est pas une sauvegarde valide du launcher."));
            }
            const rawData = JSON.parse(await fs.promises.readFile(instanceJsonPath, "utf8"));
            const originalName = String(rawData.name || t("lbl_instance_imported", "Instance Importée")).substring(0, 128);
            const finalName = nextAvailableInstanceName(originalName);
            const SAFE_LOADERS = ["vanilla", "fabric", "forge", "neoforge", "quilt"];
            let detectedLoader = SAFE_LOADERS.includes(rawData.loader) ? rawData.loader : "vanilla";
            const rawLoaderVer = typeof rawData.loaderVersion === "string" ? rawData.loaderVersion.trim() : "";
            let detectedLoaderVersion = rawLoaderVer && isValidVersionId(rawLoaderVer) ? rawLoaderVer : "";
            if (detectedLoader === "vanilla" && !rawData.loader) {
                const filesDirFallback = (await existsSafe(path.join(extractRoot, "files")))
                    ? path.join(extractRoot, "files")
                    : extractRoot;
                const detected = await detectLoaderFromFolder(filesDirFallback);
                if (detected.loader !== "vanilla") {
                    detectedLoader = detected.loader;
                    detectedLoaderVersion = detected.loaderVersion;
                    sysLog(`[IMPORT] Loader détecté automatiquement : ${detectedLoader} ${detectedLoaderVersion}`);
                    showToast(`${t("msg_loader_detected", "Loader détecté automatiquement :")} ${detectedLoader}`, "success");
                }
            }
            const rawMcVer = typeof rawData.version === "string" ? rawData.version.trim() : "";
            const instData: any = {
                name: finalName,
                version: rawMcVer && isValidVersionId(rawMcVer) ? rawMcVer : "1.20.4",
                loader: detectedLoader,
                loaderVersion: detectedLoaderVersion,
                ram: String(Math.max(1024, Math.min(65536, parseInt(rawData.ram, 10) || 4096))),
                javaPath: "",
                jvmArgs: "",
                jvmProfile: typeof rawData.jvmProfile === "string" ? rawData.jvmProfile : "none",
                notes: String(rawData.notes || "").substring(0, 1000),
                icon: typeof rawData.icon === "string" && typeof isSafeIconDataUri === "function" && isSafeIconDataUri(rawData.icon) ? rawData.icon : "",
                resW: String(rawData.resW || "").replace(/[^0-9]/g, ""),
                resH: String(rawData.resH || "").replace(/[^0-9]/g, ""),
                group: String(rawData.group || "").substring(0, 64),
                playTime: typeof rawData.playTime === "number" ? rawData.playTime : 0,
                lastPlayed: typeof rawData.lastPlayed === "number" ? rawData.lastPlayed : 0,
                sessionHistory: Array.isArray(rawData.sessionHistory) ? rawData.sessionHistory : [],
                servers: Array.isArray(rawData.servers) ? rawData.servers : [],
                backupMode: ["none", "on_launch", "on_close"].includes(rawData.backupMode) ? rawData.backupMode : "none",
                backupLimit: Math.max(1, Math.min(50, parseInt(rawData.backupLimit, 10) || 5)),
                _localConfigUpdatedAt: 0,
            };
            const instDir = path.join(store.instancesRoot, safeDir(finalName));
            if (!(await existsSafe(instDir))) await fs.promises.mkdir(instDir, { recursive: true });
            const BLOCKED_ZIP_IMPORT_ITEMS = new Set(["instance.json", "instance.lock", "gens"]);
            const filesDir = path.join(extractRoot, "files");
            const resolvedInstDir = path.resolve(instDir);
            if (await existsSafe(filesDir)) {
                const items = await fs.promises.readdir(filesDir);
                for (const item of items) {
                    if (BLOCKED_ZIP_IMPORT_ITEMS.has(item.toLowerCase())) continue;
                    const destPath = path.resolve(resolvedInstDir, item);
                    if (!isPathInsideDir(destPath, resolvedInstDir)) continue;
                    if (await existsSafe(destPath)) await fs.promises.rm(destPath, { recursive: true, force: true });
                    await fs.promises.rename(path.join(filesDir, item), destPath);
                }
            } else {
                const items = await fs.promises.readdir(extractRoot);
                for (const item of items) {
                    if (BLOCKED_ZIP_IMPORT_ITEMS.has(item.toLowerCase())) continue;
                    const destPath = path.resolve(resolvedInstDir, item);
                    if (!isPathInsideDir(destPath, resolvedInstDir)) continue;
                    if (await existsSafe(destPath)) await fs.promises.rm(destPath, { recursive: true, force: true });
                    await fs.promises.rename(path.join(extractRoot, item), destPath);
                }
            }
            instData._localConfigUpdatedAt = Date.now();
            store.allInstances.push(instData);
            await updateIconCache(instData);
            try {
                await fs.promises.writeFile(path.join(instDir, "instance.json"), JSON.stringify(instData, null, 2));
            } catch (e: any) {
                if (e && e.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", e);
            }
            store.globalSettings.totalInstancesCreated = (store.globalSettings.totalInstancesCreated || 0) + 1;
            safeWriteJSONAsync(store.settingsFile, store.globalSettings);
            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            await writeInstanceMetaForCloud(instData, { preserveTimestamp: true });
            if (store.allInstances.length >= 5 && checkAchievement) checkAchievement("architect");
            showToast(t("msg_install_success", "Installation réussie !"), "success");
        } catch (err: any) {
            sysLog("Erreur Import ZIP : " + err.message, true);
            showToast(t("msg_err_import", "Erreur Import : ") + err.message, "error");
        } finally {
            try {
                if (wasCopied && sandboxZip && (await existsSafe(sandboxZip))) await fs.promises.unlink(sandboxZip);
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", _);
            }
            try {
                if (await existsSafe(tempExtractDir)) await fs.promises.rm(tempExtractDir, { recursive: true, force: true });
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in curseforge.ts:", _);
            }
            hideLoading();
            renderUI();
        }
    };
}
