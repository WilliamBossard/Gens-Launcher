import { store } from "./store";
import { tauriInvoke } from "./tauri/client";
import { resolveInstanceFolder, resolveInstanceName, safeDir, safeWriteJSONAsync } from "./utils";
import { updateRPC } from "./discord";
import { loadNews } from "./ui/news";
import { renderUI, selectInstance } from "./ui/InstancesUI";
import { checkServerStatus } from "./ui/ServerUI";
import { updateJavaButtonsDisplay } from "./ui/SettingsUI";
import { setUIState } from "./launch/launchUI";

let _openModal: (...args: any[]) => any = () => {};
export function openModal(...args: any[]): any {
    return _openModal(...args);
}
let _closeModal: (...args: any[]) => any = () => {};
export function closeModal(...args: any[]): any {
    return _closeModal(...args);
}
let _updateOfflineUIState: (...args: any[]) => any = () => {};
export function updateOfflineUIState(...args: any[]): any {
    return _updateOfflineUIState(...args);
}
let _checkRealInternet: (...args: any[]) => any = () => {};
export function checkRealInternet(...args: any[]): any {
    return _checkRealInternet(...args);
}
let _handleInstanceDoubleClick: (...args: any[]) => any = () => {};
export function handleInstanceDoubleClick(...args: any[]): any {
    return _handleInstanceDoubleClick(...args);
}
let _toggleCategory: (...args: any[]) => any = () => {};
export function toggleCategory(...args: any[]): any {
    return _toggleCategory(...args);
}
let _restoreRunningInstances: (...args: any[]) => any = () => {};
export function restoreRunningInstances(...args: any[]): any {
    return _restoreRunningInstances(...args);
}


