import { store } from "../store.js";
import { existsSafe, hideLoading, safeDir, showLoading, showToast, sysLog, t, yieldUI } from "../utils";
import { archiveApi, fsUtils, pathUtils, shellUtils } from "../tauri/client";

let _doExport: (...args: any[]) => any = () => {};
export function doExport(...args: any[]): any {
    return _doExport(...args);
}
let _exportInstance: (...args: any[]) => any = () => {};
export function exportInstance(...args: any[]): any {
    return _exportInstance(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

export function setup(): void {
    _exportInstance = () => {
        if (store.selectedInstanceIdx === null) return;
        const modal = document.getElementById("modal-export");
        if (modal) modal.style.display = "flex";
    };

    _doExport = async (type: string) => {
        const modal = document.getElementById("modal-export");
        if (modal) modal.style.display = "none";
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        if (store.activeInstances.has(inst.name)) {
            showToast(
                t(
                    "msg_err_export_running",
                    "Impossible d'exporter une instance en cours d'exécution."
                ),
                "error"
            );
            return;
        }
        const safeName = safeDir(inst.name);
        const sourceFolder = path.join(store.instancesRoot, safeName);
        const exportDir = path.join(store.dataDir, "exports");
        if (!(await existsSafe(exportDir))) {
            await fs.promises.mkdir(exportDir, { recursive: true });
        }
        if (type === "zip_light" || type === "zip_full") {
            const zipPath = path.join(
                exportDir,
                `${safeName}${type === "zip_light" ? "_light" : "_full"}.zip`
            );
            showLoading(t("msg_compress", "Compression de l'archive..."), 0);
            await yieldUI();
            const EXPORT_EXCLUDED =
                type === "zip_light"
                    ? [
                          "versions",
                          "libraries",
                          "assets",
                          "natives",
                          "logs",
                          "crash-reports",
                          "backups",
                          "instance.lock",
                      ]
                    : ["instance.lock"];
            try {
                const res = await archiveApi.compressFolder(sourceFolder, zipPath, EXPORT_EXCLUDED);
                if (res && !res.success) {
                    throw new Error(res.error || "Erreur de compression inconnue");
                }
                shellUtils.showItemInFolder(zipPath);
                showToast(t("msg_zip_success", "Export ZIP réussi !"), "success");
            } catch (e: any) {
                sysLog(`Erreur Export ZIP: ${e.message}`, true);
                showToast(t("msg_err_export", "Erreur lors de l'export."), "error");
            } finally {
                hideLoading();
            }
        } else if (type === "mrpack") {
            const mrpackPath = path.join(exportDir, `${safeName}.mrpack`);
            const stageDir = path.join(store.dataDir, "temp", `mrpack_export_${safeName}_${Date.now()}`);
            const overridesDir = path.join(stageDir, "overrides");
            showLoading(t("msg_compress", "Compression de l'archive..."), 0);
            await yieldUI();
            try {
                await fs.promises.mkdir(overridesDir, { recursive: true });
                const deps: Record<string, string> = { minecraft: String(inst.version || "") };
                if (inst.loader && inst.loader !== "vanilla" && inst.loaderVersion) {
                    const loaderKey =
                        inst.loader === "fabric"
                            ? "fabric-loader"
                            : inst.loader === "quilt"
                              ? "quilt-loader"
                              : inst.loader;
                    deps[loaderKey] = String(inst.loaderVersion);
                }
                const indexJson = {
                    formatVersion: 1,
                    game: "minecraft",
                    versionId: "1.0.0",
                    name: inst.name,
                    summary: `Exported from Gens Launcher (${inst.version} ${inst.loader})`,
                    files: [],
                    dependencies: deps,
                };
                await fs.promises.writeFile(
                    path.join(stageDir, "modrinth.index.json"),
                    JSON.stringify(indexJson, null, 2),
                );
                for (const sub of ["mods", "config", "resourcepacks", "shaderpacks", "options.txt", "servers.dat"]) {
                    const srcSub = path.join(sourceFolder, sub);
                    if (await existsSafe(srcSub)) {
                        await fs.promises.cp(srcSub, path.join(overridesDir, sub), { recursive: true });
                    }
                }
                const res = await archiveApi.compressFolder(stageDir, mrpackPath, []);
                if (res && !res.success) {
                    throw new Error(res.error || "Erreur de compression .mrpack");
                }
                shellUtils.showItemInFolder(mrpackPath);
                showToast(t("msg_mrpack_success", "Export .mrpack réussi !"), "success");
            } catch (e: any) {
                sysLog(`Erreur Export .mrpack: ${e.message}`, true);
                showToast(t("msg_err_export", "Erreur lors de l'export."), "error");
            } finally {
                await fs.promises.rm(stageDir, { recursive: true, force: true }).catch(() => {});
                hideLoading();
            }
        }
    };
}
