import { store } from "../store.js";
import { ipcInvoke, pathUtils } from "../tauri/client";
import { escapeHTML, safeDir, showCustomConfirm, showToast, t } from "../utils";

let _deleteResourcePack: (...args: any[]) => any = () => {};
export function deleteResourcePack(...args: any[]): any {
    return _deleteResourcePack(...args);
}
let _renderResourcePacksManager: (...args: any[]) => any = () => {};
export function renderResourcePacksManager(...args: any[]): any {
    return _renderResourcePacksManager(...args);
}
let _toggleResourcePack: (...args: any[]) => any = () => {};
export function toggleResourcePack(...args: any[]): any {
    return _toggleResourcePack(...args);
}


const path = pathUtils;

export function setup(): void {
    _renderResourcePacksManager = async () => {
        const listDiv = document.getElementById("resourcepacks-list");
        if (!listDiv) return;
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        let rpHtml = "";
        const items = await ipcInvoke<Array<{ fileName: string; enabled: boolean }>>("list-instance-content", {
                instanceDir: instDir,
                subdir: "resourcepacks",
                extensions: [".zip"],
            })
            .catch(() => []);
        items.forEach(({ fileName: file, enabled: isEnabled }) => {
            const displayName = escapeHTML(file.replace(".zip.disabled", ".zip"));
            const stateClass = isEnabled ? "item-enabled" : "item-disabled";
            rpHtml += `
                <div class="mod-item" data-rp-file="${escapeHTML(file)}">
                    <span class="item-name-col ${stateClass}">${displayName}</span>
                    <div class="mod-item-actions">
                        <input type="checkbox" ${isEnabled ? "checked" : ""} title="${t("lbl_toggle_enable", "Activer/Désactiver")}">
                        <button class="btn-secondary rp-delete-btn item-delete-btn" title="${t("lbl_delete_permanent", "Supprimer définitivement")}">X</button>
                    </div>
                </div>`;
        });
        listDiv.innerHTML =
            rpHtml || `<div class="u-s224">${t("msg_no_rps", "Aucun pack de textures installé.")}</div>`;
        listDiv.querySelectorAll(".mod-item[data-rp-file]").forEach((item) => {
            const htmlItem = item as HTMLElement;
            const filename = htmlItem.dataset.rpFile;
            if (!filename) return;
            htmlItem.querySelector('input[type="checkbox"]')?.addEventListener("change", (e) => {
                const target = e.target as HTMLInputElement;
                toggleResourcePack(filename, target.checked);
            });
            htmlItem
                .querySelector(".rp-delete-btn")
                ?.addEventListener("click", () => deleteResourcePack(filename));
        });
    };

    _toggleResourcePack = async (filename: string, isEnabled: boolean) => {
        if (store.selectedInstanceIdx === null || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        await ipcInvoke("toggle-instance-content", {
            instanceDir: instDir,
            subdir: "resourcepacks",
            fileName: filename,
            enabled: isEnabled,
        });
        renderResourcePacksManager();
    };

    _deleteResourcePack = async (filename: string) => {
        if (!filename) return;
        if (await showCustomConfirm(t("msg_delete_confirm", "Supprimer ce pack ?"), true)) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const instDir = path.join(store.instancesRoot, safeDir(inst.name));
            try {
                const deleted = await ipcInvoke("delete-instance-content", {
                    instanceDir: instDir,
                    subdir: "resourcepacks",
                    fileName: filename,
                });
                if (deleted) {
                    showToast(t("msg_rp_deleted", "Pack supprimé !"), "success");
                    renderResourcePacksManager();
                }
            } catch {
                showToast(t("msg_err_delete", "Erreur lors de la suppression."), "error");
            }
        }
    };
}
