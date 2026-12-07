import { store } from "../store.js";
import { ipcInvoke, pathUtils } from "../tauri/client";
import { safeDir } from "../utils";

let _deleteWorldDatapack: (...args: any[]) => any = () => {};
export function deleteWorldDatapack(...args: any[]): any {
    return _deleteWorldDatapack(...args);
}
let _listInstanceWorlds: (...args: any[]) => any = () => {};
export function listInstanceWorlds(...args: any[]): any {
    return _listInstanceWorlds(...args);
}
let _listWorldDatapacks: (...args: any[]) => any = () => {};
export function listWorldDatapacks(...args: any[]): any {
    return _listWorldDatapacks(...args);
}
let _toggleWorldDatapack: (...args: any[]) => any = () => {};
export function toggleWorldDatapack(...args: any[]): any {
    return _toggleWorldDatapack(...args);
}


const path = pathUtils;

export function setup(): void {
    /**
     * Liste les dossiers de mondes disponibles pour l'instance sélectionnée.
     */
    _listInstanceWorlds = async (): Promise<string[]> => {
        if (store.selectedInstanceIdx === null) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        return await ipcInvoke("list-instance-worlds", { instanceDir: instDir })
            .catch(() => []);
    };

    _listWorldDatapacks = async (worldName: string): Promise<string[]> => {
        if (store.selectedInstanceIdx === null || !worldName) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        const items = await ipcInvoke<Array<{ fileName: string; enabled: boolean }>>("list-instance-content", {
                instanceDir: instDir,
                subdir: `saves/${worldName}/datapacks`,
                extensions: [".zip"],
            })
            .catch(() => []);
        return items.map((i) => i.fileName);
    };

    _toggleWorldDatapack = async (
        worldName: string,
        filename: string,
        isEnabled: boolean
    ): Promise<void> => {
        if (store.selectedInstanceIdx === null || !worldName || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        await ipcInvoke("toggle-instance-content", {
            instanceDir: instDir,
            subdir: `saves/${worldName}/datapacks`,
            fileName: filename,
            enabled: isEnabled,
        });
    };

    _deleteWorldDatapack = async (worldName: string, filename: string): Promise<void> => {
        if (store.selectedInstanceIdx === null || !worldName || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        await ipcInvoke("delete-instance-content", {
            instanceDir: instDir,
            subdir: `saves/${worldName}/datapacks`,
            fileName: filename,
        });
    };
}
