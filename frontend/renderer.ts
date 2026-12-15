import { ACHIEVEMENTS, checkAchievement } from "./src/achievements";
import { setupCloudActions } from "./src/ui/cloudActions";
import { setupConsole } from "./src/ui/console";
import { setupArchives } from "./src/archives";
import { setupAuth } from "./src/auth";
import { initRPC } from "./src/discord";
import { loadLanguage, populateLangDropdown, setupLang } from "./src/lang";
import { setupLauncher } from "./src/launch/launchUI";
import { setupLocalManagers } from "./src/localManagers";
import { setupStats } from "./src/stats";
import { loadStorage, setupStorage } from "./src/storage";
import { store } from "./src/store";
import { renderAccountManager, setupAccountUI, updateAccountDropdown } from "./src/ui/AccountUI";
import { checkCloudAtStartup, checkHorizonUpdateAtStartup, setupCloud } from "./src/ui/CloudUI";
import { abortAutoLaunch, processAutoLaunch, renderUI, setupInstances, updateVersionList } from "./src/ui/InstancesUI";
import { setupMods } from "./src/ui/ModsUI";
import { loadNews, setupNews } from "./src/ui/news";
import { checkServerStatus, setupServer } from "./src/ui/ServerUI";
import { renderUpdateTab, setupHorizonSettings, setupSettings } from "./src/ui/SettingsUI";
import { applyTheme, setupTheme } from "./src/ui/theme";
import { restoreRunningInstances, setupUICore, updateOfflineUIState } from "./src/uiCore";
import "./src/utils";
import { setupWorldsAndGallery } from "./src/worlds";
import { appApi, gameApi, getBootInfo, initPathToFileUrl, ipcOn, osUtils, pathUtils, updaterApi } from "./src/tauri/client";
import { setAbortAutoLaunchHandler, showCustomConfirm, showToast, sysLog, t } from "./src/utils";

initPathToFileUrl();
setAbortAutoLaunchHandler(abortAutoLaunch);

const os = osUtils;
const $ = <T extends HTMLElement = any>(id: string): T | null => document.getElementById(id) as T | null;

if (getBootInfo().isAutoLaunch) {
    store._isAutoLaunch = true;
    document.body.classList.add("is-auto-launch");
}

store._isAppImage = getBootInfo().isAppImage || false;

const _setupFunctions: Array<[string, () => void]> = [
    ["initRPC", initRPC],
    ["setupAuth", setupAuth],
    ["setupMods", setupMods],
    ["setupLauncher", setupLauncher],
    ["setupArchives", setupArchives],
    ["setupLang", setupLang],
    ["setupAccountUI", setupAccountUI],
    ["setupSettings", setupSettings],
    ["setupHorizonSettings", setupHorizonSettings],
    ["setupStats", setupStats],
    ["setupLocalManagers", setupLocalManagers],
    ["setupInstances", setupInstances],
    ["setupUICore", setupUICore],
    ["setupStorage", setupStorage],
    ["setupWorldsAndGallery", setupWorldsAndGallery],
    ["setupNews", setupNews],
    ["setupTheme", setupTheme],
    ["setupServer", setupServer],
    ["setupCloud", setupCloud],
];

for (const [name, fn] of _setupFunctions) {
    try {
        fn();
    } catch (e) {
        console.error(`[Init] Erreur dans ${name} :`, e);
        showToast(`Erreur d'initialisation : ${name}`, "error");
    }
}

const disableBrowserAutofill = (el: Element | null) => {
    if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
        if (!el.getAttribute("autocomplete")) el.setAttribute("autocomplete", "off");
        if (el.getAttribute("spellcheck") === null) el.setAttribute("spellcheck", "false");
    }
};
document.addEventListener("DOMContentLoaded", () => {
    document.querySelectorAll("input, textarea").forEach(disableBrowserAutofill);
});
document.addEventListener("focusin", (e) => {
    disableBrowserAutofill(e.target as Element | null);
});

ipcOn("update-msg", (data: any) => {
    const text = data.key && store.currentLangObj[data.key] ? store.currentLangObj[data.key] : data.text;
    showToast(text, data.type);
    const statusDiv = $("update-status");
    if (statusDiv) statusDiv.innerText = text;
});

ipcOn("update-available-prompt", async (info: any) => {
    store.pendingLauncherUpdate = info;
    if (getBootInfo().isAutoLaunch) return;
    const badge = $("settings-update-badge");
    if (badge) badge.style.display = "block";
    const tabBadge = $("updates-tab-badge");
    if (tabBadge) tabBadge.style.display = "block";
    renderUpdateTab();
    const isLinuxDeb = Boolean(info?.isDeb) || (getBootInfo().platform === "linux" && !store._isAppImage);
    if (store.globalSettings.autoDownloadUpdates && !isLinuxDeb) {
        showToast(t("msg_update_found_bg", "Mise à jour trouvée ! Téléchargement en arrière-plan..."), "info");
        updaterApi.downloadUpdate();
    } else {
        const title = t("lbl_new_version", "Nouvelle version disponible :");
        showToast(`${title} v${info.version}`, "success");
    }
});

