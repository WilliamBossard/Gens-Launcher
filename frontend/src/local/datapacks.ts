import { store } from "../store.js";

const path = window.api.path;

export function setup(): void {
    /**
     * Liste les dossiers de mondes disponibles pour l'instance sélectionnée.
     */
    window.listInstanceWorlds = async (): Promise<string[]> => {
        if (store.selectedInstanceIdx === null) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        return await window.api
            .invoke("list-instance-worlds", { instanceDir: instDir })
            .catch(() => []);
    };

    window.listWorldDatapacks = async (worldName: string): Promise<string[]> => {
        if (store.selectedInstanceIdx === null || !worldName) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        const items = await window.api
            .invoke("list-instance-content", {
                instanceDir: instDir,
                subdir: `saves/${worldName}/datapacks`,
                extensions: [".zip"],
            })
            .catch(() => []);
        return items.map((i) => i.fileName);
    };

    window.toggleWorldDatapack = async (
        worldName: string,
        filename: string,
        isEnabled: boolean
    ): Promise<void> => {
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

    window.deleteWorldDatapack = async (worldName: string, filename: string): Promise<void> => {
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
