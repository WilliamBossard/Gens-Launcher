import { store } from "../store.js";
import { ipcInvoke, pathUtils } from "../tauri/client";
import { escapeHTML, safeDir, showCustomConfirm, showToast, t } from "../utils";

let _deleteShader: (...args: any[]) => any = () => {};
export function deleteShader(...args: any[]): any {
    return _deleteShader(...args);
}
let _renderShadersManager: (...args: any[]) => any = () => {};
export function renderShadersManager(...args: any[]): any {
    return _renderShadersManager(...args);
}
let _toggleShader: (...args: any[]) => any = () => {};
export function toggleShader(...args: any[]): any {
    return _toggleShader(...args);
}


const path = pathUtils;

export function setup(): void {
    _renderShadersManager = async () => {
        const listDiv = document.getElementById("shaders-list");
        if (!listDiv) return;
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        let shadersHtml = "";
        const items = await ipcInvoke<Array<{ fileName: string; enabled: boolean }>>("list-instance-content", {
                instanceDir: instDir,
                subdir: "shaderpacks",
                extensions: [".zip"],
            })
            .catch(() => []);
        items.forEach(({ fileName: file, enabled: isEnabled }) => {
            const displayName = escapeHTML(file.replace(".zip.disabled", ".zip"));
            const stateClass = isEnabled ? "item-enabled" : "item-disabled";
            shadersHtml += `
                <div class="mod-item" data-shader-file="${escapeHTML(file)}" data-enabled="${isEnabled ? "1" : "0"}">
                    <span class="item-name-col ${stateClass}">${displayName}</span>
                    <div class="mod-item-actions">
                        <input type="checkbox" ${isEnabled ? "checked" : ""} title="${t("lbl_toggle_enable", "Activer/Désactiver")}">
                        <button class="btn-secondary shader-delete-btn item-delete-btn" title="${t("lbl_delete_permanent", "Supprimer définitivement")}">X</button>
                    </div>
                </div>`;
        });
        listDiv.innerHTML =
            shadersHtml || `<div class="u-s224">${t("msg_no_shaders", "Aucun shader installé.")}</div>`;
        listDiv.querySelectorAll(".mod-item[data-shader-file]").forEach((item) => {
            const htmlItem = item as HTMLElement;
            const filename = htmlItem.dataset.shaderFile;
            if (!filename) return;
            htmlItem.querySelector('input[type="checkbox"]')?.addEventListener("change", (e) => {
                const target = e.target as HTMLInputElement;
                toggleShader(filename, target.checked);
            });
            htmlItem
                .querySelector(".shader-delete-btn")
                ?.addEventListener("click", () => deleteShader(filename));
        });
    };

    _toggleShader = async (filename: string, isEnabled: boolean) => {
        if (store.selectedInstanceIdx === null || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        await ipcInvoke("toggle-instance-content", {
            instanceDir: instDir,
            subdir: "shaderpacks",
            fileName: filename,
            enabled: isEnabled,
        });
        renderShadersManager();
    };

    _deleteShader = async (filename: string) => {
        if (!filename) return;
        if (await showCustomConfirm(t("msg_delete_confirm", "Supprimer ce shader ?"), true)) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const instDir = path.join(store.instancesRoot, safeDir(inst.name));
            try {
                const deleted = await ipcInvoke("delete-instance-content", {
                    instanceDir: instDir,
                    subdir: "shaderpacks",
                    fileName: filename,
                });
                if (deleted) {
                    showToast(t("msg_shader_deleted", "Shader supprimé !"), "success");
                    renderShadersManager();
                }
            } catch {
                showToast(t("msg_err_delete", "Erreur lors de la suppression."), "error");
            }
        }
    };
}
