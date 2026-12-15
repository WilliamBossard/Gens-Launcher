import { mergeInstanceConfigFromDisk, writeInstanceMetaForCloud } from "../launch/launchCore";
import { store } from "../store";
import { checkOffline, escapeHTML, et, existsSafe, getHorizonWritePath, hideLoading, isPathInsideDir, safeDir, safeWriteJSONAsync, showCustomConfirm, showLoading, showToast, sysLog, t, updateLoadingPercent, yieldUI } from "../utils";
import { closeManagedModal, openManagedModal, showJavaTypeModal } from "./ModalManager";
import { hasSystemJavaForVersion } from "./settings/JavaScanner";
import { appApi, clipboardUtils, copyImageToSandbox, fsUtils, getBootInfo, getFilePath, horizonApi, instanceApi, ipcOn, javaApi, pathUtils, shellUtils, updaterApi, writeSecureJson } from "../tauri/client";
import { populateLangDropdown } from "../lang";
import { applyTheme } from "./theme";
import { loadNews } from "./news";
import { checkRealInternet, updateOfflineUIState } from "../uiCore";
import { clearHorizonUpdateBadges, horizonScheduleCloudRefresh } from "./cloudActions";
import { invalidateCloudCache } from "./CloudUI";
import { selectInstance } from "./InstancesUI";
import { checkServerStatus } from "./ServerUI";