export function setupUICore(): void {
    let _restorePollInterval: ReturnType<typeof setInterval> | null = null;

    _restoreRunningInstances = async () => {
        if (_restorePollInterval) return;
        try {
            const stillRunning = await tauriInvoke<string[]>("cmd_get_still_running");
            if (!stillRunning || stillRunning.length === 0) return;
            stillRunning.forEach((rawId: string) => {
                const displayName = resolveInstanceName(rawId);
                store.activeInstances.add(displayName);
            });
            setUIState();
            renderUI();
            stillRunning.forEach((rawId: string) => {
                const displayName = resolveInstanceName(rawId);
                const inst = store.allInstances.find((i) => i.name === displayName);
                if (inst && !inst._tempSessionStart) inst._tempSessionStart = Date.now();
            });
            _restorePollInterval = setInterval(async () => {
                try {
                    const alive = await tauriInvoke<string[]>("cmd_get_still_running");
                    let changed = false;
                    for (const instanceId of [...store.activeInstances]) {
                        const folderSlug = resolveInstanceFolder(instanceId);
                        const stillUp = (alive || []).some(
                            (id: string) =>
                                id === instanceId || resolveInstanceName(id) === instanceId || safeDir(id) === folderSlug,
                        );
                        if (stillUp) continue;
                        store.activeInstances.delete(instanceId);
                        changed = true;
                        const inst = store.allInstances.find((i) => i.name === instanceId);
                        if (inst) {
                            const now = Date.now();
                            const sessionDuration = inst._tempSessionStart ? now - Number(inst._tempSessionStart) : 0;
                            inst._tempSessionStart = null;
                            if (sessionDuration > 0 && sessionDuration < 86400000) {
                                inst.playTime = (inst.playTime || 0) + sessionDuration;
                                inst.lastPlayed = now;
                                if (!inst.sessionHistory) inst.sessionHistory = [];
                                const d = new Date();
                                const today =
                                    d.getFullYear() +
                                    "-" +
                                    String(d.getMonth() + 1).padStart(2, "0") +
                                    "-" +
                                    String(d.getDate()).padStart(2, "0");
                                const existing = inst.sessionHistory.find((s: any) => s.date === today);
                                if (existing) existing.ms += sessionDuration;
                                else inst.sessionHistory.push({ date: today, ms: sessionDuration });
                                inst.sessionHistory = inst.sessionHistory.slice(-30);
                            }
                        }
                    }
                    if (changed) {
                        safeWriteJSONAsync(store.instanceFile, store.allInstances);
                        setUIState();
                        renderUI();
                        updateRPC();
                    }
                    if (store.activeInstances.size === 0 && _restorePollInterval) {
                        clearInterval(_restorePollInterval);
                        _restorePollInterval = null;
                    }
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in uiCore.ts:", e);
                }
            }, 5000);
        } catch (e) {
            console.error("Erreur restauration instances actives:", e);
        }
    };

    _handleInstanceDoubleClick = (idx: number) => {
        selectInstance(idx);
        const inst = store.allInstances[idx];
        if (!inst) return;
        if (!store.activeInstances.has(inst.name)) {
            const btn = document.getElementById("launch-btn");
            if (btn) btn.click();
        }
    };

    _toggleCategory = (element: HTMLElement, groupName: string) => {
        const grid = element.nextElementSibling as HTMLElement | null;
        const arrow = element.querySelector(".cat-arrow") as HTMLElement | null;
        if (!grid || !arrow) return;
        if (!store.globalSettings.collapsedGroups) store.globalSettings.collapsedGroups = {};
        const isCurrentlyHidden =
            grid.classList.contains("is-hidden") || grid.style.display === "none" || getComputedStyle(grid).display === "none";
        if (isCurrentlyHidden) {
            grid.classList.remove("is-hidden");
            grid.style.display = "grid";
            arrow.classList.remove("is-collapsed");
            arrow.style.transform = "rotate(0deg)";
            store.globalSettings.collapsedGroups[groupName] = false;
        } else {
            grid.classList.add("is-hidden");
            grid.style.display = "none";
            arrow.classList.add("is-collapsed");
            arrow.style.transform = "rotate(-90deg)";
            store.globalSettings.collapsedGroups[groupName] = true;
        }
        if (safeWriteJSONAsync) {
            safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        }
    };

    store.activeModal = null;
    _openModal = (modalId: string) => {
        if (store.activeModal && store.activeModal !== modalId) {
            closeModal(store.activeModal);
        }
        const modal = document.getElementById(modalId);
        if (modal) {
            modal.style.display = "block";
            store.activeModal = modalId;
        }
    };

    _closeModal = (modalId = "") => {
        const id = modalId || store.activeModal;
        if (!id) return;
        const modal = document.getElementById(id);
        if (modal) {
            modal.style.display = "none";
        }
        if (store.activeModal === id) {
            store.activeModal = null;
        }
    };

    store.isTrulyOnline = navigator.onLine;
    let _checkingInternet = false;
    _checkRealInternet = async () => {
        if (store?.globalSettings?.offlineMode) return;
        if (!navigator.onLine) {
            if (store.isTrulyOnline) {
                store.isTrulyOnline = false;
                updateOfflineUIState();
            }
            return;
        }
        if (_checkingInternet) return;
        _checkingInternet = true;
        try {
            const isOnline = await tauriInvoke<boolean>("cmd_check_internet");
            if (store?.globalSettings?.offlineMode) return;
            if (store.isTrulyOnline !== isOnline) {
                store.isTrulyOnline = isOnline;
                updateOfflineUIState();
                if (isOnline && checkServerStatus) checkServerStatus();
            }
        } catch (e) {
            console.warn("uiCore error:", e);
        } finally {
            _checkingInternet = false;
        }
    };

    setInterval(() => {
        if (store?.globalSettings?.offlineMode) return;
        if (typeof document !== "undefined" && document.hidden) return;
        checkRealInternet();
    }, 15000);

    if (typeof document !== "undefined") {
        document.addEventListener("visibilitychange", () => {
            if (!document.hidden) checkRealInternet();
        });
    }
    checkRealInternet();

    _updateOfflineUIState = () => {
        const isOffline = store.globalSettings.offlineMode || !store.isTrulyOnline;
        const elementsToDisable = [
            "btn-toolbar-catalog",
            "btn-toolbar-builder",
            "btn-open-catalog-mods",
            "btn-open-catalog-shaders",
            "btn-open-catalog-resourcepacks",
            "btn-update-modpack",
            "btn-check-mod-updates",
            "btn-check-launcher",
            "btn-ms-login",
            "btn-horizon-update",
            "btn-skin-acc",
            "settings-horizon-content",
        ];

        elementsToDisable.forEach((id) => {
            const el = document.getElementById(id);
            if (el) {
                if (isOffline) {
                    el.classList.add("offline-disabled");
                    if (id === "settings-horizon-content") {
                        el.style.pointerEvents = "none";
                    }
                } else {
                    el.classList.remove("offline-disabled");
                    if (id === "settings-horizon-content") {
                        el.style.pointerEvents = "auto";
                    }
                }
            }
        });

        if (updateJavaButtonsDisplay) {
            updateJavaButtonsDisplay();
        }

        const newsContainer = document.getElementById("news-container");
        if (newsContainer) {
            if (isOffline) {
                newsContainer.style.display = "none";
            } else if (store && store.globalSettings.enableNewsBanner === false) {
                newsContainer.style.display = "none";
            } else if (newsContainer.innerHTML.trim() !== "") {
                newsContainer.style.display = "block";
            } else if (loadNews) {
                loadNews();
            }
        }

        const serverBanner = document.getElementById("server-banner-container");
        if (serverBanner) {
            if (isOffline) {
                serverBanner.style.display = "none";
            } else if (store.globalSettings.serverIp && store.globalSettings.serverIp.trim() !== "") {
                checkServerStatus();
            }
        }
    };

    window.addEventListener("online", () => {
        checkRealInternet();
    });
    window.addEventListener("offline", () => {
        checkRealInternet();
    });
}
