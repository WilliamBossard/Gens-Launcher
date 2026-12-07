import { store } from "../store.js";
import { existsSafe, hideLoading, safeDir, showLoading, showToast, sysLog, t, yieldUI } from "../utils";
import { fsUtils, ipcInvoke, pathUtils, shellUtils } from "../tauri/client";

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
                const res = await ipcInvoke("compress-folder", {
                    src: sourceFolder,
                    dest: zipPath,
                    exclude: EXPORT_EXCLUDED,
                });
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
        }
    };
}