let _addCustomJava: (...args: any[]) => any = () => {};
export function addCustomJava(...args: any[]): any {
    return _addCustomJava(...args);
}
let _changeHorizonProvider: (...args: any[]) => any = () => {};
export function changeHorizonProvider(...args: any[]): any {
    return _changeHorizonProvider(...args);
}
let _checkLauncherUpdates: (...args: any[]) => any = () => {};
export function checkLauncherUpdates(...args: any[]): any {
    return _checkLauncherUpdates(...args);
}
let _cleanHorizonCloud: (...args: any[]) => any = () => {};
export function cleanHorizonCloud(...args: any[]): any {
    return _cleanHorizonCloud(...args);
}
let _closeGlobalSettings: (...args: any[]) => any = () => {};
export function closeGlobalSettings(...args: any[]): any {
    return _closeGlobalSettings(...args);
}
let _deleteJava: (...args: any[]) => any = () => {};
export function deleteJava(...args: any[]): any {
    return _deleteJava(...args);
}
let _disconnectHorizon: (...args: any[]) => any = () => {};
export function disconnectHorizon(...args: any[]): any {
    return _disconnectHorizon(...args);
}
let _downloadJavaAuto: (...args: any[]) => any = () => {};
export function downloadJavaAuto(...args: any[]): any {
    return _downloadJavaAuto(...args);
}
let _exportDiagnosticReport: (...args: any[]) => any = () => {};
export function exportDiagnosticReport(...args: any[]): any {
    return _exportDiagnosticReport(...args);
}
let _getFriendlyJavaName: (...args: any[]) => any = () => {};
export function getFriendlyJavaName(...args: any[]): any {
    return _getFriendlyJavaName(...args);
}
let _handleHorizonInstall: (...args: any[]) => any = () => {};
export function handleHorizonInstall(...args: any[]): any {
    return _handleHorizonInstall(...args);
}
let _openGlobalSettings: (...args: any[]) => any = () => {};
export function openGlobalSettings(...args: any[]): any {
    return _openGlobalSettings(...args);
}
let _refreshHorizonUI: (...args: any[]) => any = () => {};
export function refreshHorizonUI(...args: any[]): any {
    return _refreshHorizonUI(...args);
}
let _renderUpdateTab: (...args: any[]) => any = () => {};
export function renderUpdateTab(...args: any[]): any {
    return _renderUpdateTab(...args);
}
let _runHorizon: (...args: any[]) => any = () => {};
export function runHorizon(...args: any[]): any {
    return _runHorizon(...args);
}
let _runHorizonLogin: (...args: any[]) => any = () => {};
export function runHorizonLogin(...args: any[]): any {
    return _runHorizonLogin(...args);
}
let _saveDefaultOptions: (...args: any[]) => any = () => {};
export function saveDefaultOptions(...args: any[]): any {
    return _saveDefaultOptions(...args);
}
let _saveDefaultServers: (...args: any[]) => any = () => {};
export function saveDefaultServers(...args: any[]): any {
    return _saveDefaultServers(...args);
}
let _saveGlobalSettings: (...args: any[]) => any = () => {};
export function saveGlobalSettings(...args: any[]): any {
    return _saveGlobalSettings(...args);
}
let _saveHorizonConfig: (...args: any[]) => any = () => {};
export function saveHorizonConfig(...args: any[]): any {
    return _saveHorizonConfig(...args);
}
let _scanJavaVersions: (...args: any[]) => any = () => {};
export function scanJavaVersions(...args: any[]): any {
    return _scanJavaVersions(...args);
}
let _startLauncherUpdate: (...args: any[]) => any = () => {};
export function startLauncherUpdate(...args: any[]): any {
    return _startLauncherUpdate(...args);
}
let _switchTabGlob: (...args: any[]) => any = () => {};
export function switchTabGlob(...args: any[]): any {
    return _switchTabGlob(...args);
}
let _toggleDeltaThresholdRow: (...args: any[]) => any = () => {};
export function toggleDeltaThresholdRow(...args: any[]): any {
    return _toggleDeltaThresholdRow(...args);
}
let _updateJavaButtonsDisplay: (...args: any[]) => any = () => {};
export function updateJavaButtonsDisplay(...args: any[]): any {
    return _updateJavaButtonsDisplay(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;
const $ = (id: string): any => document.getElementById(id);
const translate = (k: string, fallback = ""): string => (t ? t(k, fallback) : fallback || k);

export function setupSettings(): void {
    let _javaScanDone = false;
    let _javaScanInProgress = false;


    _updateJavaButtonsDisplay = async () => {
        let cachedScanRes: any = null;
        const javaVersions = [25, 21, 17, 8];
        const managedStatus: Record<string, boolean> = await javaApi.getManagedStatus(javaVersions)
            .catch(() => ({}));
        for (const v of javaVersions) {
            const btn = $("btn-dl-java-" + v);
            if (!btn) continue;
            const isLauncherInstalled = Boolean(managedStatus?.[String(v)]);
            let isSystemInstalled = false;
            if (!isLauncherInstalled) {
                try {
                    if (!cachedScanRes) cachedScanRes = await javaApi.scan();
                    const res = cachedScanRes;
                    if (res?.success) {
                        isSystemInstalled = hasSystemJavaForVersion(res.paths, v);
                    }
                } catch (err: any) {
                    if (err?.code !== "ENOENT") console.error("[GensLauncher] Erreur interceptée: " + err.message);
                }
            }
            btn.onclick = null;
            const isOffline = store.globalSettings.offlineMode || !store.isTrulyOnline;

            if (isLauncherInstalled) {
                btn.setAttribute("data-i18n", "btn_java_delete");
                btn.textContent = translate("btn_java_delete", "Supprimer");
                btn.style.color = "#f87171";
                btn.style.borderColor = "#f87171";
                btn.disabled = false;
                btn.style.cursor = "pointer";
                btn.classList.remove("offline-disabled");
                btn.onclick = () => deleteJava(v);
            } else if (isSystemInstalled) {
                btn.setAttribute("data-i18n", "btn_java_installed");
                btn.textContent = translate("btn_java_installed", "Installé (Système)");
                btn.style.color = "#17B139";
                btn.style.borderColor = "#17B139";
                btn.disabled = true;
                btn.style.cursor = "default";
                btn.classList.remove("offline-disabled");
            } else {
                btn.setAttribute("data-i18n", "btn_java_dl");
                btn.textContent = translate("btn_java_dl", "Télécharger");
                btn.style.color = "";
                btn.style.borderColor = "";
                btn.disabled = false;
                btn.style.cursor = "pointer";
                if (isOffline) {
                    btn.classList.add("offline-disabled");
                    btn.onclick = () => {
                        showToast(t("msg_err_offline", "Cette fonctionnalité nécessite une connexion internet."), "error");
                    };
                } else {
                    btn.classList.remove("offline-disabled");
                    btn.onclick = () => downloadJavaAuto(v);
                }
            }
        }
    };

    _openGlobalSettings = () => {
        openManagedModal("modal-settings");
        $("current-app-version").textContent = getBootInfo().version || "1.0.0";
        renderUpdateTab();
        populateLangDropdown();
        $("global-ram-input").value = store.globalSettings.defaultRam;
        $("global-ram-slider").value = store.globalSettings.defaultRam;
        $("global-cf-api").value = store.globalSettings.cfApiKey || "";
        $("global-server-ip").value = store.globalSettings.serverIp || "";
        $("global-accent").value = store.globalSettings.theme?.accent || "#007acc";
        $("global-bg-path").value = store.globalSettings.theme?.bg || "";
        $("global-bg-dim").value = store.globalSettings.theme?.dim || 0.5;
        $("global-bg-blur").value = store.globalSettings.theme?.blur || 5;
        $("global-panel-opacity").value =
            store.globalSettings.theme?.panelOpacity !== undefined ? store.globalSettings.theme.panelOpacity : 0.6;
        $("global-visibility").value = store.globalSettings.launcherVisibility || "keep";
        $("global-enable-news").value = store.globalSettings.enableNewsBanner !== false ? "true" : "false";
        $("global-discord-rpc").value = store.globalSettings.disableRPC ? "false" : "true";
        $("global-multi-inst").value = store.globalSettings.multiInstance ? "true" : "false";
        $("global-auto-update").value = store.globalSettings.autoDownloadUpdates ? "true" : "false";
        $("global-disable-animations").value = store.globalSettings.disableAnimations ? "true" : "false";
        $("global-disable-transparency").value = store.globalSettings.disableTransparency ? "true" : "false";
        $("global-offline-mode").value = store.globalSettings.offlineMode ? "true" : "false";
        if ($("global-fast-verify")) $("global-fast-verify").value = store.globalSettings.fastSizeOnly ? "true" : "false";
        const optSelect = $("global-options-source");
        optSelect.innerHTML = `<option value='none'>-- ${translate("opt_none_disable", "Aucun (Désactiver)")} --</option>`;
        {
            const frag = document.createDocumentFragment();
            store.allInstances.forEach((inst, i) => {
                const opt = document.createElement("option");
                opt.value = String(i);
                opt.textContent = inst.name;
                if (inst.name === store.globalSettings.defaultOptionsInstance) opt.selected = true;
                frag.appendChild(opt);
            });
            optSelect.appendChild(frag);
        }
        const srvSelect = $("global-servers-source");
        srvSelect.innerHTML = `<option value='none'>-- ${translate("opt_none_disable", "Aucun (Désactiver)")} --</option>`;
        {
            const frag = document.createDocumentFragment();
            store.allInstances.forEach((inst, i) => {
                const opt = document.createElement("option");
                opt.value = String(i);
                opt.textContent = inst.name;
                if (inst.name === store.globalSettings.defaultServersInstance) opt.selected = true;
                frag.appendChild(opt);
            });
            srvSelect.appendChild(frag);
        }
        switchTabGlob("tab-glob-gen");
        document.querySelectorAll("#modal-settings .settings-content").forEach((el) => {
            el.scrollTop = 0;
        });
        setTimeout(() => {
            scanJavaVersions("global-java", true, false, store.globalSettings.defaultJavaPath);
            updateJavaButtonsDisplay();
        }, 0);
    };

    _closeGlobalSettings = () => {
        document.querySelectorAll("#modal-settings .settings-content").forEach((el) => {
            el.scrollTop = 0;
        });
        closeManagedModal("modal-settings");
    };

    const persistSettingsAndCfKey = async (): Promise<void> => {
        if (store.cfApiKeyFile && writeSecureJson) {
            try {
                if (store.globalSettings.cfApiKey) {
                    await writeSecureJson(store.cfApiKeyFile, { cfApiKey: store.globalSettings.cfApiKey });
                } else if (await existsSafe(store.cfApiKeyFile)) {
                    await fs.promises.rm(store.cfApiKeyFile, { force: true });
                }
            } catch (secErr: any) {
                console.warn("Impossible de chiffrer la clé API CurseForge:", secErr?.message || secErr);
            }
        }
        await safeWriteJSONAsync(store.settingsFile, store.globalSettings);
    };

    _saveGlobalSettings = async () => {
        let rawRam = parseInt($("global-ram-input").value, 10) || 4096;
        if (rawRam < 128) rawRam = rawRam * 1024;
        store.globalSettings.defaultRam = Math.max(1024, rawRam);
        store.globalSettings.defaultJavaPath = $("global-java").value;
        store.globalSettings.cfApiKey = $("global-cf-api").value.trim();
        store.globalSettings.serverIp = $("global-server-ip").value.trim();
        store.globalSettings.launcherVisibility = $("global-visibility").value;
        store.globalSettings.enableNewsBanner = $("global-enable-news").value === "true";
        store.globalSettings.disableRPC = $("global-discord-rpc").value === "false";
        store.globalSettings.multiInstance = $("global-multi-inst").value === "true";
        store.globalSettings.autoDownloadUpdates = $("global-auto-update").value === "true";
        store.globalSettings.disableAnimations = $("global-disable-animations").value === "true";
        store.globalSettings.disableTransparency = $("global-disable-transparency").value === "true";
        store.globalSettings.offlineMode = $("global-offline-mode").value === "true";
        if ($("global-fast-verify")) store.globalSettings.fastSizeOnly = $("global-fast-verify").value === "true";
        updaterApi.setAutoDownload(store.globalSettings.autoDownloadUpdates);
        appApi.setOfflineMode(store.globalSettings.offlineMode);
        updateOfflineUIState();
        if (!store.globalSettings.offlineMode && checkRealInternet) checkRealInternet();
        checkServerStatus();

        const newsContainer = $("news-container");
        if (newsContainer) {
            if (store.globalSettings.enableNewsBanner === false) {
                newsContainer.style.display = "none";
            } else if (loadNews) {
                loadNews();
            }
        }

        const isManagedBgFile = (candidatePath: string): boolean => {
            if (!candidatePath || !isPathInsideDir(candidatePath, store.dataDir)) return false;
            const resolvedCand = path.resolve(candidatePath);
            const resolvedRoot = path.resolve(store.dataDir);
            const sameDir =
                getBootInfo().platform === "win32"
                    ? path.dirname(resolvedCand).toLowerCase() === resolvedRoot.toLowerCase()
                    : path.dirname(resolvedCand) === resolvedRoot;
            return sameDir && /^background_copy\.(png|jpe?g|gif|webp|bmp|ico)$/i.test(path.basename(resolvedCand));
        };

        let bgPath = $("global-bg-path").value.trim();
        const prevBg = store.globalSettings.theme?.bg || "";
        if (bgPath) {
            if (!isPathInsideDir(bgPath, store.dataDir)) {
                const result = await copyImageToSandbox(bgPath, "background_copy");
                if (result.success) {
                    if (prevBg && isManagedBgFile(prevBg) && prevBg !== result.destPath) {
                        try {
                            await fs.promises.unlink(prevBg);
                        } catch (_: any) {
                            if (_ && _.code !== "ENOENT") console.warn("Ignored error in SettingsUI.ts:", _);
                        }
                    }
                    bgPath = result.destPath;
                } else {
                    showToast(translate("msg_err_bg_type", "Format d'image non supporté ou invalide."), "error");
                    bgPath = prevBg;
                }
            }
        } else if (prevBg && isManagedBgFile(prevBg)) {
            try {
                await fs.promises.unlink(prevBg);
            } catch (_: any) {
                if (_ && _.code !== "ENOENT") console.warn("Ignored error in SettingsUI.ts:", _);
            }
        }
        const rawAccent = $("global-accent").value;
        const accent = /^#[0-9a-fA-F]{3,8}$/.test(rawAccent) ? rawAccent : "#007acc";
        const rawDim = parseFloat($("global-bg-dim").value);
        const rawBlur = parseInt($("global-bg-blur").value, 10);
        const rawOp = parseFloat($("global-panel-opacity").value);
        store.globalSettings.theme = {
            accent,
            bg: bgPath,
            dim: Math.max(0, Math.min(0.95, Number.isNaN(rawDim) ? 0.5 : rawDim)),
            blur: Math.max(0, Math.min(50, Number.isNaN(rawBlur) ? 5 : rawBlur)),
            panelOpacity: Math.max(0.1, Math.min(1, Number.isNaN(rawOp) ? 0.6 : rawOp)),
        };
        await persistSettingsAndCfKey();
        if (store.selectedInstanceIdx !== null) selectInstance(store.selectedInstanceIdx);
        else applyTheme();
        closeGlobalSettings();
    };

    _saveDefaultOptions = async () => {
        const idx = $("global-options-source").value;
        if (idx === "none") {
            await instanceApi.setDefaultProfile("options", null);
            store.globalSettings.defaultOptionsInstance = null;
            await persistSettingsAndCfKey();
            showToast(translate("msg_profile_disabled", "Profil par défaut désactivé."), "info");
            return;
        }
        if (idx === "") return;
        const inst = store.allInstances[idx];
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        const ok = await instanceApi.setDefaultProfile("options", instDir);
        if (ok) {
            store.globalSettings.defaultOptionsInstance = inst.name;
            await persistSettingsAndCfKey();
            showToast(translate("msg_options_saved", "Options sauvegardées avec succès"), "success");
        } else {
            showToast(translate("msg_no_options_found", "Aucun options.txt trouvé. Lancez le jeu au moins une fois !"), "error");
        }
    };

    _saveDefaultServers = async () => {
        const idx = $("global-servers-source").value;
        if (idx === "none") {
            await instanceApi.setDefaultProfile("servers", null);
            store.globalSettings.defaultServersInstance = null;
            await persistSettingsAndCfKey();
            showToast(translate("msg_profile_disabled", "Profil par défaut désactivé."), "info");
            return;
        }
        if (idx === "") return;
        const inst = store.allInstances[parseInt(idx, 10)];
        if (!inst) return;
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        const ok = await instanceApi.setDefaultProfile("servers", instDir);
        if (ok) {
            store.globalSettings.defaultServersInstance = inst.name;
            await persistSettingsAndCfKey();
            showToast(translate("msg_profile_saved", "Profil sauvegardé !"), "success");
        } else {
            showToast(translate("msg_no_options_found", "Aucun servers.dat trouvé. Lancez le jeu au moins une fois !"), "error");
        }
    };

    _addCustomJava = (input: HTMLInputElement, selectId: string) => {
        const file = input.files?.[0];
        if (!file) return;
        const filePath = typeof file === "string" ? file : getFilePath(file);
        input.value = "";
        const baseName = pathUtils.basename(filePath).toLowerCase();
        const validNames = ["java", "javaw", "java.exe", "javaw.exe"];
        if (!validNames.includes(baseName)) {
            showToast(translate("msg_err_java", "Erreur Java") + ` : "${baseName}" n'est pas un exécutable Java valide.`, "error");
            return;
        }
        const selectEl = $(selectId) as HTMLSelectElement | null;
        if (!selectEl) return;
        const exists = Array.from(selectEl.options).some((o) => o.value === filePath);
        if (!exists) {
            const opt = document.createElement("option");
            opt.value = filePath;
            opt.textContent = getFriendlyJavaName(filePath) + translate("lbl_manual", " (Manuel)");
            selectEl.appendChild(opt);
        }
        selectEl.value = filePath;
    };

    _getFriendlyJavaName = (jPath: string) => {
        if (!jPath || jPath === "javaw") return translate("opt_java_sys_default");
        let name = "Java";
        const jPathLower = jPath.toLowerCase();
        if (
            jPathLower.includes("1.8.0") ||
            jPathLower.includes("jre8") ||
            jPathLower.includes("jdk8") ||
            jPathLower.includes("jdk-8") ||
            jPathLower.includes("jre-8")
        ) {
            name = "Java 8";
        } else {
            const match = jPathLower.match(/jre(\d+)/) || jPathLower.match(/jdk-?(\d+)/) || jPathLower.match(/jre-?(\d+)/);
            if (match) name = `Java ${match[1]}`;
        }

        let source = "Local";
        if (jPath.includes("GensLauncher")) source = "Gens Launcher";
        else if (jPath.includes(".minecraft")) source = translate("lbl_mc_official");
        return `${name} (${source})`;
    };

    _scanJavaVersions = async (targetSelectId = null, silent = false, forceRescan = true, targetValue = null) => {
        if (_javaScanInProgress) return;
        _javaScanInProgress = true;
        try {
            if (!silent) $("status-text").textContent = translate("msg_search_java");
            const selectId = targetSelectId || ($("modal-settings").style.display === "flex" ? "global-java" : "edit-javapath");
            const selectEl = $(selectId) as HTMLSelectElement | null;
            if (!selectEl) return;
            const savedValue = targetValue !== null ? targetValue : selectEl.value;
            if (silent && !forceRescan && _javaScanDone && selectEl.options.length > 1) {
                selectEl.value = savedValue || selectEl.value;
                return;
            }
            selectEl.innerHTML =
                selectId === "global-java"
                    ? `<option value="javaw">${et("opt_java_sys")}</option>`
                    : `<option value="">${et("opt_java_global")}</option><option value="javaw">${et("opt_java_sys")}</option>`;

            let found = 0;
            try {
                const result = await javaApi.scan({ forceRefresh: Boolean(forceRescan) }) as any;
                if (result?.success && result.paths) {
                    for (const full of result.paths) {
                        const opt = document.createElement("option");
                        opt.value = full;
                        opt.textContent = getFriendlyJavaName(full);
                        selectEl.appendChild(opt);
                        found++;
                    }
                }
            } catch (e) {
                console.error("Error scanning java via IPC:", e);
            }

            if (savedValue && savedValue !== "javaw" && savedValue !== "") {
                const exists = Array.from(selectEl.options).some((o) => o.value === savedValue);
                if (!exists) {
                    const opt = document.createElement("option");
                    opt.value = savedValue;
                    opt.textContent = getFriendlyJavaName(savedValue) + t("lbl_manual", " (Manuel)");
                    selectEl.appendChild(opt);
                }
            }

            selectEl.value = savedValue || selectEl.value;
            _javaScanDone = true;
            if (!silent) showToast(`${found} ${translate("msg_java_found")}`, "info");
            $("status-text").textContent = translate("status_ready", "Prêt");
        } finally {
            _javaScanInProgress = false;
        }
    };

    let _downloadJavaInProgress = false;

    _deleteJava = async (version: any) => {
        const confirmMsg = translate("msg_delete_java_confirm", "Voulez-vous vraiment supprimer Java {version} de votre PC ?").replace(
            "{version}",
            String(version),
        );
        if (await showCustomConfirm(confirmMsg, true)) {
            showLoading(translate("msg_deleting", "Suppression en cours..."));
            await yieldUI();
            try {
                const delRes = await javaApi.delete({ version: Number(version) }) as any;
                if (!delRes?.success) {
                    throw new Error(delRes?.error || "Impossible de supprimer Java.");
                }
                if (
                    store.globalSettings.defaultJavaPath &&
                    (store.globalSettings.defaultJavaPath.includes(`jre${version}`) ||
                        store.globalSettings.defaultJavaPath.includes(`jdk${version}`))
                ) {
                    store.globalSettings.defaultJavaPath = "javaw";
                    await persistSettingsAndCfKey();
                }
                showToast(translate("msg_java_deleted", "Java {version} a été supprimé.").replace("{version}", String(version)), "success");
                updateJavaButtonsDisplay();
                scanJavaVersions("global-java", true, true);
            } catch (e: any) {
                showToast(translate("msg_err_delete", "Erreur : ") + e.message, "error");
            } finally {
                hideLoading();
            }
        }
    };

    _downloadJavaAuto = async (version = 21) => {
        if (_downloadJavaInProgress) {
            showToast(translate("msg_java_already_installing", "Une installation Java est déjà en cours."), "info");
            return null;
        }
        const type = await showJavaTypeModal(version);
        if (!type) return null;
        _downloadJavaInProgress = true;
        showLoading(translate("msg_dl_java", "Téléchargement de Java") + ` ${version} (${type.toUpperCase()})...`);
        await yieldUI();
        const progressId = `java-${type}-${version}-${Date.now()}`;
        const unsubscribeDl = ipcOn("download-progress", (p: any) => {
            if (p?.progressId !== progressId) return;
            const percentElement = $("loading-percent");
            if (percentElement && p.totalBytes > 0) {
                percentElement.textContent = p.percent + "%";
            }
        });
        try {
            const installRes = await javaApi.installAdoptium({
                version: Number(version),
                type,
                progressId,
            }) as any;
            if (!installRes?.success || !installRes.exePath) {
                throw new Error(installRes?.error || translate("msg_err_java_not_found", "Exécutable Java introuvable."));
            }
            const exePath = installRes.exePath;
            showToast(translate("msg_java_installed_success", "Java installé avec succès !"), "success");
            updateJavaButtonsDisplay();
            if (scanJavaVersions) {
                scanJavaVersions("global-java", true, true).then(() => {
                    const javaSelect = $("global-java");
                    if (javaSelect) javaSelect.value = exePath;
                });
            }
            return exePath;
        } catch (e: any) {
            showToast(translate("msg_err_java", "Erreur Java") + " : " + e.message, "error");
            return null;
        } finally {
            if (unsubscribeDl) unsubscribeDl();
            const percentElement = $("loading-percent");
            if (percentElement) percentElement.textContent = "";
            _downloadJavaInProgress = false;
            hideLoading();
        }
    };

    _checkLauncherUpdates = async () => {
        const statusDiv = $("update-status");
        if (statusDiv) statusDiv.textContent = translate("msg_check_updates");
        try {
            const res = await updaterApi.checkForUpdates() as any;
            if (!res.success && statusDiv) statusDiv.textContent = translate("msg_update_check_error");
        } catch (_) {
            if (statusDiv) statusDiv.textContent = translate("msg_update_unreachable");
        }
    };

    _exportDiagnosticReport = async () => {
        const btn = $("btn-export-diagnostic");
        if (btn) btn.disabled = true;
        try {
            const res = await appApi.exportDiagnostic();
            if (res?.canceled) return;
            if (res?.success) {
                showToast(translate("msg_diagnostic_exported", "Rapport de diagnostic exporté avec succès."), "success");
            } else {
                showToast(res?.error || translate("msg_diagnostic_error", "Impossible d'exporter le diagnostic."), "error");
            }
        } catch (e: any) {
            showToast(e?.message || "Erreur export diagnostic", "error");
        } finally {
            if (btn) btn.disabled = false;
        }
    };

    _renderUpdateTab = () => {
        const container = $("update-available-container");
        const tabBadge = $("updates-tab-badge");
        const checkBtn = $("btn-check-launcher");
        const verBadge = $("new-version-badge");
        const changelog = $("update-changelog");
        const startBtn = $("btn-start-update");
        const aptContainer = $("update-apt-container");
        if (store.pendingLauncherUpdate) {
            if (container) container.style.display = "block";
            if (checkBtn) checkBtn.style.display = "none";
            if (verBadge) verBadge.textContent = "v" + store.pendingLauncherUpdate.version;
            if (changelog) changelog.textContent = (store.pendingLauncherUpdate.releaseNotes || "").replace(/<\/?[^>]+(>|$)/g, "");
            if (tabBadge) tabBadge.style.display = "block";
            const isLinuxDeb =
                Boolean(store.pendingLauncherUpdate.isDeb) ||
                (getBootInfo().platform === "linux" && !store._isAppImage);
            if (isLinuxDeb) {
                if (startBtn) startBtn.style.display = "none";
                if (aptContainer) aptContainer.classList.remove("is-hidden");
                const copyBtn = $("btn-copy-apt-cmd");
                if (copyBtn && !copyBtn.dataset.bound) {
                    copyBtn.dataset.bound = "1";
                    copyBtn.addEventListener("click", () => {
                        clipboardUtils.writeText("sudo apt update && sudo apt upgrade");
                        showToast(translate("msg_apt_cmd_copied", "Commande APT copiée !"), "success");
                    });
                }
            } else {
                if (startBtn) startBtn.style.display = "";
                if (aptContainer) aptContainer.classList.add("is-hidden");
            }
        } else {
            if (container) container.style.display = "none";
            if (tabBadge) tabBadge.style.display = "none";
            if (startBtn) startBtn.style.display = "";
            if (aptContainer) aptContainer.classList.add("is-hidden");
        }
    };

    _startLauncherUpdate = async () => {
        const btn = $("btn-start-update");
        const statusDiv = $("update-status");
        if (btn) btn.disabled = true;
        if (getBootInfo().platform === "darwin") {
            shellUtils.openExternal("https://github.com/WilliamBossard/Gens-Launcher/releases/latest");
            return;
        }

        const isLinuxDeb =
            Boolean(store.pendingLauncherUpdate?.isDeb) ||
            (getBootInfo().platform === "linux" && !store._isAppImage);
        if (isLinuxDeb) {
            if (statusDiv) {
                statusDiv.textContent = `${translate("msg_update_apt_instructions", "Cette installation utilise le dépôt APT (.deb). Pour mettre à jour, exécutez dans votre terminal :")} sudo apt update && sudo apt upgrade`;
            }
            if (btn) btn.disabled = false;
            return;
        }

        updaterApi.downloadUpdate();
    };
}

export function setupHorizonSettings(): void {
    const sanitizeHtmlForCsp = (html: any): string => {
        if (typeof html !== "string") return html;
        try {
            const doc = new DOMParser().parseFromString(html, "text/html");
            doc.querySelectorAll("script, iframe, object, embed, link[rel='import'], base, form, style, meta, math, svg").forEach((el) => el.remove());
            doc.querySelectorAll("*").forEach((el) => {
                for (const attr of Array.from(el.attributes)) {
                    const name = attr.name.toLowerCase();
                    // biome-ignore lint/suspicious/noControlCharactersInRegex: intentional XSS control/whitespace sanitizer
                    const val = attr.value.replace(/[\x00-\x20]/g, "").toLowerCase();
                    if (name.startsWith("on") || name === "srcdoc" || name === "xlink:href" || name === "style" || name === "poster" || name === "srcset" || name === "ping") {
                        el.removeAttribute(attr.name);
                    } else if (name === "href" || name === "src" || name === "action" || name === "formaction") {
                        const isAllowedScheme =
                            val.startsWith("https://") ||
                            val.startsWith("asset://") ||
                            val.startsWith("http://asset.localhost/") ||
                            val.startsWith("https://asset.localhost/") ||
                            val.startsWith("data:image/png;") ||
                            val.startsWith("data:image/jpeg;") ||
                            val.startsWith("data:image/jpg;") ||
                            val.startsWith("data:image/webp;") ||
                            val.startsWith("data:image/gif;") ||
                            val.startsWith("data:image/bmp;") ||
                            val.startsWith("./") ||
                            val.startsWith("assets/") ||
                            val.startsWith("#");
                        if (!isAllowedScheme) {
                            el.removeAttribute(attr.name);
                        }
                    }
                }
            });
            return doc.body.innerHTML;
        } catch (_) {
            return typeof window !== "undefined" && typeof escapeHTML === "function"
                ? escapeHTML(html)
                : String(html).replace(/[&<>"']/g, (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[ch] || ch));
        }
    };

    const bindSafeCloudIconFallbacks = (root: HTMLElement | null): void => {
        if (!root) return;
        root.querySelectorAll(".instance-card .instance-icon").forEach((el) => {
            const img = el as HTMLImageElement;
            img.addEventListener("error", () => {
                if (img.dataset.fallbackApplied === "1") return;
                img.dataset.fallbackApplied = "1";
                img.src = img.dataset.fallbackIcon || store.defaultIcons.vanilla;
            });
        });
    };

    let _horizonUiSeq = 0;

    _refreshHorizonUI = async () => {
        const container = $("horizon-container");
        if (!container) return;
        const seq = ++_horizonUiSeq;
        const status = await horizonApi.checkStatus() as any;
        if (seq !== _horizonUiSeq) return;
        if (!status.installed) {
            container.innerHTML = `
                <div class="u-s300">
                    <h2 class="u-s301">${translate("horizon_not_installed", "Module Cloud non détecté")}</h2>
                    <p class="u-s302">${translate("horizon_install_desc", "Installez Gens Horizon pour sauvegarder automatiquement vos mondes.")}</p>
                    <button id="btn-horizon-install-cta" class="btn-primary u-s303">${translate("btn_install_horizon", "Installer Horizon")}</button>
                </div>`;
            container.querySelector("#btn-horizon-install-cta")?.addEventListener("click", () => handleHorizonInstall());
            return;
        }
        const hSettings = await horizonApi.getSettings() as any;
        if (seq !== _horizonUiSeq) return;

        _saveHorizonConfig = async (key: string, value: any) => {
            let val = value;
            if (value === "true") val = true;
            if (value === "false") val = false;
            hSettings[key] = val;
            const res = await horizonApi.saveSettings(hSettings) as any;
            if (res.success) {
                invalidateCloudCache();
                if (key === "systemEnabled") {
                    store.horizonActive = val === true;
                    refreshHorizonUI();
                } else if (key === "provider") {
                    refreshHorizonUI();
                } else {
                    showToast(translate("horizon_setting_saved", "Paramètre enregistré"), "success");
                }
            }
        };

        _toggleDeltaThresholdRow = () => {
            const modeSelect = $("select-horizon-sync-mode");
            const row = $("delta-threshold-row");
            if (modeSelect && row) {
                row.style.display = modeSelect.value === "FULL" ? "none" : "block";
            }
        };

        const isEnabled = hSettings.systemEnabled === true || hSettings.systemEnabled === "true";
        const isOffline = store.globalSettings.offlineMode || !store.isTrulyOnline;
        const statusText = isOffline
            ? translate("horizon_offline", "Désactivé (Hors-Ligne)")
            : isEnabled
              ? translate("horizon_active", "Service Horizon Actif")
              : translate("horizon_inactive", "Service Horizon Inactif");
        const safeStatusText = escapeHTML(statusText);
        const safeLocalVer = escapeHTML(status.localVersion || "?");
        const safeLatestVer = escapeHTML(status.latestVersion || "");
        const currentProvider = status.provider || "google";
        let linkBtnHTML = "";
        if (status.linked) {
            linkBtnHTML = `
                <div class="u-s304">
                    <button id="btn-horizon-disconnect" class="btn-secondary u-s305">
                        ${translate("btn_horizon_disconnect", "Déconnecter")}
                    </button>
                </div>
            `;
        } else {
            linkBtnHTML = `
                <button id="btn-horizon-link" class="btn-primary u-s306">
                    ${translate("btn_horizon_link", "Associer un compte")}
                </button>
            `;
        }

        _disconnectHorizon = async () => {
            const confirmMsg = translate(
                "msg_disconnect_horizon",
                "Voulez-vous vraiment déconnecter votre compte Cloud ?\n\n(Le jeton d'accès sera supprimé de votre PC).",
            );
            if (await showCustomConfirm(confirmMsg, true)) {
                try {
                    const provider = currentProvider || "google";
                    const res = await horizonApi.disconnect(provider) as any;
                    if (!res?.success) {
                        throw new Error(res?.error || "Échec de la déconnexion Horizon.");
                    }
                    store._lastQuotaHtml = "";
                    store._lastCloudGridHtml = "";
                    store._cloudRichData = [];
                    showToast(translate("horizon_disconnected_success", "Compte Cloud déconnecté avec succès."), "success");
                    await refreshHorizonUI();
                } catch (e: any) {
                    showToast(t("msg_err_disconnect", "Erreur lors de la déconnexion : ") + e.message, "error");
                }
            }
        };

        const updateBtnHTML =
            status.needsUpdate && !status.offline
                ? `<button id="btn-horizon-update" class="btn-primary ${isOffline ? "offline-disabled" : ""} u-s307">${translate("btn_horizon_update", "Mettre à jour")} (${safeLatestVer})</button>`
                : `<button id="btn-horizon-update" class="btn-secondary ${isOffline ? "offline-disabled" : ""} u-s308">${translate("btn_horizon_reinstall", "Réinstaller")}</button>`;
        const isHorizonAtLeast143 = (() => {
            const v = String(status.localVersion || "").replace(/^v/i, "").split(/[-+]/)[0].trim();
            if (!v) return false;
            const [maj = 0, min = 0, pat = 0] = v.split(".").map((n: string) => parseInt(n, 10) || 0);
            if (maj !== 1) return maj > 1;
            if (min !== 4) return min > 4;
            return pat >= 3;
        })();
        const req143Badge = !isHorizonAtLeast143
            ? ` <span class="u-s314">(${escapeHTML(translate("horizon_requires_143", "Requiert Horizon v1.4.3+"))})</span>`
            : "";

        let html = `
            <div class="u-s309">
                <div class="u-s310">
                    <div class="horizon-status-row">
                        <span class="horizon-status-dot ${isEnabled && !status.offline ? "is-online" : "is-offline"}"></span>
                        <strong class="horizon-status-label">${safeStatusText}</strong>
                    </div>
                    <select id="select-horizon-system-enabled" class="u-s311">
                        <option value="true" ${isEnabled ? "selected" : ""}>${translate("opt_enabled", "Activé")}</option>
                        <option value="false" ${!isEnabled ? "selected" : ""}>${translate("opt_disabled", "Désactivé")}</option>
                    </select>
                </div>
                <div class="u-s312">
                    <div class="u-s313">
                        ${translate("horizon_version", "Version :")} ${safeLocalVer}
                        ${status.needsUpdate && !status.offline ? `<span class="u-s314">${translate("horizon_update_available", "Mise à jour disponible")} : ${safeLatestVer}</span>` : ""}
                    </div>
                    <div class="u-s315">
                        ${updateBtnHTML}
                    </div>
                </div>
                ${
                    isEnabled
                        ? `
                <div class="u-s316">
                    <div class="u-s317">
                        <span class="u-s318">${translate("lbl_active_cloud", "Cloud Actif :")}</span>
                        <select id="horizon-provider-select" class="u-s319">
                            <option value="google" ${currentProvider === "google" ? "selected" : ""}>Google Drive</option>
                            <option value="dropbox" ${currentProvider === "dropbox" ? "selected" : ""}>Dropbox</option>
                            <option value="onedrive" ${currentProvider === "onedrive" ? "selected" : ""}>OneDrive</option>
                        </select>
                    </div>
                    ${linkBtnHTML}
                </div>`
                        : ""
                }
            </div>`;
        if (isEnabled) {
            html += `
            <div class="u-s320">
                <div class="u-s321">${translate("horizon_settings_title", "Paramètres du Cloud")}</div>
                <label class="u-s322">${translate("horizon_sync_mode", "Mode de sauvegarde")}</label>
                <select id="select-horizon-sync-mode" class="u-s323">
                    <option value="SMART" ${hSettings.syncMode === "SMART" ? "selected" : ""}>${translate("horizon_mode_smart", "Smart (Incrémentiel - Recommandé)")}</option>
                    <option value="FULL" ${hSettings.syncMode === "FULL" ? "selected" : ""}>${translate("horizon_mode_full", "Classique (Archive complète)")}</option>
                </select>
                <div id="delta-threshold-row" class="horizon-delta-threshold-row${hSettings.syncMode === "FULL" ? " is-hidden" : ""}">
                    <div class="u-s324">
                        <label class="u-s325">${translate("horizon_delta_threshold", "Auto-repack after N deltas")}</label>
                        <div class="ram-help-icon custom-tooltip-trigger u-s326"
                            data-i18n-tooltip="horizon_delta_threshold_help"
                            data-tooltip="${escapeHTML(translate("horizon_delta_threshold_help", "In incremental mode, each change creates a delta file. When the delta count reaches this threshold, Horizon automatically creates a new full backup and removes old deltas. This prevents unlimited accumulation and keeps restores fast. Recommended value: 10."))}"
                        >?</div>
                    </div>
                    <div class="u-s016">
                        <input
                            type="number"
                            id="horizon-delta-threshold"
                            min="3" max="50"
                            value="${hSettings.deltaCleanupThreshold || 10}"
                         class="u-s327">
                        <span class="u-s328">${translate("horizon_delta_threshold_unit", "deltas → full repack")}</span>
                    </div>
                    <div class="u-s329">${translate("horizon_delta_threshold_hint", "Min: 3 · Max: 50 · Recommended: 10")}</div>
                </div>
                <label class="u-s322">${translate("horizon_auto_sync", "Téléchargement auto. (Sync)")}</label>
                <select id="select-horizon-auto-sync" class="u-s323">
                    <option value="true" ${hSettings.autoSync === true || hSettings.autoSync === "true" ? "selected" : ""}>${translate("opt_enabled", "Activé")}</option>
                    <option value="false" ${hSettings.autoSync === false || hSettings.autoSync === "false" ? "selected" : ""}>${translate("opt_disabled", "Désactivé")}</option>
                </select>
                <label class="u-s322">${translate("horizon_auto_upload", "Envoi auto. (Upload)")}</label>
                <select id="select-horizon-auto-upload" class="u-s323">
                    <option value="true" ${hSettings.autoUpload === true || hSettings.autoUpload === "true" ? "selected" : ""}>${translate("opt_enabled", "Activé")}</option>
                    <option value="false" ${hSettings.autoUpload === false || hSettings.autoUpload === "false" ? "selected" : ""}>${translate("opt_disabled", "Désactivé")}</option>
                </select>
                <label class="u-s322">${translate("horizon_retry_attempts", "Tentatives en cas d'erreur réseau")}</label>
                <div class="u-s330">
                    <input type="number" id="horizon-max-retries"
                        min="0" max="10" step="1"
                        value="${hSettings.maxRetries ?? 3}" class="u-s331">
                    <span class="u-s328">${translate("horizon_retry_unit", "retry(s) max")}</span>
                </div>
                <div class="u-s332">${translate("horizon_retry_hint", "0 = pas de retry · Recommandé : 3")}</div>
            </div>
            <div class="u-s320">
                <div class="u-s321">${translate("horizon_advanced_options", "Options avancées (désactivées par défaut)")}</div>

                <div class="u-s324">
                    <label class="u-s325">${translate("horizon_opt_verify_integrity", "Vérifier l'intégrité SHA-1 avant lancement")}</label>
                    <div class="ram-help-icon custom-tooltip-trigger u-s326"
                        data-i18n-tooltip="horizon_opt_verify_integrity_help"
                        data-tooltip="${escapeHTML(translate("horizon_opt_verify_integrity_help", "Contrôle l'empreinte SHA-1 de tous les fichiers du jeu avant le lancement et répare automatiquement tout fichier corrompu (même à taille identique)."))}"
                    >?</div>
                </div>
                <select id="select-horizon-verify-integrity" class="u-s323">
                    <option value="false" ${hSettings.verifyIntegrityOnLaunch !== true ? "selected" : ""}>${translate("opt_disabled", "Désactivé")}</option>
                    <option value="true" ${hSettings.verifyIntegrityOnLaunch === true ? "selected" : ""}>${translate("opt_enabled", "Activé")}</option>
                </select>
                <div class="u-s332">${translate("horizon_opt_verify_integrity_desc", "Contrôle l'empreinte SHA-1 de tous les fichiers au lancement et répare automatiquement les fichiers corrompus.")}</div>

                <div class="u-s324">
                    <label class="u-s325">${translate("horizon_opt_dry_run", "Prévisualiser avant Sync / Clean (Dry-Run)")}${req143Badge}</label>
                    <div class="ram-help-icon custom-tooltip-trigger u-s326"
                        data-i18n-tooltip="horizon_opt_dry_run_help"
                        data-tooltip="${escapeHTML(translate("horizon_opt_dry_run_help", "Simule la synchronisation avant de toucher au disque et affiche le nombre de deltas/archives à télécharger pour confirmation. Requiert Horizon v1.4.3+."))}"
                    >?</div>
                </div>
                <select id="select-horizon-dry-run" class="u-s323" ${!isHorizonAtLeast143 ? "disabled" : ""}>
                    <option value="false" ${!isHorizonAtLeast143 || hSettings.dryRunPreview !== true ? "selected" : ""}>${translate("opt_disabled", "Désactivé")}</option>
                    <option value="true" ${isHorizonAtLeast143 && hSettings.dryRunPreview === true ? "selected" : ""}>${translate("opt_enabled", "Activé")}</option>
                </select>
                <div class="u-s332">${translate("horizon_opt_dry_run_desc", "Affiche un récapitulatif des fichiers à télécharger ou nettoyer avant toute modification.")}</div>

                <div class="u-s324">
                    <label class="u-s325">${translate("horizon_opt_e2e", "Chiffrement de bout en bout (E2E)")}${req143Badge}</label>
                    <div class="ram-help-icon custom-tooltip-trigger u-s326"
                        data-i18n-tooltip="horizon_opt_e2e_help"
                        data-tooltip="${escapeHTML(translate("horizon_opt_e2e_help", "Chiffre vos sauvegardes sur votre PC en AES-256-GCM avant l'envoi. Votre passphrase reste uniquement sur vos appareils ; conservez-la pour déchiffrer vos mondes sur un nouveau PC. Requiert Horizon v1.4.3+."))}"
                    >?</div>
                </div>
                <select id="select-horizon-e2e" class="u-s323" ${!isHorizonAtLeast143 ? "disabled" : ""}>
                    <option value="false" ${!isHorizonAtLeast143 || hSettings.e2eEncryption !== true ? "selected" : ""}>${translate("opt_disabled", "Désactivé")}</option>
                    <option value="true" ${isHorizonAtLeast143 && hSettings.e2eEncryption === true ? "selected" : ""}>${translate("opt_enabled", "Activé")}</option>
                </select>
                <div class="u-s332">${translate("horizon_opt_e2e_desc", "Chiffre vos sauvegardes localement en AES-256-GCM avant l'envoi sur le Cloud.")}</div>
                <div id="horizon-e2e-actions" class="${isHorizonAtLeast143 && hSettings.e2eEncryption === true ? "u-s016" : "is-hidden"}">
                    <input type="password" id="horizon-e2e-passphrase-input" class="u-s327" placeholder="${escapeHTML(translate("horizon_e2e_placeholder", "Passphrase E2E (min. 12 car. ou vide = auto)"))}" >
                    <button id="btn-horizon-set-e2e" class="btn-secondary">${translate("horizon_btn_set_e2e", "Définir / Changer la clé E2E")}</button>
                    <button id="btn-horizon-show-e2e" class="btn-secondary">${translate("horizon_btn_show_e2e", "Afficher / Copier ma clé de récupération")}</button>
                </div>

                <div class="u-s324">
                    <label class="u-s325">${translate("horizon_opt_selective", "Sauvegarde sélective par instance")}${req143Badge}</label>
                    <div class="ram-help-icon custom-tooltip-trigger u-s326"
                        data-i18n-tooltip="horizon_opt_selective_help"
                        data-tooltip="${escapeHTML(translate("horizon_opt_selective_help", "Débloque un sélecteur de profil simplifié dans les paramètres de chaque instance (Complet, Essentiel, Mondes uniquement, ou Mondes, Mods & Packs) pour économiser de l'espace Cloud. Requiert Horizon v1.4.3+."))}"
                    >?</div>
                </div>
                <select id="select-horizon-selective" class="u-s323" ${!isHorizonAtLeast143 ? "disabled" : ""}>
                    <option value="false" ${!isHorizonAtLeast143 || hSettings.selectiveSync !== true ? "selected" : ""}>${translate("opt_disabled", "Désactivé")}</option>
                    <option value="true" ${isHorizonAtLeast143 && hSettings.selectiveSync === true ? "selected" : ""}>${translate("opt_enabled", "Activé")}</option>
                </select>
                <div class="u-s332">${translate("horizon_opt_selective_desc", "Permet de choisir dans chaque instance un profil simplifié (Essentiel, Mondes uniquement, etc.).")}</div>
            </div>
            <div class="u-s333">
                <div id="horizon-quota-zone" class="u-s334">
                    ${store._lastQuotaHtml || `<div class="u-s335">${translate("msg_loading", "Chargement...")}</div>`}
                </div>
                <div class="u-s336">
                    <button id="btn-horizon-clean-cloud" class="btn-secondary u-s337">
                        <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="u-s338">
                            <path d="m14 11 4.5-4.5a2.121 2.121 0 0 0-3-3L11 8"></path>
                            <path d="m11 8-6.5 6.5A3 3 0 0 0 3.5 17L2 22l5-1.5a3 3 0 0 0 2.5-1L16 13"></path>
                        </svg>
                        <span>${translate("btn_horizon_clean_cloud", "Nettoyer le stockage Cloud")}</span>
                    </button>
                </div>
            </div>
            <div class="u-s333">
                <div class="u-s339">${translate("horizon_cloud_instances", "Vos Instances Cloud")}</div>
                <div id="horizon-cloud-grid" class="instances-grid">
                    ${store._lastCloudGridHtml ? store._lastCloudGridHtml : `<div class="u-s040">${translate("msg_loading", "Chargement...")}</div>`}
                </div>
            </div>
            <div class="u-s333">
                <div class="u-s339">${translate("horizon_rollbacks_title", "Snapshots Rollback locaux")}</div>
                <div class="u-s336">
                    <button id="btn-horizon-list-rollbacks" class="btn-secondary u-s337">${translate("horizon_btn_list_rollbacks", "Lister les rollbacks disponibles")}</button>
                </div>
                <div id="horizon-rollback-list" class="u-s334"></div>
            </div>`;
        }
        container.innerHTML = sanitizeHtmlForCsp(html);
        container.querySelectorAll("[data-pct]").forEach((bar: Element) => {
            const htmlBar = bar as HTMLElement;
            htmlBar.style.width = `${htmlBar.dataset.pct || 0}%`;
        });
        bindSafeCloudIconFallbacks(container);

        container.querySelector("#btn-horizon-disconnect")?.addEventListener("click", () => disconnectHorizon());
        container.querySelector("#btn-horizon-link")?.addEventListener("click", () => runHorizonLogin($("horizon-provider-select")?.value));
        container.querySelector("#btn-horizon-list-rollbacks")?.addEventListener("click", () => {
            horizonApi.call(["--rollback"]).catch(() => {});
        });
        container.querySelector("#btn-horizon-update")?.addEventListener("click", (e: Event) => {
            if (checkOffline(e)) return;
            handleHorizonInstall();
        });
        container
            .querySelector("#select-horizon-system-enabled")
            ?.addEventListener("change", (e: any) => saveHorizonConfig("systemEnabled", e.target.value));
        container
            .querySelector("#horizon-provider-select")
            ?.addEventListener("change", (e: any) => changeHorizonProvider(e.target.value));
        container.querySelector("#select-horizon-sync-mode")?.addEventListener("change", (e: any) => {
            saveHorizonConfig("syncMode", e.target.value);
            toggleDeltaThresholdRow();
        });
        container
            .querySelector("#horizon-delta-threshold")
            ?.addEventListener("change", (e: any) => saveHorizonConfig("deltaCleanupThreshold", parseInt(e.target.value, 10) || 10));
        container
            .querySelector("#select-horizon-auto-sync")
            ?.addEventListener("change", (e: any) => saveHorizonConfig("autoSync", e.target.value));
        container
            .querySelector("#select-horizon-auto-upload")
            ?.addEventListener("change", (e: any) => saveHorizonConfig("autoUpload", e.target.value));
        container
            .querySelector("#horizon-max-retries")
            ?.addEventListener("change", (e: any) =>
                saveHorizonConfig("maxRetries", Math.max(0, Math.min(10, parseInt(e.target.value, 10) || 0))),
            );
        container
            .querySelector("#select-horizon-verify-integrity")
            ?.addEventListener("change", (e: any) => saveHorizonConfig("verifyIntegrityOnLaunch", e.target.value));
        container
            .querySelector("#select-horizon-dry-run")
            ?.addEventListener("change", (e: any) => saveHorizonConfig("dryRunPreview", e.target.value));
        container.querySelector("#select-horizon-e2e")?.addEventListener("change", async (e: any) => {
            await saveHorizonConfig("e2eEncryption", e.target.value);
            const actBox = $("horizon-e2e-actions");
            if (actBox) {
                actBox.className = e.target.value === "true" ? "u-s016" : "is-hidden";
            }
        });
        container
            .querySelector("#select-horizon-selective")
            ?.addEventListener("change", (e: any) => saveHorizonConfig("selectiveSync", e.target.value));
        container.querySelector("#btn-horizon-set-e2e")?.addEventListener("click", async () => {
            const inp = $("horizon-e2e-passphrase-input") as HTMLInputElement | null;
            const pass = inp ? inp.value.trim() : "";
            const res = await horizonApi.setE2eKey(pass) as any;
            if (res?.success) {
                if (inp) inp.value = "";
                showToast(`${translate("horizon_e2e_saved", "Clé E2E enregistrée et protégée localement.")}`, "success");
            } else {
                showToast(res?.error || "Erreur E2E", "error");
            }
        });
        container.querySelector("#btn-horizon-show-e2e")?.addEventListener("click", async () => {
            const res = await horizonApi.getE2eKey() as any;
            const pass = res?.passphrase;
            if (!res?.success) {
                if (res?.error) showToast(res.error, "error");
                return;
            }
            if (!pass) {
                showToast(translate("horizon_e2e_none", "Aucune clé E2E configurée pour le moment."), "info");
                return;
            }
            if (clipboardUtils.writeText) {
                await clipboardUtils.writeText(pass);
            }
            showToast(translate("horizon_e2e_copied", "Clé de récupération copiée dans le presse-papier."), "success");
        });
        container.querySelector("#btn-horizon-clean-cloud")?.addEventListener("click", () => cleanHorizonCloud());
        if (isEnabled && status.linked) {
            if (horizonScheduleCloudRefresh) {
                horizonScheduleCloudRefresh({ refreshQuota: true });
            } else {
                horizonApi.call(["--sync", "--list"]).catch((e: any) => {
                    if (typeof sysLog !== "undefined") sysLog("Erreur Horizon sync list: " + e.message, true);
                });
            }
        } else if (isEnabled && !status.linked) {
            const grid = $("horizon-cloud-grid");
            const prettyProvider = currentProvider.charAt(0).toUpperCase() + currentProvider.slice(1);
            if (grid) {
                const msg = translate("msg_cloud_link_req", "Veuillez associer un compte {provider} pour voir vos instances.").replace(
                    "{provider}",
                    prettyProvider,
                );
                grid.innerHTML = `<div class="u-s340">${escapeHTML(msg)}</div>`;
            }
        }
    };

    _changeHorizonProvider = async (newProvider: string) => {
        await saveHorizonConfig("provider", newProvider);

        const cacheFiles = [
            "horizon_cloud_cache.json",
            "horizon_cloud_html_cache.txt",
            "horizon_quota_cache.json",
            "horizon_quota_html_cache.txt",
        ];
        for (const f of cacheFiles) {
            const candidates = [
                getHorizonWritePath("cache", f),
                pathUtils.join(store.dataDir, "Horizon", f),
                pathUtils.join(store.dataDir, "bin", f),
            ];
            for (const cp of candidates) {
                if (await existsSafe(cp)) {
                    try {
                        await fsUtils.unlink(cp);
                    } catch (_: any) {
                        if (_ && _.code !== "ENOENT") console.warn("Ignored error in SettingsUI.ts:", _);
                    }
                }
            }
        }

        await refreshHorizonUI();
    };

    _runHorizonLogin = async (provider: string) => {
        const ALLOWED_PROVIDERS = ["google", "dropbox", "onedrive"];
        if (!ALLOWED_PROVIDERS.includes(provider)) {
            showToast(translate("msg_err_provider", "Fournisseur Cloud invalide."), "error");
            return;
        }
        showToast(translate("msg_opening_browser_login", "Ouverture du navigateur pour connexion..."), "info");
        await horizonApi.call(["--login", `--provider=${provider}`]);
        await refreshHorizonUI();
    };

    _runHorizon = async (action: string) => {
        const ALLOWED_HORIZON_ACTIONS = ["sync", "upload", "quota", "rollback"];
        if (!ALLOWED_HORIZON_ACTIONS.includes(action)) {
            console.error(`[Horizon] Action non autorisee : ${action}`);
            return;
        }
        const zone = $("horizon-progress-zone");
        if (zone && (action === "sync" || action === "upload")) zone.style.display = "block";

        if (action === "sync") {
            try {
                const [hSettings, hStatus] = await Promise.all([
                    horizonApi.getSettings(),
                    horizonApi.checkStatus(),
                ]);
                const hv = String(hStatus?.localVersion || "").replace(/^v/i, "").split(/[-+]/)[0].trim();
                const [maj = 0, min = 0, pat = 0] = hv ? hv.split(".").map((n: string) => parseInt(n, 10) || 0) : [0, 0, 0];
                const is143 = maj > 1 || (maj === 1 && (min > 4 || (min === 4 && pat >= 3)));
                if (is143 && hSettings && hSettings.dryRunPreview === true) {
                    const prevRes = await horizonApi.call(["--sync", "--dry-run"]) as any;
                    const prevJson = prevRes?.lastJson as any;
                    const items = prevJson?.items;
                    if (Array.isArray(items) && items.length === 0) {
                        showToast(translate("horizon_dry_run_empty", "Toutes vos instances Cloud sont déjà à jour."), "info");
                        if (zone) zone.style.display = "none";
                        return;
                    }
                    if (Array.isArray(items) && items.length > 0) {
                        const summary = items
                            .map((it: any) => `• ${it.instance} (${it.needsBase ? "Base" : `${it.deltaCount} delta(s)`})`)
                            .join("\n");
                        const msg = translate(
                            "horizon_dry_run_confirm",
                            "Prévisualisation de la synchronisation Cloud :\n\n{summary}\n\nLancer la synchronisation ?",
                        ).replace("{summary}", summary);
                        if (!(await showCustomConfirm(msg, false))) {
                            if (zone) zone.style.display = "none";
                            return;
                        }
                    }
                }
            } catch (_) {}
        }

        if (action === "upload") {
            for (const inst of store.allInstances) {
                await writeInstanceMetaForCloud(inst);
            }
        }

        await horizonApi.call(`--${action}`);
        if (action === "sync" || action === "upload") {
            if (action === "sync") {
                await mergeInstanceConfigFromDisk(null);
            }
            if (horizonScheduleCloudRefresh) {
                await horizonScheduleCloudRefresh({ refreshQuota: true });
            }
        } else {
            await refreshHorizonUI();
        }
        if (zone) {
            setTimeout(() => {
                zone.style.display = "none";
                const bar = $("horizon-bar");
                if (bar) bar.style.width = "0%";
            }, 2000);
        }
    };

    let _isHorizonCleaning = false;
    _cleanHorizonCloud = async () => {
        if (_isHorizonCleaning) return;
        _isHorizonCleaning = true;
        try {
            const status = await horizonApi.checkStatus() as any;
            if (!status?.installed) {
                showToast(translate("horizon_not_installed", "Module Cloud non détecté"), "error");
                return;
            }
            if (!status.linked) {
                showToast(translate("msg_err_provider", "Veuillez associer un compte Cloud d'abord."), "error");
                return;
            }

            showLoading(translate("horizon_cleaning_preview", "Analyse du stockage Cloud en cours..."));
            const previewRes = await horizonApi.call(["--clean"]) as any;
            hideLoading();

            const previewLast = previewRes?.lastJson as any;
            if (previewRes?.exitCode !== 0 || !previewLast || previewLast.type === "ERROR") {
                const errMsg = previewLast?.message || translate("horizon_cleaning_error", "Erreur lors du nettoyage du Cloud.");
                showToast(errMsg, "error");
                return;
            }

            const report = previewLast;
            const count = typeof report.count === "number" ? report.count : Array.isArray(report.items) ? report.items.length : 0;
            if (count === 0) {
                if (showToast) {
                    showToast(
                        translate("horizon_cleaning_none", "Votre stockage Cloud est parfaitement propre ! Aucun fichier obsolète détecté."),
                        "info",
                    );
                }
                return;
            }

            const freedText = report.freedFormatted || "0 o";
            const confirmMsg = translate(
                "horizon_clean_confirm",
                "L'analyse a détecté {count} fichier(s) orphelin(s) ou consolidé(s) ({freed}).\n\nVoulez-vous les supprimer définitivement du Cloud pour libérer cet espace ?",
            )
                .replace("{count}", String(count))
                .replace("{freed}", freedText);

            if (await showCustomConfirm(confirmMsg, true)) {
                showLoading(translate("horizon_cleaning_exec", "Nettoyage du Cloud en cours..."));
                const applyRes = await horizonApi.call(["--clean", "--apply"]) as any;
                hideLoading();

                const applyLast = applyRes?.lastJson as any;
                if (applyRes?.exitCode !== 0 || !applyLast || applyLast.type === "ERROR") {
                    const errMsg = applyLast?.message || translate("horizon_cleaning_error", "Erreur lors du nettoyage du Cloud.");
                    showToast(errMsg, "error");
                    return;
                }

                const freedDone = applyLast.freedFormatted || freedText;
                const successMsg = `${translate("horizon_clean_done", "Stockage Cloud nettoyé avec succès !")} (${freedDone})`;
                showToast(successMsg, "success");

                if (horizonScheduleCloudRefresh) {
                    horizonScheduleCloudRefresh({ refreshQuota: true });
                } else if (refreshHorizonUI) {
                    refreshHorizonUI();
                }
            }
        } catch (err) {
            hideLoading();
            console.error("[Horizon Clean] Erreur:", err);
            showToast(translate("horizon_cleaning_error", "Erreur lors du nettoyage du Cloud."), "error");
        } finally {
            _isHorizonCleaning = false;
        }
    };

    _handleHorizonInstall = async () => {
        showLoading(translate("btn_install_horizon", "Installation de Horizon..."));

        const horizonProgressHandler = (pct: number) => {
            updateLoadingPercent(pct, translate("btn_install_horizon", "Installation de Horizon...") + ` (${pct}%)`);
        };
        const unsubscribeProgress = ipcOn("horizon-install-progress", horizonProgressHandler);

        try {
            const res = await horizonApi.install() as any;
            if (unsubscribeProgress) unsubscribeProgress();
            hideLoading();
            if (res.success) {
                showToast(translate("horizon_install_success", "Horizon installé avec succès !") + ` (${res.version})`, "success");
                refreshHorizonUI();
            } else {
                showToast(translate("horizon_install_error", "Erreur d'installation : ") + (res.error || "inconnue"), "error");
            }
        } catch (e: any) {
            if (unsubscribeProgress) unsubscribeProgress();
            hideLoading();
            showToast(translate("horizon_install_error", "Erreur d'installation : ") + e.message, "error");
        }
    };

    _switchTabGlob = (tabId: string) => {
        const modal = $("modal-settings");
        const tabs = modal ? modal.querySelectorAll(".settings-tab") : [];
        const contents = modal ? modal.querySelectorAll(".settings-content") : [];
        const currentActive = modal ? modal.querySelector(".settings-content.active") : null;
        if (currentActive && currentActive.id === tabId) return;
        tabs.forEach((tab: Element) => tab.classList.remove("active"));
        contents.forEach((c: Element) => c.classList.remove("active"));
        const content = $(tabId);
        if (content) content.classList.add("active");
        const btnId = "tab-btn-glob-" + tabId.split("-").pop();
        const btn = $(btnId);
        if (btn) btn.classList.add("active");

        if (tabId === "tab-glob-horizon") {
            refreshHorizonUI();
            clearHorizonUpdateBadges();
        }
    };
}
