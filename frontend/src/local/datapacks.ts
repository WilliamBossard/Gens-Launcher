import { store } from "../store";
import { instanceApi, pathUtils } from "../tauri/client";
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
        return await instanceApi.listWorlds(instDir)
            .catch(() => []);
    };

    _listWorldDatapacks = async (worldName: string): Promise<string[]> => {
        if (store.selectedInstanceIdx === null || !worldName) return [];
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return [];
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        const items = (await instanceApi.listContent(instDir, `saves/${worldName}/datapacks`, [".zip", ".jar"])
            .catch(() => [])) as Array<{ fileName: string; enabled: boolean }>;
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
        await instanceApi.toggleContent(instDir, `saves/${worldName}/datapacks`, filename, isEnabled);
    };

    _deleteWorldDatapack = async (worldName: string, filename: string): Promise<void> => {
        if (store.selectedInstanceIdx === null || !worldName || !filename) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        await instanceApi.deleteContent(instDir, `saves/${worldName}/datapacks`, filename);
    };
}
