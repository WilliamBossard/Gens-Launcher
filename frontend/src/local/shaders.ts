import { renderProgressiveList } from "../ui/components/VirtualList";
import { store } from "../store.js";
import { instanceApi, pathUtils } from "../tauri/client";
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
        if (listDiv.dataset.delegated !== "1") {
            listDiv.dataset.delegated = "1";
            listDiv.addEventListener("change", (e) => {
                const target = e.target as HTMLInputElement;
                if (target.tagName !== "INPUT" || target.type !== "checkbox") return;
                const item = target.closest(".mod-item[data-shader-file]") as HTMLElement | null;
                const filename = item?.dataset.shaderFile;
                if (filename) toggleShader(filename, target.checked);
            });
            listDiv.addEventListener("click", (e) => {
                const btn = (e.target as HTMLElement).closest(".shader-delete-btn");
                if (!btn) return;
                const item = btn.closest(".mod-item[data-shader-file]") as HTMLElement | null;
                const filename = item?.dataset.shaderFile;
                if (filename) deleteShader(filename);
            });
        }
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        const items = (await instanceApi.listContent(instDir, "shaderpacks", [".zip"])
            .catch(() => [])) as Array<{ fileName: string; enabled: boolean }>;
        if (items.length === 0) {
            listDiv.innerHTML = `<div class="u-s224">${escapeHTML(t("msg_no_shaders", "Aucun shader installé."))}</div>`;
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
                el.dataset.shaderFile = file;
                el.dataset.enabled = isEnabled ? "1" : "0";
                el.innerHTML = `
                    <span class="item-name-col ${stateClass}">${displayName}</span>
                    <div class="mod-item-actions">
                        <input type="checkbox" ${isEnabled ? "checked" : ""} title="${escapeHTML(t("lbl_toggle_enable", "Activer/Désactiver"))}">
                        <button class="btn-secondary shader-delete-btn item-delete-btn" title="${escapeHTML(t("lbl_delete_permanent", "Supprimer définitivement"))}">X</button>
                    </div>`;
                return el;
            },
            { batchSize: 40 },
        );
    };

    _toggleShader = async (filename: string, isEnabled: boolean) => {
        if (store.selectedInstanceIdx === null || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        try {
            await instanceApi.toggleContent(instDir, "shaderpacks", filename, isEnabled);
        } catch (err: any) {
            showToast(err?.message || t("msg_error", "Erreur lors de la modification."), "error");
        }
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
                const deleted = await instanceApi.deleteContent(instDir, "shaderpacks", filename);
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
