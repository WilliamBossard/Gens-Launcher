import { store } from "./store";
import { fsMkdir, fsReadText, readSecureJson, tauriInvoke, writeSecureJson } from "./tauri/client";
import { existsSafe, safeWriteJSONAsync } from "./utils";
import { migrateSkins } from "./ui/AccountUI";
import { updateIconCache } from "./ui/InstancesUI";

let _loadStorage: (...args: any[]) => any = () => {};
export function loadStorage(...args: any[]): any {
    return _loadStorage(...args);
}


export function setupStorage(): void {
    _loadStorage = async () => {
        let boot: any = null;
        try {
            boot = await tauriInvoke("cmd_bootstrap_storage");
        } catch (e) {
            console.warn("[Storage] Fallback FS bootstrap:", e);
        }

        if (boot && typeof boot === "object") {
            const parsedSettings = boot.settings;
            if (parsedSettings && typeof parsedSettings === "object") {
                const legacyPlainKey =
                    typeof parsedSettings.cfApiKey === "string" && parsedSettings.cfApiKey.trim()
                        ? parsedSettings.cfApiKey.trim()
                        : "";
                store.globalSettings = { ...store.globalSettings, ...parsedSettings };
                if (legacyPlainKey && store.cfApiKeyFile) {
                    await writeSecureJson(store.cfApiKeyFile, {
                        cfApiKey: legacyPlainKey,
                    });
                    await safeWriteJSONAsync(store.settingsFile, store.globalSettings);
                }
            }
            if (boot.cfApiKey && typeof boot.cfApiKey.cfApiKey === "string") {
                store.globalSettings.cfApiKey = boot.cfApiKey.cfApiKey;
            }
            if (Array.isArray(boot.instances)) {
                const initialCount = boot.instances.length;
                store.allInstances = boot.instances.filter((inst: any) => inst.version !== "...");
                await Promise.all(
                    store.allInstances.map(async (inst: any) => {
                        await updateIconCache(inst);
                    }),
                );
                if (store.allInstances.length !== initialCount) {
                    await safeWriteJSONAsync(store.instanceFile, store.allInstances);
                    console.log("Nettoyage : Instances fantômes supprimées du fichier instances.json.");
                }
            }
            if (boot.accounts && typeof boot.accounts === "object") {
                store.allAccounts = boot.accounts.list || [];
                const lastUsed = boot.accounts.lastUsed;
                store.selectedAccountIdx =
                    typeof lastUsed === "number" && lastUsed >= 0 && lastUsed < store.allAccounts.length
                        ? lastUsed
                        : store.allAccounts.length > 0
                          ? 0
                          : null;
                await migrateSkins();
            }

            if (!store.globalSettings.theme) {
                store.globalSettings.theme = {
                    accent: "#007acc",
                    bg: "",
                    dim: 0.5,
                    blur: 5,
                    panelOpacity: 0.6,
                };
            }
            if (store.globalSettings.disableAnimations === undefined) {
                store.globalSettings.disableAnimations = false;
            }
            if (store.globalSettings.disableTransparency === undefined) {
                store.globalSettings.disableTransparency = false;
            }
            if (!store.globalSettings.language && boot.hasSettingsFile) {
                store.globalSettings.language = "fr";
            }

            if (store.globalSettings.defaultRam > store.maxSafeRam) {
                store.globalSettings.defaultRam = store.maxSafeRam;
                await safeWriteJSONAsync(store.settingsFile, store.globalSettings);
            }
            return;
        }

        await Promise.all([
            fsMkdir(store.dataDir, { recursive: true }),
            fsMkdir(store.instancesRoot, { recursive: true }),
            fsMkdir(store.langDir, { recursive: true }),
        ]);

        await Promise.all([
            (async () => {
                if (await existsSafe(store.settingsFile)) {
                    try {
                        const settingsContent = await fsReadText(store.settingsFile);
                        if (settingsContent) {
                            let parsed: any = null;
                            try {
                                parsed = JSON.parse(settingsContent);
                            } catch {
                                parsed = await readSecureJson(store.settingsFile);
                                if (parsed) {
                                    safeWriteJSONAsync(store.settingsFile, parsed);
                                    console.log("Settings migrés vers format clair.");
                                }
                            }
                            if (parsed) {
                                const legacyPlainKey =
                                    typeof parsed.cfApiKey === "string" && parsed.cfApiKey.trim() ? parsed.cfApiKey.trim() : "";
                                store.globalSettings = { ...store.globalSettings, ...parsed };
                                if (legacyPlainKey && store.cfApiKeyFile) {
                                    await writeSecureJson(store.cfApiKeyFile, {
                                        cfApiKey: legacyPlainKey,
                                    });
                                    await safeWriteJSONAsync(store.settingsFile, store.globalSettings);
                                }
                            }
                        }
                    } catch (e) {
                        console.error("Erreur critique lecture settings:", e);
                    }
                }
                if (store.cfApiKeyFile && (await existsSafe(store.cfApiKeyFile))) {
                    try {
                        const sec = await readSecureJson<{ cfApiKey?: string }>(store.cfApiKeyFile);
                        if (sec && typeof sec.cfApiKey === "string") {
                            store.globalSettings.cfApiKey = sec.cfApiKey;
                        }
                    } catch (e) {
                        console.error("Erreur lecture clé CurseForge chiffrée:", e);
                    }
                }
            })(),
            (async () => {
                if (await existsSafe(store.instanceFile)) {
                    try {
                        const content = await fsReadText(store.instanceFile);
                        if (content) {
                            let loadedInstances: any = null;
                            try {
                                loadedInstances = JSON.parse(content);
                            } catch {
                                loadedInstances = await readSecureJson(store.instanceFile);
                                if (Array.isArray(loadedInstances)) {
                                    await safeWriteJSONAsync(store.instanceFile, loadedInstances);
                                    console.log("Fichier instances.json déchiffré et remis en clair.");
                                }
                            }
                            if (Array.isArray(loadedInstances)) {
                                const initialCount = loadedInstances.length;
                                store.allInstances = loadedInstances.filter((inst: any) => inst.version !== "...");

                                await Promise.all(
                                    store.allInstances.map(async (inst: any) => {
                                        if (updateIconCache) {
                                            await updateIconCache(inst);
                                        }
                                    }),
                                );

                                if (store.allInstances.length !== initialCount) {
                                    await safeWriteJSONAsync(store.instanceFile, store.allInstances);
                                    console.log("Nettoyage : Instances fantômes supprimées du fichier instances.json.");
                                }
                            }
                        }
                    } catch (e) {
                        console.error("Erreur lecture instances:", e);
                    }
                }
            })(),
            (async () => {
                if (store.accountFile && (await existsSafe(store.accountFile))) {
                    try {
                        const parsed = await readSecureJson<{ list?: any[]; lastUsed?: number }>(store.accountFile);
                        if (parsed) {
                            store.allAccounts = parsed.list || [];
                            const lastUsed = parsed.lastUsed;
                            store.selectedAccountIdx =
                                typeof lastUsed === "number" && lastUsed >= 0 && lastUsed < store.allAccounts.length
                                    ? lastUsed
                                    : store.allAccounts.length > 0
                                      ? 0
                                      : null;
                            await migrateSkins();
                        }
                    } catch (e) {
                        console.error("Erreur lecture comptes chiffrés:", e);
                    }
                }
            })(),
        ]);

        if (!store.globalSettings.theme) {
            store.globalSettings.theme = {
                accent: "#007acc",
                bg: "",
                dim: 0.5,
                blur: 5,
                panelOpacity: 0.6,
            };
        }
        if (store.globalSettings.disableAnimations === undefined) {
            store.globalSettings.disableAnimations = false;
        }
        if (store.globalSettings.disableTransparency === undefined) {
            store.globalSettings.disableTransparency = false;
        }
        const hasSettingsFile = await existsSafe(store.settingsFile);
        if (!store.globalSettings.language && hasSettingsFile) {
            store.globalSettings.language = "fr";
        }

        if (store.globalSettings.defaultRam > store.maxSafeRam) {
            store.globalSettings.defaultRam = store.maxSafeRam;
            await safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        }
    };
}
