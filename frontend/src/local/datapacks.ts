import { store } from "../store.js";
import { ipcInvoke, pathUtils } from "../tauri/client";

const path = pathUtils;

export function setup(): void {
    /**
     * Liste les dossiers de mondes disponibles pour l'instance sélectionnée.
     */
    window.listInstanceWorlds = async (): Promise<string[]> => {
        if (store.selectedInstanceIdx === null) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        return await ipcInvoke("list-instance-worlds", { instanceDir: instDir })
            .catch(() => []);
    };

    window.listWorldDatapacks = async (worldName: string): Promise<string[]> => {
        if (store.selectedInstanceIdx === null || !worldName) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
        const items = await ipcInvoke<Array<{ fileName: string; enabled: boolean }>>("list-instance-content", {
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
        await ipcInvoke("toggle-instance-content", {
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
        await ipcInvoke("delete-instance-content", {
            instanceDir: instDir,
            subdir: `saves/${worldName}/datapacks`,
            fileName: filename,
        });
    };
}
