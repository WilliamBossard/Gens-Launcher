import { setup as setupMods } from "./local/mods";
import { setup as setupShaders } from "./local/shaders";
import { setup as setupResourcePacks } from "./local/resourcepacks";
import { setup as setupServers } from "./local/servers";
import { setup as setupInstallers } from "./local/installers";
import { setup as setupDatapacks } from "./local/datapacks";

export function setupLocalManagers(): void {
    setupMods();
    setupShaders();
    setupResourcePacks();
    setupServers();
    setupInstallers();
    setupDatapacks();
}
