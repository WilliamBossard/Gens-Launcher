import { appEvents } from "../events";
import { closeMicrosoftDeviceModal } from "../auth";
import { updateRPC } from "../discord";
import { store } from "../store";
import type { MinecraftInstance } from "../types/models";
import { appendLog, appendLogLine, appendSystemLogLine, copyToClipboard, escapeHTML, et, existsSafe, hideLoading, redactSensitiveString, safeDir, safeWriteJSONAsync, showCustomConfirm, showLoading, showToast, sysLog, t } from "../utils";
import {
    analyzeCrash,
    getCloudSettings,
    getRequiredJavaVersion,
    mergeInstanceConfigFromDisk,
    performAutoBackup,
    writeInstanceMetaForCloud,
} from "./launchCore";
import { launchInstance } from "./LaunchManager";
import { appApi, fsUtils, gameApi, horizonApi, ipcOn, nbtUtils, pathUtils } from "../tauri/client";
import { checkAchievement } from "../achievements";
import { applyConsoleFilters, hasActiveConsoleFilter, isConsoleAutoScrollPaused } from "../ui/console";
import { abortAutoLaunch, openEditModal, renderUI, selectInstance } from "../ui/InstancesUI";
import { downloadJavaAuto, scanJavaVersions } from "../ui/SettingsUI";

