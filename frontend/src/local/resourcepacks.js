// @ts-check
import { store } from "../store.js";
const fs = window.api.fs;
const path = window.api.path;

export function setup() {
    window.renderResourcePacksManager = async function() {
        const listDiv = document.getElementById("resourcepacks-list");
        if (!listDiv) return;
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        let rpHtml = "";
        const items = await window.api.invoke("list-instance-content", {
            instanceDir: instDir,
            subdir: "resourcepacks",
            extensions: [".zip"],
        }).catch(() => []);
        items.forEach(({ fileName: file, enabled: isEnabled }) => {
            const displayName = window.escapeHTML(file.replace(".zip.disabled", ".zip"));
            const stateClass = isEnabled ? "item-enabled" : "item-disabled";
            rpHtml += `
                <div class="mod-item" data-rp-file="${window.escapeHTML(file)}">
                    <span class="item-name-col ${stateClass}">${displayName}</span>
                    <div class="mod-item-actions">
                        <input type="checkbox" ${isEnabled ? "checked" : ""} title="${t("lbl_toggle_enable", "Activer/Désactiver")}">
                        <button class="btn-secondary rp-delete-btn item-delete-btn" title="${t("lbl_delete_permanent", "Supprimer définitivement")}">X</button>
                    </div>
                </div>`;
        });
        listDiv.innerHTML = rpHtml || `<div class="u-s224">${t("msg_no_rps", "Aucun pack de textures installé.")}</div>`;
        listDiv.querySelectorAll('.mod-item[data-rp-file]').forEach(item => {
            const htmlItem = /** @type {HTMLElement} */ (item);
            const filename = htmlItem.dataset.rpFile;
            if (!filename) return;
            htmlItem.querySelector('input[type="checkbox"]')?.addEventListener('change', (e) => {
                const target = /** @type {HTMLInputElement} */ (e.target);
                window.toggleResourcePack(filename, target.checked);
            });
            htmlItem.querySelector('.rp-delete-btn')?.addEventListener('click', () => window.deleteResourcePack(filename));
        });
    };

    window.toggleResourcePack = async (/** @type {string} */ filename, /** @type {boolean} */ isEnabled) => {
        if (store.selectedInstanceIdx === null || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        await window.api.invoke("toggle-instance-content", {
            instanceDir: instDir,
            subdir: "resourcepacks",
            fileName: filename,
            enabled: isEnabled,
        });
        window.renderResourcePacksManager();
    };

    window.deleteResourcePack = async (/** @type {string} */ filename) => {
        if (!filename) return;
        if (await window.showCustomConfirm(t("msg_delete_confirm", "Supprimer ce pack ?"), true)) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
            try {
                const deleted = await window.api.invoke("delete-instance-content", {
                    instanceDir: instDir,
                    subdir: "resourcepacks",
                    fileName: filename,
                });
                if (deleted) {
                    window.showToast(t("msg_rp_deleted", "Pack supprimé !"), "success");
                    window.renderResourcePacksManager();
                }
            } catch(/** @type {any} */ e) { window.showToast(t("msg_err_delete", "Erreur lors de la suppression."), "error"); }
        }
    };
}
