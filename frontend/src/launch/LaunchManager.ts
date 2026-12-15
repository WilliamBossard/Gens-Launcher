import { appEvents } from "../events";
import { updateRPC } from "../discord";
import { store } from "../store";
import { showE2EKeyPromptModal } from "../ui/ModalManager";
import { existsSafe, safeDir, safeWriteJSONAsync, sameFolderSlug, showToast, sysLog, t, yieldUI } from "../utils";
import { authApi, fsUtils, gameApi, getBootInfo, horizonApi, instanceApi, ipcOn, javaApi, modApi, osUtils, pathUtils, writeSecureJson } from "../tauri/client";
import { renderAccountManager, updateAccountDropdown } from "../ui/AccountUI";
import { horizonOpFailed } from "../ui/cloudActions";
import { fetchLoaderVersions, renderUI } from "../ui/InstancesUI";
import {
    detectRequiredJavaVersion,
    getCloudSettings,
    mergeInstanceConfigFromDisk,
    performAutoBackup,
} from "./launchCore";
import { setUIState } from "./launchUI";

const fs = ({ promises: fsUtils });
const path = pathUtils;

const _javaCheckCache = new Map<string, { res: any; ts: number }>();
const JAVA_CHECK_TTL_MS = 5 * 60 * 1000;

async function checkJavaCached(javaPath: string): Promise<any> {
    const now = Date.now();
    const cached = _javaCheckCache.get(javaPath);
    if (cached && now - cached.ts < JAVA_CHECK_TTL_MS && !cached.res?.err) {
        return cached.res;
    }
    const res = await javaApi.check(javaPath) as any;
    if (res && !res.err) {
        _javaCheckCache.set(javaPath, { res, ts: now });
    }
    return res;
}

const _launchingInstances = new Set<string>();

export interface LaunchExtraOpts {
    quickPlay?: {
        type: string;
        identifier: string;
        path?: string;
    };
}