let _cancelAutoLaunch: (...args: any[]) => any = () => {};
export function cancelAutoLaunch(...args: any[]): any {
    return _cancelAutoLaunch(...args);
}
export { analyzeCrash, getRequiredJavaVersion, mergeInstanceConfigFromDisk, writeInstanceMetaForCloud };
let _openLastCrashReport: (...args: any[]) => any = () => {};
export function openLastCrashReport(...args: any[]): any {
    return _openLastCrashReport(...args);
}
let _setUIState: (...args: any[]) => any = () => {};
export function setUIState(...args: any[]): any {
    return _setUIState(...args);
}
let _updateLaunchButton: (...args: any[]) => any = () => {};
export function updateLaunchButton(...args: any[]): any {
    return _updateLaunchButton(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

export let _logLineCount = 0;
export function resetLogLineCount(): void {
    _logLineCount = 0;
}

let logBuffer: string[] = [];
let logTimer: ReturnType<typeof setTimeout> | null = null;

export function clearConsoleLogBuffer(): void {
    logBuffer = [];
    if (logTimer) {
        clearTimeout(logTimer);
        logTimer = null;
    }
}

export function setupLauncher(): void {
    appEvents.on("ui:set-state", () => _setUIState());
    _updateLaunchButton = () => {
        const btn = document.getElementById("launch-btn") as HTMLButtonElement | null;
        if (!btn) return;
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const isThisRunning = store.activeInstances.has(inst.name);
        const isThisBusy = store.busyInstances ? store.busyInstances.has(inst.name) : false;
        const isAnyRunning = store.activeInstances.size > 0;
        const isAnyBusy = store.busyInstances ? store.busyInstances.size > 0 : false;
        const lockUI = isThisRunning || isThisBusy || (!store.globalSettings.multiInstance && (isAnyRunning || isAnyBusy));
        ["btn-edit", "btn-mods", "btn-delete", "btn-copy", "btn-export", "btn-repair"].forEach((id) => {
            const el = document.getElementById(id) as HTMLButtonElement | null;
            if (el) el.disabled = lockUI;
        });
        if (isThisRunning || (!store.globalSettings.multiInstance && isAnyRunning)) {
            btn.textContent = t("btn_stop", "Forcer l'arrêt");
            btn.style.background = "#f87171";
            btn.disabled = false;
            btn.style.opacity = "1";
            btn.style.cursor = "pointer";
        } else if (isThisBusy || (!store.globalSettings.multiInstance && isAnyBusy)) {
            btn.textContent = t("msg_cloud_up", "Sauvegarde en cours...");
            btn.style.background = "var(--accent)";
            btn.disabled = true;
            btn.style.opacity = "0.5";
            btn.style.cursor = "not-allowed";
        } else {
            btn.textContent = t("btn_launch", "Lancer");
            btn.style.background = "var(--accent)";
            btn.disabled = false;
            if (store.selectedAccountIdx === null) {
                btn.style.opacity = "0.5";
                btn.style.cursor = "not-allowed";
            } else {
                btn.style.opacity = "1";
                btn.style.cursor = "pointer";
            }
        }
    };

    _setUIState = () => {
        const isAnyRunning = store.activeInstances.size > 0;
        store.isGameRunning = isAnyRunning;
        updateLaunchButton();
    };

    let lastLogPerc = -1;
    let lastProgressPerc = -1;
    const menuTimers: Record<string, ReturnType<typeof setTimeout> | null> = {};
    const currentServerIPs: Record<string, string> = {};

    ipcOn("launch-game-rejected", async (payload: any) => {
        const { instanceId } = payload;
        try {
            const running = await gameApi.getStillRunning();
            if (Array.isArray(running) && running.includes(instanceId)) {
                store.activeInstances.add(instanceId);
            } else {
                store.activeInstances.delete(instanceId);
            }
        } catch (_) {
            if (payload?.reason !== "ALREADY_RUNNING") {
                store.activeInstances.delete(instanceId);
            }
        }
        setUIState();
        renderUI();
        const statusText = document.getElementById("status-text");
        if (statusText) {
            statusText.textContent = store.activeInstances.has(instanceId)
                ? t("msg_game_running", "Jeu en cours d'exécution...")
                : t("status_ready", "Prêt");
        }
        sysLog(`Lancement rejeté pour [${instanceId}] : instance déjà en cours.`, true);
        showToast(t("msg_already_running", "Cette instance est déjà en cours d'exécution."), "info");
    });

    ipcOn("mc-progress", (payload: any) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (inst && payload.instanceId === inst.name) {
            let perc = 0;
            if (payload.total > 0) perc = Math.min(100, Math.max(0, Math.round((payload.task / payload.total) * 100)));
            if (perc === lastProgressPerc && payload.task < payload.total) return;
            lastProgressPerc = perc;
            const displayTxt = perc === 100 ? t("msg_verifying", "Vérification...") : `${t("msg_dl", "Téléchargement :")} ${perc}%`;
            const pBar = document.getElementById("progress-bar") as HTMLProgressElement | null;
            if (pBar) pBar.value = perc;
            const sText = document.getElementById("status-text");
            if (sText) sText.textContent = displayTxt;
            const autoStatus = document.getElementById("auto-status-text");
            if (autoStatus) autoStatus.textContent = displayTxt;
            const autoBar = document.getElementById("auto-progress-bar") as HTMLProgressElement | null;
            if (autoBar) autoBar.value = perc;
            appApi.setTaskbarProgress(perc);
            if (perc % 10 === 0 && perc !== lastLogPerc) {
                lastLogPerc = perc;
                if (document.getElementById("log-output")) {
                    appendLogLine(`[SYSTEM] ${t("msg_dl", "Téléchargement :")} ${perc}%`, "u-s215");
                }
            }
        }
    });

    ipcOn("mc-started", (payload: any) => {
        lastProgressPerc = -1;
        const instanceId = payload.instanceId;
        const startedInst = store.allInstances.find((i: any) => i.name === instanceId);
        if (startedInst) {
            startedInst._tempSessionStart = Date.now();
            startedInst.launchCount = (startedInst.launchCount || 0) + 1;
            store.sessionStartTime = Date.now();
            safeWriteJSONAsync(store.instanceFile, store.allInstances).catch((writeErr: any) => {
                sysLog("Erreur sauvegarde stats lancement instance: " + (writeErr?.message || writeErr), true);
            });
            if (checkAchievement) {
                checkAchievement("first_launch");
                const ramToVerify = parseInt(String(startedInst.ram || store.globalSettings.defaultRam || 0), 10);
                if (ramToVerify > 8192) checkAchievement("war_machine");
                const hour = new Date().getHours();
                if (hour >= 0 && hour < 5) checkAchievement("night_owl");
            }
        }
        if (store._isAutoLaunch) {
            appApi.hideWindow();
        } else if (store.globalSettings.launcherVisibility === "hide") {
            appApi.hideWindow();
        } else if (store.globalSettings.launcherVisibility === "minimize") {
            appApi.minimizeWindow();
        }
        if (store.selectedInstanceIdx === null) return;
        const selectedInst = store.allInstances[store.selectedInstanceIdx];
        if (selectedInst && selectedInst.name === instanceId) {
            const pBar = document.getElementById("progress-bar") as HTMLProgressElement | null;
            if (pBar) pBar.value = 0;
            const autoBar = document.getElementById("auto-progress-bar") as HTMLProgressElement | null;
            if (autoBar) autoBar.value = 0;
            appApi.setTaskbarProgress(-1);
            const statusText = document.getElementById("status-text");
            if (statusText) statusText.textContent = t("msg_game_running", "Jeu en cours d'exécution...");
            const autoStatus = document.getElementById("auto-status-text");
            if (autoStatus) autoStatus.textContent = t("msg_game_running", "Jeu en cours d'exécution...");
        }
    });

    ipcOn("mc-data", (payload: any) => {
        const instanceId = payload.instanceId;
        const dStr = payload.data.toString().trim();
        if (!dStr) return;
        if (!(store._gameLogFiles?.[instanceId])) {
            sysLog(`GAME [${instanceId}]: ` + dStr);
        }

        if (store.selectedInstanceIdx !== null) {
            const selectedInst = store.allInstances[store.selectedInstanceIdx];
            if (selectedInst && selectedInst.name === instanceId) {
                const filterInput = document.getElementById("console-filter") as HTMLInputElement | null;
                const filter = filterInput?.value.toLowerCase() ?? "";
                const lines = dStr.split(/\r?\n/);
                for (const rawLine of lines) {
                    const line = rawLine.trim();
                    if (!line) continue;
                    let colorClass = "";
                    if (line.includes("ERROR") || line.includes("FATAL") || line.includes("Exception")) colorClass = " log-error";
                    else if (line.includes("WARN")) colorClass = " log-warn";
                    const hiddenClass = filter && !line.toLowerCase().includes(filter) ? " log-hidden" : "";
                    if (logBuffer.length >= 500) {
                        logBuffer.splice(0, logBuffer.length - 499);
                    }
                    logBuffer.push(`<div class="log-line${colorClass}${hiddenClass}">[GAME] ${escapeHTML(line)}</div>`);
                }
                if (!logTimer) {
                    logTimer = setTimeout(() => {
                        if (logBuffer.length > 0) {
                            appendLog(logBuffer.join(""));
                            logBuffer = [];
                            if (hasActiveConsoleFilter()) {
                                applyConsoleFilters();
                            }
                            if (!isConsoleAutoScrollPaused()) {
                                const out = document.getElementById("log-output");
                                if (out) out.scrollTop = out.scrollHeight;
                            }
                        }
                        logTimer = null;
                    }, 150);
                }
                if (dStr.includes("Launching with arguments")) {
                    const statusText = document.getElementById("status-text");
                    if (statusText) statusText.textContent = t("msg_launching_java", "Lancement de Java...");
                    const autoStatus = document.getElementById("auto-status-text");
                    if (autoStatus) autoStatus.textContent = t("msg_launching_java", "Lancement de Java...");
                }
            }
        }
        try {
            if (instanceId !== store.primaryRpcInstance) return;
            const targetInstData = store.allInstances.find((i: any) => i.name === instanceId);
            if (!targetInstData) return;
            for (const rpcLine of dStr.split(/\r?\n/)) {
                if (rpcLine.includes("Started") && rpcLine.includes("worker threads")) {
                    const timer = menuTimers[instanceId];
                    if (timer) {
                        clearTimeout(timer);
                        menuTimers[instanceId] = null;
                    }
                }
                if (rpcLine.includes("Connecting to")) {
                    const parts = rpcLine.split("Connecting to ");
                    if (parts[1]) {
                        const ip = parts[1].split(",")[0].trim();
                        if (ip && !ip.includes("127.0.0.1") && !ip.includes("localhost") && !ip.includes("0.0.0.0")) {
                            currentServerIPs[instanceId] = ip;
                            updateRPC(targetInstData, `${t("discord_playing_on", "Sur un serveur")} (${currentServerIPs[instanceId]})`);
                        }
                    }
                } else if (
                    rpcLine.includes("Saving and pausing game...") ||
                    rpcLine.includes("lost connection") ||
                    rpcLine.includes("Stopping singleplayer server") ||
                    rpcLine.includes("Stopping server") ||
                    rpcLine.includes("Disconnecting from server") ||
                    rpcLine.includes("Clearing local world") ||
                    rpcLine.includes("Quitting")
                ) {
                    currentServerIPs[instanceId] = "";
                    updateRPC(targetInstData, t("discord_in_menu", "Dans les menus"));
                } else if (rpcLine.includes("Stopping worker threads")) {
                    const timer = menuTimers[instanceId];
                    if (timer) clearTimeout(timer);
                    menuTimers[instanceId] = setTimeout(() => {
                        currentServerIPs[instanceId] = "";
                        updateRPC(targetInstData, t("discord_in_menu", "Dans les menus"));
                    }, 1500);
                } else if (rpcLine.includes("logged in with entity id") || rpcLine.includes("Starting integrated minecraft server")) {
                    if (currentServerIPs[instanceId]) {
                        updateRPC(targetInstData, `${t("discord_playing_on", "Sur un serveur")} (${currentServerIPs[instanceId]})`);
                    } else {
                        updateRPC(targetInstData, t("discord_playing_solo", "En survie Solo"));
                    }
                }
            }
        } catch (e) {
            console.error("Erreur détection RPC:", e);
        }
    });

    ipcOn("mc-close", async (payload: any) => {
        const instanceId = payload.instanceId;
        const code = payload.code;
        store.activeInstances.delete(instanceId);
        if (store.busyInstances) store.busyInstances.add(instanceId);
        const closeTimer = menuTimers[instanceId];
        if (closeTimer) {
            clearTimeout(closeTimer);
            delete menuTimers[instanceId];
        }
        delete currentServerIPs[instanceId];
        setUIState();
        renderUI();
        sysLog(`Le jeu [${instanceId}] s'est arrêté avec le code ${code}`, code !== 0);
        const isLastInstance = store.activeInstances.size === 0;
        let isAutoClose = store._isAutoLaunch && isLastInstance;
        let shouldAutoClose = isAutoClose;

        function setAutoStatus(text: string): void {
            const el = document.getElementById("auto-status-text");
            if (el) el.textContent = text;
        }

        const closedInstIndex = store.allInstances.findIndex((i: any) => i.name === instanceId);
        let closedInst: MinecraftInstance | null = null;
        let hadStartedSession = false;
        if (instanceId === store.primaryRpcInstance) {
            store.primaryRpcInstance = null;
            if (store.activeInstances.size > 0) {
                store.primaryRpcInstance = Array.from(store.activeInstances)[0];
                const nextInst = store.allInstances.find((i: any) => i.name === store.primaryRpcInstance);
                if (nextInst) updateRPC(nextInst, t("discord_in_menu", "Dans les menus"));
            } else {
                store.sessionStartTime = 0;
                updateRPC();
            }
        }
        if (closedInstIndex !== -1) {
            closedInst = store.allInstances[closedInstIndex];
            const tempSessionStart = closedInst._tempSessionStart;
            hadStartedSession = typeof tempSessionStart === "number" && tempSessionStart > 0;
            const sessionDuration =
                typeof tempSessionStart === "number" && tempSessionStart > 0 ? Math.max(0, Date.now() - tempSessionStart) : 0;
            closedInst._tempSessionStart = null;
            if (hadStartedSession) {
                closedInst.playTime = (closedInst.playTime || 0) + sessionDuration;
                closedInst.lastPlayed = Date.now();
                if (!closedInst.sessionHistory) closedInst.sessionHistory = [];
                const d = new Date();
                const today =
                    d.getFullYear() +
                    "-" +
                    String(d.getMonth() + 1).padStart(2, "0") +
                    "-" +
                    String(d.getDate()).padStart(2, "0");
                const existing = closedInst.sessionHistory.find((s: any) => s.date === today);
                if (existing) existing.ms += sessionDuration;
                else closedInst.sessionHistory.push({ date: today, ms: sessionDuration });
                closedInst.sessionHistory = closedInst.sessionHistory.slice(-30);
                try {
                    const instDir = path.join(store.instancesRoot, safeDir(closedInst.name));
                    const datPath = path.join(instDir, "servers.dat");
                    if (await fs.promises.access(datPath).then(() => true).catch(() => false)) {
                        const { parsed } = await nbtUtils.parse(await fs.promises.readFile(datPath));
                        const serverList = parsed?.value?.servers?.value?.value || [];
                        const ips = serverList
                            .map((s: any) => s?.ip?.value)
                            .filter((ip: any): ip is string => typeof ip === "string" && ip.trim() !== "");
                        closedInst.servers = [...new Set<string>(ips)];
                    }
                } catch (e: any) {
                    sysLog("Erreur relecture servers.dat après fermeture : " + e.message, true);
                }
                await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            }
            const currentClosedIdx = store.allInstances.findIndex((i: any) => i.name === instanceId);
            if (!isAutoClose && currentClosedIdx !== -1 && store.selectedInstanceIdx === currentClosedIdx) {
                if (document.getElementById("log-output")) {
                    const exitClass = code === 0 ? "log-success" : "log-error";
                    appendLog(`<br><div class="log-line ${exitClass}">[SYSTEM] ${et("msg_game_stop", "Le jeu s'est arrêté")} (Code: ${code})</div><br>`);
                }
                const statusEl = document.getElementById("status-text");
                if (statusEl) statusEl.textContent = t("status_ready", "Prêt");
                const pBar = document.getElementById("progress-bar") as HTMLProgressElement | null;
                if (pBar) pBar.value = 0;
                selectInstance(store.selectedInstanceIdx);
            }
        }
        if (
            !isAutoClose &&
            isLastInstance &&
            (store.globalSettings.launcherVisibility === "hide" || store.globalSettings.launcherVisibility === "minimize")
        ) {
            appApi.restoreMainWindow();
        }
        if (isAutoClose && (code === 0 || code === -1)) {
            if (!shouldAutoClose) {
                isAutoClose = false;
                store._isAutoLaunch = false;
                document.body.classList.remove("is-auto-launch");
                const overlay = document.getElementById("auto-launch-overlay");
                if (overlay) overlay.style.display = "none";
                appApi.restoreMainWindow();
            } else {
                appApi.showWindow();
            }
        }
        if (code !== 0 && code !== -1 && closedInstIndex !== -1) {
            if (isAutoClose) {
                shouldAutoClose = false;
                isAutoClose = false;
                store._isAutoLaunch = false;
                document.body.classList.remove("is-auto-launch");
                const overlay = document.getElementById("auto-launch-overlay");
                if (overlay) overlay.style.display = "none";
                appApi.restoreMainWindow();
                selectInstance(closedInstIndex);
            }
            if (store.selectedInstanceIdx === closedInstIndex) {
                const logOutputText = document.getElementById("log-output")?.textContent || "";
                if (logOutputText.match(/spawn java\w* ENOENT/i) || logOutputText.match(/Couldn't start Minecraft due to.*ENOENT.*java/i)) {
                    showCustomConfirm(
                        t(
                            "msg_java_missing_prompt",
                            "Java est introuvable sur votre système (ou le chemin est incorrect).\nCeci est indispensable pour lancer le jeu.\nVoulez-vous le télécharger et l'installer automatiquement ?",
                        ),
                    )
                        .then(async (res: boolean) => {
                            if (res) {
                                const newJava = await downloadJavaAuto(closedInst?.javaVersion || 17);
                                if (newJava && closedInst) {
                                    closedInst.javaPath = newJava;
                                    closedInst._localConfigUpdatedAt = Date.now();
                                    await safeWriteJSONAsync(store.instanceFile, store.allInstances);
                                    await writeInstanceMetaForCloud(closedInst, { preserveTimestamp: true });
                                    showToast(
                                        t("msg_java_updated", "L'instance utilise maintenant Java {0}").replace("{0}", String(closedInst.javaVersion || 17)),
                                        "success",
                                    );
                                }
                            }
                        });
                } else {
                    const consoleContainer = document.getElementById("console-container");
                    if (consoleContainer) consoleContainer.style.display = "block";
                    const analysis = await analyzeCrash(instanceId, code);
                    const crashSummary = document.getElementById("crash-summary");
                    if (crashSummary) {
                        crashSummary.textContent = t("msg_game_closed_error", "Le jeu s'est arrêté avec une erreur (code {code}).").replace(
                            "{code}",
                            String(code),
                        );
                    }
                    const crashCause = document.getElementById("crash-cause");
                    if (crashCause) crashCause.textContent = analysis.cause || t("cause_unknown", "Raison inconnue");
                    let actionHtml = escapeHTML(analysis.action || "Aucune action spécifique recommandée.");
                    if (analysis.mod) {
                        const safeModLabel = escapeHTML(analysis.mod);
                        const safeDisableLabel = escapeHTML(t("btn_crash_disable_mod", "Désactiver le mod {mod}")).replace("{mod}", safeModLabel);
                        const safeOpenModsLabel = escapeHTML(t("btn_open_mods", "Ouvrir le gestionnaire de mods"));
                        actionHtml += `<br><button id="btn-crash-disable-mod" class="btn-primary u-s216">${safeDisableLabel}</button>`;
                        actionHtml += `<button id="btn-crash-open-mods" class="btn-primary u-s217">${safeOpenModsLabel}</button>`;
                    }
                    let existingJavaPath: string | null = null;
                    let targetVerStr: string | null = null;
                    if (analysis.javaNeeded) {
                        targetVerStr = analysis.javaNeeded === "auto" ? (closedInst?.javaVersion || 25).toString() : analysis.javaNeeded;

                        if (scanJavaVersions) {
                            await scanJavaVersions("global-java", true, true);
                        }

                        const javaSelect = document.getElementById("global-java") as HTMLSelectElement | null;
                        if (javaSelect) {
                            for (const opt of Array.from(javaSelect.options)) {
                                if (opt.textContent.includes("Java " + targetVerStr)) {
                                    existingJavaPath = opt.value;
                                    break;
                                }
                            }
                        }

                        if (existingJavaPath) {
                            const btnText = escapeHTML(t("btn_auto_use_java", "Utiliser automatiquement Java {0}").replace("{0}", targetVerStr || ""));
                            actionHtml += `<br><button id="btn-crash-use-java" class="btn-primary u-s217">${btnText}</button>`;
                        } else {
                            const btnText = escapeHTML(
                                analysis.javaNeeded === "auto"
                                    ? t("btn_auto_install_java_generic", "Installer la bonne version de Java automatiquement")
                                    : t("btn_auto_install_java", "Installer automatiquement Java {0}").replace("{0}", analysis.javaNeeded || ""),
                            );
                            actionHtml += `<br><button id="btn-crash-download-java" class="btn-primary u-s217">${btnText}</button>`;
                        }
                    }
                    const safeCopyReportLabel = escapeHTML(t("btn_copy_anon_report", "Copier rapport anonymisé (Discord/GitHub)"));
                    actionHtml += `<br><button id="btn-crash-copy-report" class="btn-secondary u-s217">${safeCopyReportLabel}</button>`;
                    const crashAction = document.getElementById("crash-action");
                    if (crashAction) {
                        crashAction.innerHTML = actionHtml;
                        crashAction.querySelector("#btn-crash-copy-report")?.addEventListener("click", async () => {
                            const tail = redactSensitiveString(String(store._currentCrashLog || ""))
                                .split(/\r?\n/)
                                .slice(-60)
                                .join("\n");
                            const report = [
                                `**Gens Launcher Crash Report**`,
                                `- **Instance**: ${closedInst?.name || instanceId} (${closedInst?.version || "?"} / ${closedInst?.loader || "vanilla"})`,
                                `- **Exit Code**: ${code}`,
                                `- **Cause**: ${analysis.cause || "Unknown"}`,
                                `- **Action**: ${analysis.action || "None"}`,
                                "",
                                "```log",
                                tail || "(no log)",
                                "```",
                            ].join("\n");
                            const copied = await copyToClipboard(report);
                            showToast(
                                copied
                                    ? t("msg_report_copied", "Rapport anonymisé prêt à coller sur Discord/GitHub !")
                                    : t("msg_err_copy", "Erreur lors de la copie."),
                                copied ? "success" : "error",
                            );
                        });
                        crashAction.querySelector("#btn-crash-disable-mod")?.addEventListener("click", async () => {
                            try {
                                const instDir = path.join(store.instancesRoot, safeDir(instanceId));
                                const modsDir = path.join(instDir, "mods");
                                if ((await existsSafe(modsDir)) && analysis.mod) {
                                    const files = await fs.promises.readdir(modsDir);
                                    const targetMod = analysis.mod.toLowerCase().replace(/[^a-z0-9]/g, "");
                                    let disabledCount = 0;
                                    if (targetMod.length >= 3) {
                                        const rawModNorm = analysis.mod.toLowerCase().trim();
                                        const escMod = rawModNorm.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
                                        const strictModRe = new RegExp(`^${escMod}(?:[-_.](?:v?\\d|mc|fabric|forge|neoforge|quilt)|$)`, "i");
                                        for (const f of files) {
                                            if (!f.endsWith(".jar")) continue;
                                            const rawBase = f.slice(0, -4);
                                            const baseNoJar = rawBase.toLowerCase().replace(/[^a-z0-9]/g, "");
                                            if (!baseNoJar || baseNoJar.length < 3) continue;
                                            if (baseNoJar === targetMod || strictModRe.test(rawBase)) {
                                                await fs.promises.rename(path.join(modsDir, f), path.join(modsDir, `${f}.disabled`));
                                                disabledCount++;
                                            }
                                        }
                                    }
                                    const crashModal = document.getElementById("modal-crash");
                                    if (crashModal) crashModal.style.display = "none";
                                    if (disabledCount > 0) {
                                        showToast(
                                            t("msg_mod_disabled_success", "Le mod {mod} a été désactivé avec succès !").replace("{mod}", analysis.mod || ""),
                                            "success",
                                        );
                                    } else {
                                        openEditModal("tab-mods");
                                    }
                                }
                            } catch (e: any) {
                                showToast(t("msg_err_disable_mod", "Erreur lors de la désactivation du mod : ") + e.message, "error");
                            }
                        });

                        crashAction.querySelector("#btn-crash-open-mods")?.addEventListener("click", () => {
                            const crashModal = document.getElementById("modal-crash");
                            if (crashModal) crashModal.style.display = "none";
                            openEditModal("tab-mods");
                        });

                        crashAction.querySelector("#btn-crash-use-java")?.addEventListener("click", async () => {
                            const crashModal = document.getElementById("modal-crash");
                            if (crashModal) crashModal.style.display = "none";
                            if (closedInst && existingJavaPath && targetVerStr) {
                                closedInst.javaPath = existingJavaPath;
                                closedInst._localConfigUpdatedAt = Date.now();
                                await safeWriteJSONAsync(store.instanceFile, store.allInstances);
                                await writeInstanceMetaForCloud(closedInst, { preserveTimestamp: true });
                                showToast(t("msg_java_updated", "L'instance utilise maintenant Java {0}").replace("{0}", targetVerStr), "success");
                            }
                        });

                        crashAction.querySelector("#btn-crash-download-java")?.addEventListener("click", async () => {
                            const crashModal = document.getElementById("modal-crash");
                            if (crashModal) crashModal.style.display = "none";
                            let targetVer = parseInt(String(analysis.javaNeeded), 10);
                            if (Number.isNaN(targetVer)) targetVer = Number(closedInst?.javaVersion) || 17;
                            const newJava = await downloadJavaAuto(targetVer);
                            if (newJava && closedInst) {
                                closedInst.javaPath = newJava;
                                closedInst._localConfigUpdatedAt = Date.now();
                                await safeWriteJSONAsync(store.instanceFile, store.allInstances);
                                await writeInstanceMetaForCloud(closedInst, { preserveTimestamp: true });
                                showToast(t("msg_java_updated", "L'instance utilise maintenant Java {0}").replace("{0}", String(targetVer)), "success");
                            }
                        });
                    }
                    const excerptEl = document.getElementById("crash-log-excerpt");
                    if (excerptEl) excerptEl.textContent = analysis.logExcerpt || "Aucun log disponible.";
                    store._currentCrashLog = analysis.logExcerpt;
                    const crashModal = document.getElementById("modal-crash");
                    if (crashModal) crashModal.style.display = "flex";
                }
            } else {
                showToast(
                    t("msg_crash_bg", `L'instance "${instanceId}" a planté (code ${code}).`)
                        .replace("{name}", instanceId)
                        .replace("{code}", String(code)),
                    "error",
                );
            }
        }
        try {
            if (closedInst && hadStartedSession) {
                await performAutoBackup(closedInst, "on_close", { showLoading: showLoading, hideLoading: hideLoading });
                const horizonStatus = await horizonApi.checkStatus();
                const cloudPrefs = await getCloudSettings();
                if (horizonStatus.installed && horizonStatus.linked && cloudPrefs.systemEnabled) {
                    if (closedInst.disableHorizon) {
                        sysLog(`[HORIZON] Upload ignoré pour "${instanceId}" (désactivé dans les paramètres de l'instance).`);
                    } else if (cloudPrefs.autoUpload) {
                        sysLog(`[HORIZON] Upload Cloud après fermeture de "${instanceId}"...`);
                        if (isAutoClose) {
                            const overlay = document.getElementById("auto-launch-overlay");
                            if (overlay) overlay.style.display = "flex";
                            appApi.showWindow();
                            setAutoStatus(t("msg_cloud_up", "Sauvegarde sur le Cloud..."));
                            const autoBar = document.getElementById("auto-progress-bar") as HTMLProgressElement | null;
                            if (autoBar) autoBar.value = 0;
                        } else {
                            const statusEl = document.getElementById("status-text");
                            if (statusEl) statusEl.textContent = t("msg_cloud_up", "Sauvegarde sur le Cloud en cours...");
                        }
                        const isOffline = store.globalSettings.offlineMode || !store.isTrulyOnline;
                        if (!isOffline) {
                            store._isManualHorizon = false;
                            await writeInstanceMetaForCloud(closedInst);
                            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
                            const hRes = await horizonApi.call(["--upload", safeDir(instanceId)]);
                            if (hRes?.lastJson && hRes.lastJson.type === "ERROR") {
                                let msg = hRes.lastJson.message;
                                if (msg === "fetch failed") msg = t("err_fetch_failed", "Impossible de se connecter au serveur Horizon.");
                                sysLog(`[HORIZON] Erreur d'upload pour "${instanceId}" : ${msg}`, true);
                            } else {
                                sysLog(`[HORIZON] Upload terminé pour "${instanceId}".`);
                            }
                        } else {
                            sysLog(`[HORIZON] Upload ignoré pour "${instanceId}" (Mode hors ligne).`);
                        }
                        if (!isAutoClose) {
                            const statusEl = document.getElementById("status-text");
                            if (statusEl) statusEl.textContent = t("status_ready", "Prêt");
                            const pBar = document.getElementById("progress-bar") as HTMLProgressElement | null;
                            if (pBar) pBar.value = 0;
                        }
                    }
                }
            }
        } finally {
            if (store.busyInstances) store.busyInstances.delete(instanceId);
            setUIState();
        }
        if (shouldAutoClose) {
            setAutoStatus(t("msg_auto_closing", "Fermeture..."));
            appApi.showWindow();
            setTimeout(() => {
                appApi.quitApp();
            }, 800);
        }
    });

    document.getElementById("launch-btn")?.addEventListener("click", async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (store.selectedAccountIdx === null) return;
        const acc = store.allAccounts[store.selectedAccountIdx];
        if (!acc) {
            showToast(t("msg_err_no_account", "Veuillez ajouter un compte dans l'onglet Compte pour pouvoir jouer."), "error");
            return;
        }
        if (!inst) return;
        if (store.busyInstances?.has(inst.name)) {
            showToast(t("msg_cloud_up", "Sauvegarde en cours pour cette instance, patientez..."), "info");
            return;
        }

        const logOutput = document.getElementById("log-output");

        const uiCallbacks = {
            setStatusText: (text: string) => {
                const el = document.getElementById("status-text");
                if (el) el.textContent = text;
            },
            setAutoStatusText: (text: string) => {
                const el = document.getElementById("auto-status-text");
                if (el) el.textContent = text;
            },
            setProgressBar: (perc: number) => {
                const clamped = perc < 0 ? 0 : Math.min(100, perc);
                const el = document.getElementById("progress-bar") as HTMLProgressElement | null;
                if (el) el.value = clamped;
                const autoBar = document.getElementById("auto-progress-bar") as HTMLProgressElement | null;
                if (autoBar) autoBar.value = clamped;
                appApi.setTaskbarProgress(perc);
            },
            showToast: (msg: string, type: any) => showToast(msg, type),
            showCustomConfirm: async (msg: string) => await showCustomConfirm(msg),
            downloadJavaAuto: async (version: number) => await downloadJavaAuto(version),
            showMsModal: () => {
                const msModal = document.getElementById("modal-ms-device");
                if (msModal) {
                    const disp = document.getElementById("ms-device-code-display");
                    if (disp) disp.innerHTML = `<span class="u-s214">${t("msg_ms_generating_code", "Génération du code...")}</span>`;
                    const stat = document.getElementById("ms-device-status");
                    if (stat) stat.textContent = t("msg_conn_ms", "Connexion...");
                    msModal.style.display = "flex";
                }
            },
            hideMsModal: () => {
                closeMicrosoftDeviceModal();
            },
            showLoading: (msg: string) => showLoading(msg),
            hideLoading: () => hideLoading(),
            abortAutoLaunch: () => {
                abortAutoLaunch();
            },
            prepareConsole: () => {
                clearConsoleLogBuffer();
                const cc = document.getElementById("console-container");
                if (cc) cc.style.display = "block";
                if (logOutput) logOutput.innerHTML = "";
                resetLogLineCount();
            },
            addSystemLog: (msg: string) => {
                appendSystemLogLine(msg);
            },
        };

        const pendingQuickPlay = store._pendingQuickPlay || null;
        store._pendingQuickPlay = null;
        await launchInstance(inst, acc, uiCallbacks, pendingQuickPlay ? { quickPlay: pendingQuickPlay } : {});
    });

    _cancelAutoLaunch = () => {
        abortAutoLaunch();
        store._isAutoLaunch = false;
        const overlay = document.getElementById("auto-launch-overlay");
        if (overlay) overlay.style.display = "none";
        appApi.restoreMainWindow();
    };

    _openLastCrashReport = () => {
        const crashModal = document.getElementById("modal-crash");
        if (crashModal) {
            crashModal.style.display = "flex";
        }
    };
}
