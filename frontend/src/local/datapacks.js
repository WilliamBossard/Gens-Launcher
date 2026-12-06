// @ts-check
import { store } from "../store.js";
const path = window.api.path;

export function setup() {
    /**
     * Liste les dossiers de mondes disponibles pour l'instance sélectionnée.
     * @returns {Promise<string[]>}
     */
    window.listInstanceWorlds = async () => {
        if (store.selectedInstanceIdx === null) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        return await window.api.invoke("list-instance-worlds", { instanceDir: instDir }).catch(() => []);
    };

    /**
     * @param {string} worldName
     * @returns {Promise<string[]>}
     */
    window.listWorldDatapacks = async (worldName) => {
        if (store.selectedInstanceIdx === null || !worldName) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        const items = await window.api.invoke("list-instance-content", {
            instanceDir: instDir,
            subdir: `saves/${worldName}/datapacks`,
            extensions: [".zip"],
        }).catch(() => []);
        return items.map((i) => i.fileName);
    };

    /**
     * @param {string} worldName
     * @param {string} filename
     * @param {boolean} isEnabled
     */
    window.toggleWorldDatapack = async (worldName, filename, isEnabled) => {
        if (store.selectedInstanceIdx === null || !worldName || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        await window.api.invoke("toggle-instance-content", {
            instanceDir: instDir,
            subdir: `saves/${worldName}/datapacks`,
            fileName: filename,
            enabled: isEnabled,
        });
    };

    /**
     * @param {string} worldName
     * @param {string} filename
     */
    window.deleteWorldDatapack = async (worldName, filename) => {
        if (store.selectedInstanceIdx === null || !worldName || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        await window.api.invoke("delete-instance-content", {
            instanceDir: instDir,
            subdir: `saves/${worldName}/datapacks`,
            fileName: filename,
        });
    };
}
