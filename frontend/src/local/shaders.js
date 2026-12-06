// @ts-check
import { store } from "../store.js";
const fs = window.api.fs;
const path = window.api.path;

export function setup() {
    window.renderShadersManager = async function() {
        const listDiv = document.getElementById("shaders-list");
        if (!listDiv) return;
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        let shadersHtml = "";
        const items = await window.api.invoke("list-instance-content", {
            instanceDir: instDir,
            subdir: "shaderpacks",
            extensions: [".zip"],
        }).catch(() => []);
        items.forEach(({ fileName: file, enabled: isEnabled }) => {
            const displayName = window.escapeHTML(file.replace(".zip.disabled", ".zip"));
            const stateClass = isEnabled ? "item-enabled" : "item-disabled";
            shadersHtml += `
                <div class="mod-item" data-shader-file="${window.escapeHTML(file)}" data-enabled="${isEnabled ? '1' : '0'}">
                    <span class="item-name-col ${stateClass}">${displayName}</span>
                    <div class="mod-item-actions">
                        <input type="checkbox" ${isEnabled ? "checked" : ""} title="${t("lbl_toggle_enable", "Activer/Désactiver")}">
                        <button class="btn-secondary shader-delete-btn item-delete-btn" title="${t("lbl_delete_permanent", "Supprimer définitivement")}">X</button>
                    </div>
                </div>`;
        });
        listDiv.innerHTML = shadersHtml || `<div class="u-s224">${t("msg_no_shaders", "Aucun shader installé.")}</div>`;
        listDiv.querySelectorAll('.mod-item[data-shader-file]').forEach(item => {
            const htmlItem = /** @type {HTMLElement} */ (item);
            const filename = htmlItem.dataset.shaderFile;
            if (!filename) return;
            htmlItem.querySelector('input[type="checkbox"]')?.addEventListener('change', (e) => {
                const target = /** @type {HTMLInputElement} */ (e.target);
                window.toggleShader(filename, target.checked);
            });
            htmlItem.querySelector('.shader-delete-btn')?.addEventListener('click', () => window.deleteShader(filename));
        });
    };

    window.toggleShader = async (/** @type {string} */ filename, /** @type {boolean} */ isEnabled) => {
        if (store.selectedInstanceIdx === null || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        await window.api.invoke("toggle-instance-content", {
            instanceDir: instDir,
            subdir: "shaderpacks",
            fileName: filename,
            enabled: isEnabled,
        });
        window.renderShadersManager();
    };

    window.deleteShader = async (/** @type {string} */ filename) => {
        if (!filename) return;
        if (await window.showCustomConfirm(t("msg_delete_confirm", "Supprimer ce shader ?"), true)) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
            try {
                const deleted = await window.api.invoke("delete-instance-content", {
                    instanceDir: instDir,
                    subdir: "shaderpacks",
                    fileName: filename,
                });
                if (deleted) {
                    window.showToast(t("msg_shader_deleted", "Shader supprimé !"), "success");
                    window.renderShadersManager();
                }
            } catch(/** @type {any} */ e) { window.showToast(t("msg_err_delete", "Erreur lors de la suppression."), "error"); }
        }
    };
}
