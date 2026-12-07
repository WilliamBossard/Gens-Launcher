import { store } from "./store.js";

import { setup as setupModrinth } from "./archives/modrinth";
import { setup as setupCurseforge } from "./archives/curseforge";
import { setup as setupExport } from "./archives/export";
import { setup as setupPrism } from "./archives/prism";
import { getFilePath } from "./tauri/client";

export function setupArchives(): void {
    window.handleImport = async (input: HTMLInputElement) => {
        if (!input.files || input.files.length === 0) return;
        const file = input.files[0];
        if (!file) return;
        const p = typeof file === "string" ? file : getFilePath(file);
        input.value = "";
        const lower = (p || "").toLowerCase();
        if (lower.endsWith(".zip")) await window.handleZipImport(p);
        else if (lower.endsWith(".mrpack")) await window.handleMrPackImport(p);
        else window.showToast(t("msg_err_format", "Format non supporté !"), "error");
    };

    window.handleUpdateModpack = async (input: HTMLInputElement) => {
        if (!input.files || input.files.length === 0) return;
        const file = input.files[0];
        if (!file) return;
        const p = typeof file === "string" ? file : getFilePath(file);
        input.value = "";
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;

        if (store.activeInstances?.has(inst.name)) {
            window.showToast(
                window.t(
                    "msg_err_update_running",
                    "Impossible de mettre à jour une instance en cours d'exécution."
                ),
                "error"
            );
            return;
        }

        if (
            !(await window.showCustomConfirm(
                t(
                    "msg_update_modpack_warn",
                    "Attention: Les mods actuels de l'instance seront supprimés et remplacés par ceux du modpack. Voulez-vous continuer ?"
                ),
                true
            ))
        ) {
            return;
        }

        const lowerUpdate = (p || "").toLowerCase();
        if (lowerUpdate.endsWith(".mrpack")) await window.doMrPackUpdate(p, inst);
        else if (lowerUpdate.endsWith(".zip")) await window.doCurseForgeUpdate(p, inst);
        else window.showToast(t("msg_err_format", "Format non supporté !"), "error");
    };

    setupModrinth();
    setupCurseforge();
    setupExport();
    setupPrism();
}
