import { renderProgressiveList } from "../ui/components/VirtualList";
import { store } from "../store.js";
import { instanceApi, pathUtils } from "../tauri/client";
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
        if (listDiv.dataset.delegated !== "1") {
            listDiv.dataset.delegated = "1";
            listDiv.addEventListener("change", (e) => {
                const target = e.target as HTMLInputElement;
                if (target.tagName !== "INPUT" || target.type !== "checkbox") return;
                const item = target.closest(".mod-item[data-rp-file]") as HTMLElement | null;
                const filename = item?.dataset.rpFile;
                if (filename) toggleResourcePack(filename, target.checked);
            });
            listDiv.addEventListener("click", (e) => {
                const btn = (e.target as HTMLElement).closest(".rp-delete-btn");
                if (!btn) return;
                const item = btn.closest(".mod-item[data-rp-file]") as HTMLElement | null;
                const filename = item?.dataset.rpFile;
                if (filename) deleteResourcePack(filename);
            });
        }
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        const items = (await instanceApi.listContent(instDir, "resourcepacks", [".zip"])
            .catch(() => [])) as Array<{ fileName: string; enabled: boolean }>;
        if (items.length === 0) {
            listDiv.innerHTML = `<div class="u-s224">${escapeHTML(t("msg_no_rps", "Aucun pack de textures installé."))}</div>`;
            return;
        }
        renderProgressiveList(
            listDiv,
            items,
            ({ fileName: file, enabled: isEnabled }) => {
                const displayName = escapeHTML(file.replace(".zip.disabled", ".zip"));
                const stateClass = isEnabled ? "item-enabled" : "item-disabled";
                const el = document.createElement("div");
                el.className = "mod-item";
                el.dataset.rpFile = file;
                el.innerHTML = `
                    <span class="item-name-col ${stateClass}">${displayName}</span>
                    <div class="mod-item-actions">
                        <input type="checkbox" ${isEnabled ? "checked" : ""} title="${escapeHTML(t("lbl_toggle_enable", "Activer/Désactiver"))}">
                        <button class="btn-secondary rp-delete-btn item-delete-btn" title="${escapeHTML(t("lbl_delete_permanent", "Supprimer définitivement"))}">X</button>
                    </div>`;
                return el;
            },
            { batchSize: 40 },
        );
    };

    _toggleResourcePack = async (filename: string, isEnabled: boolean) => {
        if (store.selectedInstanceIdx === null || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        try {
            await instanceApi.toggleContent(instDir, "resourcepacks", filename, isEnabled);
        } catch (err: any) {
            showToast(err?.message || t("msg_error", "Erreur lors de la modification."), "error");
        }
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
                const deleted = await instanceApi.deleteContent(instDir, "resourcepacks", filename);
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
