import type { ReceiveChannel, Unsubscribe } from "../types/ipc";
import { tauriListen } from "./core";

export { appApi, archiveApi, authApi, gameApi, horizonApi, instanceApi, javaApi, modApi, updaterApi } from "./api";
export { type BootInfo, getBootInfo, tauriInvoke, tauriListen } from "./core";
export { fsMkdir, fsReaddir, fsReadText, fsUtils, fsWriteText } from "./fs";
export { initPathToFileUrl, pathToFileUrl, pathUtils } from "./path";
export {
    copyFileToSandbox,
    copyImageToSandbox,
    getFilePath,
    readSecureJson,
    writeSecureJson,
} from "./security";
export {
    clipboardUtils,
    dialogUtils,
    nbtUtils,
    openExternalUrl,
    openLocalPath,
    osUtils,
    shellUtils,
    toolsUtils,
} from "./system";

export const VALID_RECEIVE_CHANNELS = new Set<string>([
    "trigger-auto-launch",
    "update-msg",
    "update-available-prompt",
    "update-progress",
    "update-downloaded",
    "microsoft-device-code",
    "mc-progress",
    "mc-data",
    "mc-started",
    "mc-close",
    "horizon-status",
    "zip-progress",
    "launch-game-rejected",
    "horizon-install-progress",
    "download-progress",
    "repair-progress",
]);

export function ipcOn<T = any>(channel: ReceiveChannel | (string & {}), handler: (payload: T) => void): Unsubscribe {
    if (typeof handler !== "function" || !VALID_RECEIVE_CHANNELS.has(channel)) return () => {};
    return tauriListen<T>(channel, handler);
}