export async function launchInstance(inst: any, acc: any, ui: any, extraOpts: LaunchExtraOpts = {}): Promise<void> {
    if (!inst || !acc) return;

    if (store.activeInstances.has(inst.name) || (store.activeInstances.size > 0 && !store.globalSettings.multiInstance)) {
        try {
            const targetToStop = store.activeInstances.has(inst.name) ? inst.name : Array.from(store.activeInstances)[0];
            await gameApi.forceStop(targetToStop);
            if (ui.showToast) ui.showToast(t("msg_force_stop_sent", "Tentative d'arrêt forcé envoyée."), "info");
        } catch (e) {
            console.error(e);
        }
        return;
    }

    if (_launchingInstances.has(inst.name) || (!store.globalSettings.multiInstance && _launchingInstances.size > 0)) {
        sysLog(`[LAUNCH] Préparation déjà en cours pour "${inst.name}", clic ignoré.`);
        return;
    }

    delete inst._backupRunning;
    _launchingInstances.add(inst.name);
    try {
        const instancePath = path.join(store.instancesRoot, safeDir(inst.name));
        const isOffline = store.globalSettings.offlineMode || !store.isTrulyOnline;

        await performAutoBackup(inst, "on_launch", { showLoading: ui.showLoading, hideLoading: ui.hideLoading });

        const cloudPrefs = await getCloudSettings();
        if (!isOffline && cloudPrefs.systemEnabled) {
            if (inst.disableHorizon) {
                sysLog(`[HORIZON] Sync ignorée pour "${inst.name}" (désactivée).`);
            } else if (cloudPrefs.autoSync) {
                const horizonStatus = await horizonApi.checkStatus() as any;
                const isOnCloud =
                    !Array.isArray(store._cloudInstances) ||
                    store._cloudInstances.some((c: any) =>
                        sameFolderSlug(safeDir(c.name || ""), safeDir(inst.name)),
                    );
                if (horizonStatus.installed && horizonStatus.linked && isOnCloud) {
                    const preSyncSnapshot = {
                        version: inst.version,
                        loader: inst.loader,
                        loaderVersion: inst.loaderVersion,
                        _localConfigUpdatedAt: inst._localConfigUpdatedAt || 0,
                    };
                    sysLog(`[HORIZON] Synchronisation Cloud avant lancement de "${inst.name}"...`);
                    if (store._isAutoLaunch && ui.setAutoStatusText) {
                        ui.setAutoStatusText(t("msg_cloud_sync", "Vérification du Cloud..."));
                    }
                    store._isManualHorizon = false;
                    let syncRes = await horizonApi.call(["--sync", safeDir(inst.name)]) as any;
                    const errCode = (syncRes?.lastJson as any)?.errorCode;
                    if (horizonOpFailed(syncRes) && (errCode === "E2E_KEY_REQUIRED" || errCode === "E2E_KEY_MISMATCH")) {
                        const enteredPass = await showE2EKeyPromptModal(errCode, t);
                        if (enteredPass) {
                            const setRes = await horizonApi.setE2eKey(enteredPass) as any;
                            if (setRes?.success) {
                                syncRes = await horizonApi.call(["--sync", safeDir(inst.name)]) as any;
                            } else if (ui.showToast) {
                                ui.showToast(setRes?.error || "Erreur E2E", "error");
                            }
                        }
                    }
                    if (horizonOpFailed(syncRes)) {
                        const lastJson = syncRes?.lastJson as any;
                        const errMsg = String(lastJson?.message || `Code ${syncRes?.exitCode ?? "?"}`);
                        const isNotOnCloudYet =
                            errCode === "NOT_FOUND" ||
                            /not found|introuvable|no such/i.test(errMsg);
                        if (!isNotOnCloudYet) {
                            sysLog(`[HORIZON] Avertissement sync avant lancement : ${errMsg}`, true);
                            if (ui.showToast) ui.showToast(t("msg_warn_cloud_sync", "Synchronisation Cloud incomplète : lancement avec les fichiers locaux."), "warn");
                        }
                    } else {
                        sysLog("[HORIZON] Synchronisation terminée.");
                    }
                    const configUpdated = await mergeInstanceConfigFromDisk(safeDir(inst.name));
                    if (configUpdated) {
                        const freshInst = store.allInstances.find((i: any) => i.name === inst.name);
                        if (freshInst) Object.assign(inst, freshInst);
                        renderUI();
                        sysLog(`[HORIZON] Config instance "${inst.name}" mise à jour depuis le cloud.`);
                    } else if (preSyncSnapshot._localConfigUpdatedAt > 0) {
                        inst.version = preSyncSnapshot.version;
                        inst.loader = preSyncSnapshot.loader;
                        inst.loaderVersion = preSyncSnapshot.loaderVersion;
                        inst._localConfigUpdatedAt = preSyncSnapshot._localConfigUpdatedAt;
                    }
                }
            }
        }

        if (ui.prepareConsole) ui.prepareConsole();

        sysLog(`=== LANCEMENT DE L'INSTANCE : ${inst.name} ===`);
        store._gameLogFiles = store._gameLogFiles || {};
        const dateStr = new Date().toISOString().replace(/[:.]/g, "-");
        store._gameLogFiles[inst.name] = pathUtils.join(store.logsDir, `game_${safeDir(inst.name)}_${dateStr}.log`);
        try {
            await fsUtils.writeFile(
                store._gameLogFiles[inst.name],
                `=== Gens Launcher Game Log - ${inst.name} - ${new Date().toLocaleString()} ===\n`,
            );
        } catch (e: any) {
            sysLog("Erreur création fichier log jeu: " + e.message, true);
        }

        if (ui.addSystemLog) ui.addSystemLog(`${t("msg_launching", "Lancement de ")}${inst.name}...`);

        try {
            const injected = await instanceApi.injectDefaultFiles(instancePath, false, false);
            if (injected) sysLog("Injection du profil options.txt par défaut.");
        } catch (_) {}

        let ramMB = inst.ram ? parseInt(String(inst.ram), 10) : Number(store.globalSettings.defaultRam);
        if (!Number.isFinite(ramMB) || ramMB <= 0) ramMB = Number(store.globalSettings.defaultRam) || 4096;
        if (ramMB > 0 && ramMB < 8) ramMB = ramMB * 1024;
        ramMB = Math.max(1024, ramMB);

        const totalMemBytes = osUtils.totalmem ? osUtils.totalmem() : 0;
        const totalMemMB = totalMemBytes > 0 ? Math.floor(totalMemBytes / (1024 * 1024)) : 0;
        if (totalMemMB > 0 && ramMB > totalMemMB - 512) {
            const safeMaxRam = Math.max(1024, totalMemMB - 1024);
            sysLog(`[Pre-flight] RAM demandée (${ramMB} Mo) excessive pour la machine (${totalMemMB} Mo). Plafonnement sécurisé à ${safeMaxRam} Mo.`);
            if (ui.showToast) {
                ui.showToast(
                    t("msg_ram_auto_adjusted", "RAM ajustée à {ram} Mo pour protéger la stabilité de votre système.").replace("{ram}", String(safeMaxRam)),
                    "info",
                );
            }
            ramMB = safeMaxRam;
        }
        const defaultJavaExe = getBootInfo().platform === "win32" ? "javaw" : "java";
        const instanceJavaPath = inst.javaPath?.trim() || "";
        let validInstanceJava = false;
        if (instanceJavaPath) {
            validInstanceJava = await existsSafe(instanceJavaPath);
            if (!validInstanceJava) {
                sysLog(`[LaunchManager] Chemin Java configuré introuvable ("${instanceJavaPath}"), bascule sur la détection automatique.`);
            }
        }
        let jPath = (validInstanceJava ? instanceJavaPath : "") || store.globalSettings.defaultJavaPath || defaultJavaExe;
        const parseJvmArgs = (raw: string): string[] => {
            const tokens: string[] = [];
            let cur = "";
            let quote: string | null = null;
            for (let i = 0; i < raw.length; i++) {
                const ch = raw[i];
                if (quote) {
                    if (ch === quote) quote = null;
                    else cur += ch;
                } else if (ch === '"' || ch === "'") {
                    quote = ch;
                } else if (/\s/.test(ch)) {
                    if (cur) {
                        tokens.push(cur);
                        cur = "";
                    }
                } else {
                    cur += ch;
                }
            }
            if (cur) tokens.push(cur);
            return tokens;
        };
        const customArgs = inst.jvmArgs?.trim() ? parseJvmArgs(inst.jvmArgs.trim()) : [];
        const customLaunchArgs = inst.launchArgs?.trim() ? parseJvmArgs(inst.launchArgs.trim()) : [];

        const requiredJava = await detectRequiredJavaVersion(inst, instancePath);
        inst.javaVersion = requiredJava;

        if (isOffline || acc.type === "offline") {
            customArgs.push(
                "-Dminecraft.api.auth.host=https://nope.invalid",
                "-Dminecraft.api.account.host=https://nope.invalid",
                "-Dminecraft.api.session.host=https://nope.invalid",
                "-Dminecraft.api.services.host=https://nope.invalid",
            );
        }

        if (inst.jvmProfile === "aikar") {
            customArgs.push(
                "-XX:+UseG1GC",
                "-XX:+ParallelRefProcEnabled",
                "-XX:MaxGCPauseMillis=200",
                "-XX:+UnlockExperimentalVMOptions",
                "-XX:+DisableExplicitGC",
                "-XX:+AlwaysPreTouch",
                "-XX:G1NewSizePercent=30",
                "-XX:G1MaxNewSizePercent=40",
                "-XX:G1HeapRegionSize=8M",
                "-XX:G1ReservePercent=20",
                "-XX:G1HeapWastePercent=5",
                "-XX:G1MixedGCCountTarget=4",
                "-XX:InitiatingHeapOccupancyPercent=15",
                "-XX:G1MixedGCLiveThresholdPercent=90",
                "-XX:G1RSetUpdatingPauseTimePercent=5",
                "-Dsun.rmi.dgc.server.gcInterval=2592000000",
                "-Dsun.rmi.dgc.client.gcInterval=2592000000",
            );
        } else if (inst.jvmProfile === "zgc") {
            if (requiredJava < 15) {
                customArgs.push("-XX:+UseG1GC");
            } else {
                customArgs.push("-XX:+UseZGC");
                // ZGenerational est introduit en Java 21 et déprécié/supprimé à partir de Java 24+ (JEP 490)
                if (requiredJava >= 21 && requiredJava < 24) {
                    customArgs.push("-XX:+ZGenerational");
                }
            }
        }

        if (getBootInfo().platform === "darwin" && !customArgs.includes("-XstartOnFirstThread")) {
            customArgs.push("-XstartOnFirstThread");
        }

        const resW = inst.resW ? Math.max(320, Math.min(7680, parseInt(inst.resW, 10) || 854)) : 854;
        const resH = inst.resH ? Math.max(240, Math.min(4320, parseInt(inst.resH, 10) || 480)) : 480;

        sysLog(`Version MC: ${inst.version} → Java requis: ${requiredJava}`);

        if (!validInstanceJava) {
            jPath = getBootInfo().platform === "win32" ? "javaw" : "java";
            const localJava = await javaApi.findManaged(requiredJava).catch(() => null);

            if (localJava) {
                jPath = localJava;
                sysLog(`Auto-sélection de Java ${requiredJava} : ${localJava}`);
            } else {
                const globalJava = store.globalSettings.defaultJavaPath?.trim() || "";
                let globalJavaMatched = false;
                if (globalJava && (await existsSafe(globalJava))) {
                    const testGlobalJava = globalJava.toLowerCase().endsWith("javaw.exe")
                        ? globalJava.slice(0, -9) + "java.exe"
                        : globalJava.toLowerCase().endsWith("javaw")
                          ? globalJava.slice(0, -5) + "java"
                          : globalJava;
                    const gRes = await checkJavaCached(testGlobalJava);
                    const gVerText = `${gRes?.stderr || ""} ${gRes?.stdout || ""}`;
                    const gVerMatch = gVerText.match(/version\s+"(\d+)(?:\.(\d+))?/i);
                    const gMajor = gVerMatch
                        ? gVerMatch[1] === "1"
                            ? parseInt(gVerMatch[2] || "0", 10)
                            : parseInt(gVerMatch[1], 10)
                        : null;
                    const gIncompatible =
                        gMajor === null ||
                        (requiredJava >= 17 && gMajor < requiredJava) ||
                        (requiredJava === 8 && gMajor > 8) ||
                        (requiredJava === 17 && (inst.loader === "forge" || inst.loader === "neoforge") && gMajor >= 24);
                    if (!gIncompatible) {
                        jPath = globalJava;
                        globalJavaMatched = true;
                        sysLog(`Utilisation du Java global configuré (Java ${gMajor}) : ${globalJava}`);
                    }
                }
                if (!globalJavaMatched) {
                    try {
                        const scan = await javaApi.scan() as any;
                        const candidates = scan?.success && Array.isArray(scan.paths) ? scan.paths : [];
                        const BATCH_SIZE = 4;
                        for (let b = 0; b < candidates.length; b += BATCH_SIZE) {
                            const batch = candidates.slice(b, b + BATCH_SIZE);
                            const batchResults = await Promise.all(
                                batch.map(async (candidate: string) => {
                                    const lowerCand = candidate.toLowerCase();
                                    const candidateJava = lowerCand.endsWith("javaw.exe")
                                        ? candidate.slice(0, -9) + "java.exe"
                                        : lowerCand.endsWith("javaw")
                                          ? candidate.slice(0, -5) + "java"
                                          : candidate;
                                    const versionResult = await checkJavaCached(candidateJava);
                                    const versionText = `${versionResult?.stderr || ""} ${versionResult?.stdout || ""}`;
                                    const versionMatch = versionText.match(/version\s+"(\d+)(?:\.(\d+))?/i);
                                    if (!versionMatch) return null;
                                    const major =
                                        versionMatch[1] === "1"
                                            ? parseInt(versionMatch[2] || "0", 10)
                                            : parseInt(versionMatch[1], 10);
                                    return major === requiredJava ? candidate : null;
                                }),
                            );
                            const hit = batchResults.find(Boolean);
                            if (hit) {
                                jPath = hit;
                                sysLog(`Auto-sélection de Java ${requiredJava} détecté sur le système : ${hit}`);
                                break;
                            }
                        }
                    } catch (e: any) {
                        sysLog(`Détection automatique de Java impossible : ${e.message}`, true);
                    }
                    if (jPath === "javaw" || jPath === "java") {
                        jPath = store.globalSettings.defaultJavaPath || jPath;
                        sysLog(`Aucun Java ${requiredJava} trouvé; utilisation du Java par défaut : ${jPath}`);
                    }
                }
            }
        }

        if (ui.setStatusText) ui.setStatusText(t("msg_check_java", "Vérification de Java..."));

        let javaToTest = jPath === "javaw" || jPath === "java" ? "java" : jPath;
        if (javaToTest.toLowerCase().endsWith("javaw.exe")) javaToTest = javaToTest.slice(0, -9) + "java.exe";
        else if (javaToTest.toLowerCase().endsWith("javaw")) javaToTest = javaToTest.slice(0, -5) + "java";

        const res = await checkJavaCached(javaToTest);
        const javaExists = !res?.err;

        let detectedMajor: number | null = null;
        const verText = `${res?.stderr || ""} ${res?.stdout || ""}`;
        const verMatch = verText.match(/version\s+"(\d+)(?:\.(\d+))?/i);
        if (verMatch) {
            detectedMajor = verMatch[1] === "1" ? parseInt(verMatch[2] || "0", 10) : parseInt(verMatch[1], 10);
        }

        const isVersionIncompatible =
            detectedMajor !== null &&
            ((requiredJava >= 17 && detectedMajor < requiredJava) ||
                (requiredJava === 8 && detectedMajor > 8) ||
                (requiredJava === 17 && (inst.loader === "forge" || inst.loader === "neoforge") && detectedMajor >= 24));

        if (!javaExists || isVersionIncompatible) {
            const confirmMsg = !javaExists
                ? t("msg_java_not_found_prompt", "Java introuvable ou incorrect ! Voulez-vous installer automatiquement Java ") +
                  requiredJava +
                  " ?"
                : t(
                      "msg_java_version_mismatch_prompt",
                      "Cette version de Minecraft requiert Java {req}, mais votre configuration utilise Java {cur}.\nVoulez-vous installer et utiliser automatiquement Java {req} ?",
                  )
                      .replace("{req}", String(requiredJava))
                      .replace("{cur}", String(detectedMajor));

            if (ui.showCustomConfirm && (await ui.showCustomConfirm(confirmMsg))) {
                const newJava = ui.downloadJavaAuto ? await ui.downloadJavaAuto(requiredJava) : null;
                if (newJava) {
                    jPath = newJava;
                    inst.javaPath = newJava;
                    javaToTest = newJava === "javaw" || newJava === "java" ? "java" : newJava;
                    if (javaToTest.toLowerCase().endsWith("javaw.exe")) javaToTest = javaToTest.slice(0, -9) + "java.exe";
                    else if (javaToTest.toLowerCase().endsWith("javaw")) javaToTest = javaToTest.slice(0, -5) + "java";
                    safeWriteJSONAsync(store.instanceFile, store.allInstances);
                } else {
                    if (ui.setStatusText) ui.setStatusText(t("msg_err_java", "Erreur Java"));
                    if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                    setUIState();
                    return;
                }
            } else if (!javaExists || isVersionIncompatible) {
                if (ui.setStatusText) ui.setStatusText(t("msg_err_java", "Erreur Java"));
                if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                setUIState();
                return;
            }
        }

        if (inst.servers?.length > 0) {
            try {
                await instanceApi.syncServersDat(instancePath, inst.servers);
            } catch (e) {
                sysLog("Erreur de sync serveur: " + e, true);
            }
        }

        let authObj: any = {
            access_token: "0",
            client_token: "0",
            uuid: acc.uuid || "0",
            name: acc.name,
            user_properties: "{}",
            user_type: "legacy",
            meta: { type: "legacy" },
        };
        if (acc.type === "microsoft" && acc.mclcAuth && !isOffline) {
            if (ui.setStatusText) ui.setStatusText(t("msg_check_ms_session", "Vérification de la session Microsoft..."));
            const tokenExpiresAt = Number(acc.mclcAuth.meta?.expiresAt || 0);
            const tokenIsFresh = Boolean(acc.mclcAuth.access_token) && tokenExpiresAt > Date.now() + 10 * 60 * 1000;
            let sessionValid = tokenIsFresh;
            if (!sessionValid) {
                try {
                    const refreshRes = await authApi.refreshMicrosoft(acc.mclcAuth.meta.msaCacheKey) as any;
                    if (refreshRes.success && refreshRes.access_token) {
                        acc.mclcAuth.access_token = refreshRes.access_token;
                        if (!acc.mclcAuth.meta) acc.mclcAuth.meta = {};
                        if (typeof refreshRes.expiresAt === "number") acc.mclcAuth.meta.expiresAt = refreshRes.expiresAt;
                        try {
                            await writeSecureJson(store.accountFile, {
                                list: store.allAccounts,
                                lastUsed: store.selectedAccountIdx,
                            });
                        } catch (writeErr: any) {
                            sysLog("Erreur sauvegarde token rafraîchi: " + (writeErr?.message || writeErr), true);
                        }
                        sessionValid = true;
                    }
                } catch (e: any) {
                    sysLog("Erreur refresh token: " + e.message, true);
                }
            } else {
                sysLog(`[AUTH] Session Microsoft encore valide (${Math.round((tokenExpiresAt - Date.now()) / 60000)} min restantes), rafraîchissement évité.`);
            }

            if (!sessionValid) {
                if (ui.showToast) ui.showToast(t("msg_session_expired", "Session expirée. Reconnexion requise..."), "info");
                store._msLoginSessionActive = true;

                if (ui.showMsModal) ui.showMsModal();

                try {
                    const result = await authApi.loginMicrosoft() as any;
                    if (result.success) {
                        acc.mclcAuth = result.auth;
                        acc.name = result.auth.name;
                        acc.uuid = result.auth.uuid;
                        try {
                            await writeSecureJson(store.accountFile, {
                                list: store.allAccounts,
                                lastUsed: store.selectedAccountIdx,
                            });
                        } catch (writeErr: any) {
                            sysLog("Erreur sauvegarde compte Microsoft: " + (writeErr?.message || writeErr), true);
                        }
                        renderAccountManager();
                        updateAccountDropdown();
                        if (ui.showToast) ui.showToast(t("msg_login_success", "Connexion réussie !"), "success");
                        sessionValid = true;
                    } else if (result.cancelled) {
                        if (ui.showToast) ui.showToast(t("ms_device_cancelled", "Connexion Microsoft annulée."), "info");
                    } else {
                        let errMsg = result.error || "";
                        if (result.errorCode === "ERR_AUTH_RUNNING") errMsg = t("msg_err_auth_running", "Une connexion Microsoft est déjà en cours.");
                        else if (result.errorCode === "ERR_NO_MC_TOKEN") errMsg = t("msg_err_no_mc_token", "Jeton Minecraft introuvable.");
                        else if (result.errorCode === "ERR_NO_MC_PROFILE") errMsg = t("msg_err_no_mc_profile", "Aucun profil Minecraft trouvé.");
                        if (ui.showToast) ui.showToast(t("msg_err_ms", "Erreur Microsoft : ") + errMsg, "error");
                    }
                } catch (e: any) {
                    if (ui.showToast) ui.showToast(t("msg_err_sys", "Erreur système : ") + e.message, "error");
                } finally {
                    store._msLoginSessionActive = false;
                    if (ui.hideMsModal) ui.hideMsModal();
                }
            }

            if (!sessionValid) {
                if (ui.setStatusText) ui.setStatusText(t("status_ready", "Prêt"));
                setUIState();
                return;
            }
            authObj = acc.mclcAuth;
        }

        let effectiveFastSizeOnly = Boolean(store.globalSettings.fastSizeOnly);
        try {
            const hSettings = await horizonApi.getSettings() as any;
            if (hSettings && hSettings.verifyIntegrityOnLaunch === true) {
                effectiveFastSizeOnly = false;
            }
        } catch (_) {}

        const opts: any = {
            instanceId: inst.name,
            offline: isOffline,
            fastSizeOnly: effectiveFastSizeOnly,
            authorization: authObj,
            root: instancePath,
            version: { number: inst.version, type: "release" },
            memory: { max: ramMB + "M", min: "1024M" },
            javaPath: jPath,
            customArgs,
            customLaunchArgs,
            preLaunchCmd: inst.preLaunchCmd?.trim() || null,
            window: { width: resW, height: resH },
            overrides: { detached: false },
            spawnOptions: { detached: false, shell: false, windowsHide: true },
            logFilePath: store._gameLogFiles?.[inst.name] || null,
        };

        if (inst.autoConnect) {
            const autoConnectValid = /^[a-zA-Z0-9.-]+(:\d{1,5})?$/.test(inst.autoConnect.trim());
            if (!autoConnectValid) {
                sysLog(`autoConnect ignoré : format invalide "${inst.autoConnect}"`, true);
                if (ui.showToast) ui.showToast(t("msg_err_autoconnect", "Adresse de connexion automatique invalide, ignorée."), "error");
            } else {
                const parts = inst.autoConnect.split(":");
                const srvHost = parts[0];
                const srvPort = parts[1] ? parseInt(parts[1], 10) : 25565;
                if (srvHost && srvPort >= 1 && srvPort <= 65535) {
                    const vParts = (inst.version || "").split(".");
                    const isModernVer =
                        vParts[0] === "1" ? (parseInt(vParts[1], 10) || 0) >= 20 : (parseInt(vParts[0], 10) || 0) >= 20;
                    if (isModernVer) {
                        opts.quickPlay = { type: "multiplayer", identifier: `${srvHost}:${srvPort}` };
                    } else {
                        opts.server = { host: srvHost, port: srvPort };
                    }
                }
            }
        }

        if (inst.loader === "fabric" || inst.loader === "quilt") {
            const isFabric = inst.loader === "fabric";
            try {
                if (ui.setStatusText) {
                    ui.setStatusText(
                        isFabric
                            ? t("msg_install_fabric", "Installation de Fabric...")
                            : t("msg_install_quilt", "Installation de Quilt..."),
                    );
                }
                opts.version.custom = await gameApi.ensureLoaderProfile({
                    instanceDir: instancePath,
                    loader: inst.loader,
                    mcVersion: inst.version,
                    loaderVersion: inst.loaderVersion || null,
                    offline: Boolean(isOffline),
                });
            } catch (e: any) {
                sysLog(`Erreur ${isFabric ? "Fabric" : "Quilt"}: ${e?.message || e}`, true);
                if (ui.showToast) {
                    ui.showToast(
                        (isFabric ? t("msg_err_fabric", "Erreur Fabric : ") : t("msg_err_quilt", "Erreur Quilt : ")) +
                            (e?.message || e),
                        "error",
                    );
                }
                if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                setUIState();
                return;
            }
        } else if (inst.loader === "forge" || inst.loader === "neoforge") {
            if (ui.setStatusText) ui.setStatusText(`${t("msg_prep_loader", "Préparation de ")}${inst.loader}...`);
            sysLog(`Configuration de l'environnement ${inst.loader} ${inst.loaderVersion || "latest"}...`);
            if (!inst.loaderVersion && fetchLoaderVersions && !isOffline) {
                try {
                    const lVers = await fetchLoaderVersions(inst.loader, inst.version);
                    if (Array.isArray(lVers) && lVers.length > 0) {
                        inst.loaderVersion = lVers[0];
                        safeWriteJSONAsync(store.instanceFile, store.allInstances);
                    }
                } catch (_) {}
            }
            if (!inst.loaderVersion) {
                if (ui.showToast) ui.showToast(t("msg_err_no_loader_version", `Version exacte de ${inst.loader} manquante.`), "error");
                if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                setUIState();
                return;
            }
            if (!/^[\w.-]+$/.test(inst.loaderVersion)) {
                sysLog(`Version de loader invalide ou dangereuse : "${inst.loaderVersion}"`, true);
                if (ui.showToast) ui.showToast(t("msg_err_no_loader_version", `Version de ${inst.loader} invalide.`), "error");
                if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                setUIState();
                return;
            }

            let prep: any = null;
            try {
                prep = await gameApi.prepareForgeInstaller({
                    instanceDir: instancePath,
                    loader: inst.loader,
                    mcVersion: inst.version,
                    loaderVersion: inst.loaderVersion,
                    offline: Boolean(isOffline),
                });
            } catch (prepErr: any) {
                sysLog(`Erreur préparation ${inst.loader}: ${prepErr?.message || prepErr}`, true);
                if (ui.showToast) ui.showToast(prepErr?.message || `Erreur ${inst.loader}`, "error");
                if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                setUIState();
                return;
            }

            const installerPath = prep.installerPath;
            const needsInstall = Boolean(prep.needsInstall);
            if (!needsInstall && prep.customVersion) {
                opts.version.custom = prep.customVersion;
            }
            if (prep.shouldDownload && prep.downloadUrl && prep.expectedSha1) {
                try {
                    if (ui.setStatusText) ui.setStatusText(`${t("msg_dl_loader", "Téléchargement de ")}${inst.loader} (Patientez)...`);
                    await yieldUI();

                    const downloadUrl = prep.downloadUrl;
                    const expectedSha1 = prep.expectedSha1;

                    sysLog(`Téléchargement de l'installeur depuis : ${downloadUrl}`);
                    const progressId = `loader-${inst.loader}-${Date.now()}`;
                    const unsubscribeDl = ipcOn("download-progress", (p: any) => {
                        if (p?.progressId !== progressId) return;
                        if (p.totalBytes > 0) {
                            const pct = Math.min(100, p.percent || 0);
                            if (ui.setProgressBar) ui.setProgressBar(pct);
                            const msg = `${t("msg_dl_loader", "Téléchargement de ")}${inst.loader} : ${pct}%`;
                            if (ui.setStatusText) ui.setStatusText(msg);
                            if (ui.setAutoStatusText) ui.setAutoStatusText(msg);
                        }
                    });
                    try {
                        const dlRes = await modApi.downloadFileStream({
                            url: downloadUrl,
                            destPath: installerPath,
                            expectedHash: expectedSha1,
                            hashAlgo: "sha1",
                            progressId,
                        });
                        if (!dlRes?.success) {
                            throw new Error(dlRes?.error || `Impossible de télécharger ou vérifier l'installeur ${inst.loader}.`);
                        }
                    } finally {
                        if (unsubscribeDl) unsubscribeDl();
                    }
                    sysLog(`SHA1 vérifié pour ${inst.loader} ${inst.loaderVersion}.`);
                    if (ui.setProgressBar) ui.setProgressBar(100);
                    if (ui.setStatusText) ui.setStatusText(t("msg_dl_complete", "Téléchargement terminé !"));
                    if (ui.setProgressBar) ui.setProgressBar(-1);
                    sysLog(`Installeur ${inst.loader} téléchargé.`);
                } catch (err: any) {
                    sysLog(`Erreur téléchargement ${inst.loader}: ` + err.message, true);
                    try {
                        if (await existsSafe(installerPath)) await fs.promises.unlink(installerPath);
                    } catch (_: any) {
                        if (_ && _.code !== "ENOENT") console.warn("Ignored error in LaunchManager.ts:", _);
                    }
                    if (ui.showToast) ui.showToast(t("msg_err_install_loader", "Impossible d'installer le chargeur pour cette version."), "error");
                    if (ui.setStatusText) ui.setStatusText(t("status_ready", "Prêt"));
                    if (ui.setProgressBar) ui.setProgressBar(-1);
                    if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                    setUIState();
                    return;
                }
            }

            if (needsInstall) {
                if (inst.loader === "forge" || inst.loader === "neoforge") {
                    if (ui.setStatusText) {
                        ui.setStatusText(t("msg_install_forge", "Installation de {0} (Patientez quelques minutes)...").replace("{0}", inst.loader));
                    }
                    try {
                        const res = await gameApi.runForgeInstaller({
                            javaPath: javaToTest,
                            installerPath,
                            rootPath: instancePath,
                        });
                        if (res.err) {
                            sysLog(`Installation ${inst.loader} échouée : ${res.err}`, true);
                            if (ui.showToast) {
                                ui.showToast(
                                    t("msg_warn_forge_fallback", `Installeur ${inst.loader} en échec (${res.err}), tentative de lancement direct...`),
                                    "warning",
                                );
                            }
                            opts.forge = installerPath;
                        } else {
                            sysLog("Installation Forge terminée.");
                            const postPrep = await gameApi.prepareForgeInstaller({
                                    instanceDir: instancePath,
                                    loader: inst.loader,
                                    mcVersion: inst.version,
                                    loaderVersion: inst.loaderVersion,
                                    offline: true,
                                })
                                .catch(() => null);
                            if (postPrep?.customVersion) {
                                opts.version.custom = postPrep.customVersion;
                            } else {
                                opts.forge = installerPath;
                            }
                        }
                    } catch (_) {
                        opts.forge = installerPath;
                    }
                } else {
                    opts.forge = installerPath;
                }
            }
        }

        if (ui.setStatusText) ui.setStatusText(t("msg_prep_files", "Préparation des fichiers..."));
        store.activeInstances.add(inst.name);
        store.primaryRpcInstance = inst.name;
        setUIState();
        renderUI();
        updateRPC(inst);

        if (isOffline) {
            const hasLibs = await gameApi.hasInstanceLibraries(instancePath).catch(() => false);
            if (!hasLibs) {
                sysLog("Premier lancement en mode hors-ligne détecté (pas de librairies). Annulation.", true);
                if (ui.showToast) {
                    ui.showToast(t("err_offline_first_launch", "Internet est requis pour le premier lancement afin de télécharger les fichiers du jeu."), "error");
                }
                if (ui.setStatusText) ui.setStatusText(t("status_ready", "Prêt"));
                if (ui.setProgressBar) ui.setProgressBar(-1);
                if (ui.abortAutoLaunch) ui.abortAutoLaunch();
                store.activeInstances.delete(inst.name);
                if (store.primaryRpcInstance === inst.name) {
                    store.primaryRpcInstance = store.activeInstances.size > 0 ? Array.from(store.activeInstances)[0] : null;
                    updateRPC(null);
                }
                setUIState();
                renderUI();
                return;
            }
        }

        if (extraOpts?.quickPlay) {
            opts.quickPlay = extraOpts.quickPlay;
        }
        sysLog("Démarrage du processus MCLC...");
        gameApi.launch(opts).catch((err: any) => {
            const msg = err?.message || String(err);
            sysLog(`Erreur lancement jeu : ${msg}`, true);
            store.activeInstances.delete(inst.name);
            if (store.primaryRpcInstance === inst.name) {
                store.primaryRpcInstance = store.activeInstances.size > 0 ? Array.from(store.activeInstances)[0] : null;
                updateRPC(null);
            }
            appEvents.emit("ui:set-state");
            appEvents.emit("ui:render");
            showToast(`Erreur lancement : ${msg}`, "error");
        });
    } finally {
        _launchingInstances.delete(inst.name);
    }
}
