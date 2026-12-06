// @ts-check
import { store } from "./store.js";
const fs = window.api.fs;

export function setupStorage() {
    window.loadStorage = async () => {
        /** @type {any} */
        let boot = null;
        try {
            boot = await window.api.invoke("bootstrap-storage");
        } catch (e) {
            console.warn("[Storage] Fallback FS bootstrap:", e);
        }

        if (boot && typeof boot === "object") {
            const parsedSettings = boot.settings;
            if (parsedSettings && typeof parsedSettings === "object") {
                const legacyPlainKey = typeof parsedSettings.cfApiKey === "string" && parsedSettings.cfApiKey.trim()
                    ? parsedSettings.cfApiKey.trim()
                    : "";
                store.globalSettings = { ...store.globalSettings, ...parsedSettings };
                if (legacyPlainKey && store.cfApiKeyFile && window.api?.security?.writeJSON) {
                    await window.api.security.writeJSON(store.cfApiKeyFile, { cfApiKey: legacyPlainKey });
                    await window.safeWriteJSONAsync(store.settingsFile, store.globalSettings);
                }
            }
            if (boot.cfApiKey && typeof boot.cfApiKey.cfApiKey === "string") {
                store.globalSettings.cfApiKey = boot.cfApiKey.cfApiKey;
            }
            if (Array.isArray(boot.instances)) {
                const initialCount = boot.instances.length;
                store.allInstances = boot.instances.filter((/** @type {any} */ inst) => inst.version !== "...");
                await Promise.all(store.allInstances.map(async (/** @type {any} */ inst) => {
                    if (window.updateIconCache) await window.updateIconCache(inst);
                }));
                if (store.allInstances.length !== initialCount) {
                    window.safeWriteJSONAsync(store.instanceFile, store.allInstances);
                    console.log("Nettoyage : Instances fantômes supprimées du fichier instances.json.");
                }
            }
            if (boot.accounts && typeof boot.accounts === "object") {
                store.allAccounts = boot.accounts.list || [];
                const lastUsed = boot.accounts.lastUsed;
                store.selectedAccountIdx = (typeof lastUsed === "number" && lastUsed >= 0 && lastUsed < store.allAccounts.length)
                    ? lastUsed
                    : (store.allAccounts.length > 0 ? 0 : null);
                if (window.migrateSkins) await window.migrateSkins();
            }

            if (!store.globalSettings.theme) {
                store.globalSettings.theme = { accent: "#007acc", bg: "", dim: 0.5, blur: 5, panelOpacity: 0.6 };
            }
            if (store.globalSettings.disableAnimations === undefined) store.globalSettings.disableAnimations = false;
            if (store.globalSettings.disableTransparency === undefined) store.globalSettings.disableTransparency = false;
            if (!store.globalSettings.language && boot.hasSettingsFile) store.globalSettings.language = "fr";

            if (store.globalSettings.defaultRam > store.maxSafeRam) {
                store.globalSettings.defaultRam = store.maxSafeRam;
                window.safeWriteJSONAsync(store.settingsFile, store.globalSettings);
            }
            return;
        }

        await Promise.all([
            fs.promises.mkdir(store.dataDir,       { recursive: true }),
            fs.promises.mkdir(store.instancesRoot, { recursive: true }),
            fs.promises.mkdir(store.langDir,       { recursive: true }),
        ]);

        await Promise.all([
            (async () => {
                if (await window.existsSafe(store.settingsFile)) {
                    try {
                        const settingsContent = await fs.promises.readFile(store.settingsFile, "utf8");
                        if (settingsContent) {
                            let parsed = null;
                            try {
                                parsed = JSON.parse(settingsContent);
                            } catch(_) {
                                parsed = await window.api.security.readJSONAsync(store.settingsFile);
                                if (parsed) {
                                    window.safeWriteJSONAsync(store.settingsFile, parsed);
                                    console.log("Settings migrés vers format clair.");
                                }
                            }
                            if (parsed) {
                                const legacyPlainKey = typeof parsed.cfApiKey === 'string' && parsed.cfApiKey.trim()
                                    ? parsed.cfApiKey.trim()
                                    : '';
                                store.globalSettings = { ...store.globalSettings, ...parsed };
                                if (legacyPlainKey && store.cfApiKeyFile && window.api?.security?.writeJSON) {
                                    await window.api.security.writeJSON(store.cfApiKeyFile, { cfApiKey: legacyPlainKey });
                                    await window.safeWriteJSONAsync(store.settingsFile, store.globalSettings);
                                }
                            }
                        }
                    } catch (e) { 
                        console.error("Erreur critique lecture settings:", e);
                    }
                }
                if (store.cfApiKeyFile && await window.existsSafe(store.cfApiKeyFile) && window.api?.security?.readJSONAsync) {
                    try {
                        const sec = await window.api.security.readJSONAsync(store.cfApiKeyFile);
                        if (sec && typeof sec.cfApiKey === 'string') {
                            store.globalSettings.cfApiKey = sec.cfApiKey;
                        }
                    } catch (e) {
                        console.error("Erreur lecture clé CurseForge chiffrée:", e);
                    }
                }
            })(),
            (async () => {
                if (await window.existsSafe(store.instanceFile)) {
                    try {
                        const content = await fs.promises.readFile(store.instanceFile, "utf8");
                        if (content) {
                            let loadedInstances = null;
                            try {
                                loadedInstances = JSON.parse(content);
                            } catch (e) {
                                loadedInstances = await window.api.security.readJSONAsync(store.instanceFile);
                                if (loadedInstances) {
                                    window.safeWriteJSONAsync(store.instanceFile, loadedInstances);
                                    console.log("Fichier instances.json déchiffré et remis en clair.");
                                }
                            }
                            if (loadedInstances) {
                                const initialCount = loadedInstances.length;
                                store.allInstances = loadedInstances.filter((/** @type {any} */ inst) => inst.version !== "...");
                                
                                await Promise.all(store.allInstances.map(async (/** @type {any} */ inst) => {
                                    if (window.updateIconCache) await window.updateIconCache(inst);
                                }));

                                if (store.allInstances.length !== initialCount) {
                                    window.safeWriteJSONAsync(store.instanceFile, store.allInstances);
                                    console.log("Nettoyage : Instances fantômes supprimées du fichier instances.json.");
                                }
                            }
                        }
                    } catch (e) { console.error("Erreur lecture instances:", e); }
                }
            })(),
            (async () => {
                if (store.accountFile && await window.existsSafe(store.accountFile)) {
                    try {
                        if (window.api.security && typeof window.api.security.readJSONAsync === 'function') {
                            const parsed = await window.api.security.readJSONAsync(store.accountFile);
                            if (parsed) {
                                store.allAccounts = parsed.list || [];
                                const lastUsed = parsed.lastUsed;
                                store.selectedAccountIdx = (typeof lastUsed === "number" && lastUsed >= 0 && lastUsed < store.allAccounts.length) 
                                    ? lastUsed 
                                    : (store.allAccounts.length > 0 ? 0 : null);
                                if (window.migrateSkins) await window.migrateSkins();
                            }
                        }
                    } catch (e) { console.error("Erreur lecture comptes chiffrés:", e); }
                }
            })(),
        ]);

        if (!store.globalSettings.theme) {
            store.globalSettings.theme = { accent: "#007acc", bg: "", dim: 0.5, blur: 5, panelOpacity: 0.6 };
        }
        if (store.globalSettings.disableAnimations === undefined) store.globalSettings.disableAnimations = false;
        if (store.globalSettings.disableTransparency === undefined) store.globalSettings.disableTransparency = false;
        const hasSettingsFile = await window.existsSafe(store.settingsFile);
        if (!store.globalSettings.language && hasSettingsFile) store.globalSettings.language = "fr";

        if (store.globalSettings.defaultRam > store.maxSafeRam) {
            store.globalSettings.defaultRam = store.maxSafeRam;
            window.safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        }
    };
}