ipcOn("update-progress", (pct: number) => {
    const statusDiv = $("update-status");
    if (statusDiv) statusDiv.innerText = `${t("msg_update_downloading", "Téléchargement en cours... (Patientez)")} ${pct}%`;
    const overlay = $("loading-overlay");
    const percentDiv = $("loading-percent");
    const textDiv = $("loading-text");
    const isSettingsOpen = $("modal-settings")?.style.display === "flex";
    if (!store.globalSettings.autoDownloadUpdates || isSettingsOpen) {
        if (overlay && percentDiv && textDiv) {
            overlay.style.display = "flex";
            percentDiv.innerText = pct + "%";
            textDiv.innerText = t("msg_update_downloading", "Téléchargement de la mise à jour...");
        }
    }
});

ipcOn("update-downloaded", async () => {
    const overlay = $("loading-overlay");
    if (overlay) overlay.style.display = "none";
    const msg = t("msg_update_restart", "Mise à jour prête ! Voulez-vous redémarrer maintenant ?");
    if (await showCustomConfirm(msg)) {
        updaterApi.confirmUpdate();
        updaterApi.restartApp();
    } else {
        const statusDiv = $("update-status");
        if (statusDiv) statusDiv.innerText = t("msg_update_later", "Mise à jour prête. Redémarrez plus tard.");

        const btn = $("btn-start-update") as HTMLButtonElement | null;
        if (btn) {
            btn.disabled = false;
            btn.innerText = t("btn_restart_update", "Redémarrer pour mettre à jour");
            btn.onclick = () => {
                updaterApi.confirmUpdate();
                updaterApi.restartApp();
            };
        }
    }
});


async function init(): Promise<void> {
    try {
        const totalRamMB = Math.floor(os.totalmem() / (1024 * 1024));
        store.maxSafeRam = Math.max(1024, totalRamMB - 2048);
        const ramInputs = ["new-ram-input", "new-ram-slider", "global-ram-input", "global-ram-slider", "edit-ram-input", "edit-ram-slider"];
        ramInputs.forEach((id) => {
            const el = $<HTMLInputElement>(id);
            if (el) el.max = String(store.maxSafeRam);
        });
        const appVer = $("app-version");
        if (appVer) appVer.innerText = "v" + getBootInfo().version;
        await loadStorage();
        store._isStorageLoaded = true;
        updaterApi.setAutoDownload(store.globalSettings.autoDownloadUpdates);
        appApi.setOfflineMode(store.globalSettings.offlineMode);
        updateOfflineUIState();
        if (store._pendingAutoLaunch && processAutoLaunch) {
            processAutoLaunch(store._pendingAutoLaunch);
        }
        applyTheme();
        populateLangDropdown();
        if (!store.globalSettings.language) {
            const firstLaunch = $("modal-first-launch");
            if (firstLaunch) firstLaunch.style.display = "flex";
        } else if (loadLanguage) {
            await loadLanguage(store.globalSettings.language);
        }
        renderUI();
        renderAccountManager();
        updateAccountDropdown();
        if (!getBootInfo().isAutoLaunch) {
            appApi.showWindow();
        }
        window.dispatchEvent(new Event("resize"));
        restoreRunningInstances();
        loadNews().catch((e: any) => sysLog("Erreur chargement news: " + (e?.message || e), true));
        setTimeout(() => {
            checkCloudAtStartup();
            checkHorizonUpdateAtStartup();
        }, 1200);
        checkServerStatus().catch((e: any) => sysLog("Erreur statut serveur: " + (e?.message || e), true));
        if (store._serverStatusInterval) clearInterval(store._serverStatusInterval);
        store._serverStatusInterval = setInterval(() => {
            if (store.globalSettings.serverIp?.trim()) checkServerStatus();
        }, 120000);
        window.addEventListener(
            "beforeunload",
            () => {
                if (store._serverStatusInterval) {
                    clearInterval(store._serverStatusInterval);
                    store._serverStatusInterval = null;
                }
            },
            { once: true },
        );
        try {
            const cached = await gameApi.getMojangVersions(false);
            if (Array.isArray(cached) && cached.length > 0) {
                store.rawVersions = cached;
                updateVersionList(false);
            }
        } catch (_) {}

        (async () => {
            try {
                const fresh = await gameApi.getMojangVersions(true);
                if (Array.isArray(fresh) && fresh.length > 0) {
                    store.rawVersions = fresh;
                    updateVersionList(false);
                }
            } catch (_) {}
        })();
    } catch (e) {
        console.error("Critical error in init():", e);
        appApi.showWindow();
    }
}

setupConsole();
setupCloudActions();
init().catch((e) => console.error("[INIT FATAL]", e));