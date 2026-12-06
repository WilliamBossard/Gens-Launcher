// @ts-check
import { store } from "../store.js";
import { sysLog, yieldUI } from "../utils.js";

const fs = window.api.fs;
const path = window.api.path;

const INSTANCE_CONFIG_KEYS = [
    'version', 'loader', 'loaderVersion',
    'ram', 'javaPath', 'jvmArgs', 'jvmProfile',
    'resW', 'resH', 'notes', 'group',
    'backupMode', 'backupLimit', 'disableHorizon',
    'autoConnect', 'modrinthId', 'servers', 'icon',
];

const CLOUD_META_SUBPATH = ['gens', 'launcher_config.json'];

const SAFE_CLOUD_JVM_BOOL_FLAGS = new Set([
    '-server',
    '-da',
    '-dsa',
    '-ea',
    '-esa'
]);

const SAFE_CLOUD_JVM_MEM_RE = /^-Xm(?:s|x|n)[1-9]\d*[kmgKMG]?$|^-Xss[1-9]\d*[kmgKMG]?$/;
const SAFE_CLOUD_JVM_XX_BOOL_RE = /^-XX:[+-][A-Za-z][A-Za-z0-9]{1,63}$/;
const SAFE_CLOUD_JVM_XX_NUM_RE = /^-XX:[A-Za-z][A-Za-z0-9]{1,63}=\d+[kmgKMG]?$/;
const SAFE_CLOUD_JVM_D_SAFE_RE = /^-D(?:file\.encoding|fml\.ignoreInvalidMinecraftCertificates|fml\.ignorePatchDiscrepancies|user\.language|user\.country|java\.net\.preferIPv4Stack)=[A-Za-z0-9._-]{1,32}$/;

const BLOCKED_CLOUD_XX_NAMES = new Set([
    'onoutofmemoryerror', 'onerror', 'compilecommandfile', 'flightrecorderoptions',
    'logfile', 'errorfile', 'heapdumppath', 'archiveclassesatexit', 'sharedarchivefile',
    'unlockdiagnosticvmoptions'
]);

/**
 * Filtre strictement (allowlist) les arguments JVM importés depuis le Cloud.
 * Retourne une chaîne filtrée (format attendu par inst.jvmArgs) tout en rejetant
 * tout flag potentiellement dangereux.
 * @param {unknown} rawJvmArgs
 * @returns {string | undefined}
 */
function sanitizeSyncedJvmArgs(rawJvmArgs) {
    if (rawJvmArgs == null) return undefined;
    const isStr = typeof rawJvmArgs === 'string';
    const tokens = isStr
        ? rawJvmArgs.trim().split(/\s+/).filter(Boolean)
        : (Array.isArray(rawJvmArgs) ? rawJvmArgs.map(v => String(v).trim()).filter(Boolean) : null);
    if (!tokens) return undefined;

    /** @type {string[]} */
    const accepted = [];
    for (const arg of tokens.slice(0, 64)) {
        if (/[\0\r\n]/.test(arg) || arg.startsWith('@')) continue;
        if (SAFE_CLOUD_JVM_BOOL_FLAGS.has(arg) ||
            SAFE_CLOUD_JVM_MEM_RE.test(arg) ||
            SAFE_CLOUD_JVM_D_SAFE_RE.test(arg)) {
            accepted.push(arg);
            continue;
        }
        if (SAFE_CLOUD_JVM_XX_BOOL_RE.test(arg) || SAFE_CLOUD_JVM_XX_NUM_RE.test(arg)) {
            const flagName = arg.slice(4).replace(/^[+-]/, '').split('=')[0].toLowerCase();
            if (!BLOCKED_CLOUD_XX_NAMES.has(flagName)) {
                accepted.push(arg);
                continue;
            }
        }
        sysLog(`[HORIZON] Argument JVM cloud non autorisé ignoré : "${arg}"`, true);
    }
    return accepted.join(' ');
}

/**
 * @param {any} inst
 * @param {{ preserveTimestamp?: boolean }} [opts]
 */
export async function writeInstanceMetaForCloud(inst, opts = {}) {
    if (!inst) return;
    try {
        const instFolder = path.join(store.instancesRoot, window.safeDir(inst.name));
        const metaDir  = path.join(instFolder, CLOUD_META_SUBPATH[0]);
        const metaPath = path.join(metaDir, CLOUD_META_SUBPATH[1]);

        await fs.promises.mkdir(metaDir, { recursive: true });

        const now = Date.now();
        const ts = (opts.preserveTimestamp && inst._localConfigUpdatedAt)
            ? Number(inst._localConfigUpdatedAt)
            : Math.max(now, Number(inst._localConfigUpdatedAt) || 0);
        inst._localConfigUpdatedAt = ts;

        /** @type {Record<string, any>} */
        const config = {};
        for (const key of INSTANCE_CONFIG_KEYS) {
            if (key in inst) config[key] = inst[key];
        }
        config._cloudExportedAt = ts;
        config._localConfigUpdatedAt = ts;

        await window.safeWriteJSONAsync(metaPath, config);
        try {
            await window.safeWriteJSONAsync(path.join(instFolder, "instance.json"), inst);
        } catch (_) {}
        sysLog(`[HORIZON] Métadonnées d'instance écrites pour upload : "${inst.name}"`);
    } catch (/** @type {any} */ e) {
        sysLog(`[HORIZON] Erreur écriture métadonnées cloud pour "${inst?.name}" : ${e.message}`, true);
    }
}

/**
 * @param {string|null} [instanceSafeName]
 */
export async function mergeInstanceConfigFromDisk(instanceSafeName = null) {
    try {
        let changed = false;
        const targets = instanceSafeName
            ? store.allInstances.filter(inst => window.safeDir(inst.name) === instanceSafeName)
            : store.allInstances;

        for (const inst of targets) {
            const instFolder = path.join(store.instancesRoot, window.safeDir(inst.name));
            const metaPath   = path.join(instFolder, ...CLOUD_META_SUBPATH);
            try {
                const raw = await fs.promises.readFile(metaPath, 'utf8');
                const cloudConfig = JSON.parse(raw);

                if (!cloudConfig || typeof cloudConfig !== 'object') continue;

                const cloudTs = Number(cloudConfig._cloudExportedAt || cloudConfig._localConfigUpdatedAt) || 0;
                const localTs = Number(inst._localConfigUpdatedAt) || 0;

                if (localTs > 0 && cloudTs <= localTs) {
                    if (cloudTs < localTs) {
                        sysLog(`[HORIZON] Config locale de "${inst.name}" plus récente que le cloud — conservation des paramètres locaux.`);
                        await writeInstanceMetaForCloud(inst, { preserveTimestamp: true });
                    }
                    continue;
                }

                let instChanged = false;
                let loaderOrVerChanged = false;
                for (const key of INSTANCE_CONFIG_KEYS) {
                    if (key in cloudConfig && JSON.stringify(cloudConfig[key]) !== JSON.stringify(inst[key])) {
                        if (key === 'javaPath' && cloudConfig.javaPath) {
                            const normPath = (/** @type {string} */ s) => {
                                const resolved = path.resolve(s);
                                return window.api.platform === 'win32' ? resolved.toLowerCase() : resolved;
                            };
                            const cand = normPath(cloudConfig.javaPath);
                            const homedir = window.api?.os?.userInfo?.()?.homedir || '';
                            const blockedBases = [
                                store.instancesRoot,
                                homedir ? path.join(homedir, 'Downloads') : '',
                                homedir ? path.join(homedir, 'Desktop') : '',
                            ].filter(Boolean).map(normPath);
                            const sep = window.api.platform === 'win32' ? '\\' : '/';
                            if (blockedBases.some(b => cand === b || cand.startsWith(b + sep))) {
                                sysLog(`[HORIZON] Bloqué javaPath du cloud dans un répertoire non fiable : "${cloudConfig.javaPath}"`, true);
                                continue;
                            }
                            const exists = await window.existsSafe(cloudConfig.javaPath);
                            if (!exists) {
                                sysLog(`[HORIZON] Ignoré javaPath du cloud introuvable sur cette machine : "${cloudConfig.javaPath}"`);
                                continue;
                            }
                        }
                        if (key === 'jvmArgs') {
                            const safeArgs = sanitizeSyncedJvmArgs(cloudConfig.jvmArgs);
                            if (safeArgs === undefined) continue;
                            if (JSON.stringify(safeArgs) === JSON.stringify(inst.jvmArgs)) continue;
                            inst.jvmArgs = safeArgs;
                            instChanged = true;
                            changed = true;
                            continue;
                        }
                        if (key === 'version' || key === 'loader' || key === 'loaderVersion') {
                            loaderOrVerChanged = true;
                        }
                        inst[key] = cloudConfig[key];
                        instChanged = true;
                        changed = true;
                    }
                }

                if (cloudTs > 0) {
                    inst._localConfigUpdatedAt = cloudTs;
                }

                if (instChanged) {
                    sysLog(`[HORIZON] Config de "${inst.name}" mise à jour depuis le cloud ` +
                           `(exportée le ${new Date(cloudTs).toLocaleString()}).`);
                    try {
                        await window.safeWriteJSONAsync(path.join(instFolder, "instance.json"), inst);
                    } catch (_) {}
                    if (loaderOrVerChanged && typeof window !== 'undefined' && window.showToast && window.t) {
                        const msg = window.t("msg_cloud_config_updated", `Configuration de "{name}" mise à jour depuis le Cloud.`).replace("{name}", inst.name);
                        window.showToast(msg, "info");
                    }
                }
            } catch (/** @type {any} */ e) {
                if (e && e.code !== 'ENOENT') {
                    sysLog(`[HORIZON] Erreur lecture config cloud de "${inst.name}" : ${e.message}`, true);
                }
            }
        }

        if (changed) {
            await window.safeWriteJSONAsync(store.instanceFile, store.allInstances);
            sysLog('[HORIZON] instances.json mis à jour avec la config venue du cloud.');
            if (window.renderUI) window.renderUI();
        }
        return changed;
    } catch (/** @type {any} */ e) {
        sysLog(`[HORIZON] Erreur mergeInstanceConfigFromDisk : ${e.message}`, true);
        return false;
    }
}

export async function getCloudSettings() {
    try {
        const hSettings = await window.api.invoke("get-horizon-settings");
        return {
            systemEnabled: (hSettings.systemEnabled === true || hSettings.systemEnabled === "true"),
            autoSync: (hSettings.autoSync === true || hSettings.autoSync === "true"),
            autoUpload: (hSettings.autoUpload === true || hSettings.autoUpload === "true")
        };
    } catch (e) {
        return { systemEnabled: false, autoSync: false, autoUpload: false };
    }
}

/**
 * @param {any} inst
 * @param {string} mode
 * @param {any} [ui]
 */
export async function performAutoBackup(inst, mode, ui) {
    sysLog(`[DEBUG] performAutoBackup called for ${inst?.name}, mode=${mode}, inst.backupMode=${inst?.backupMode}`);
    if (!inst || inst.backupMode !== mode) return;
    if (inst._backupRunning) { sysLog(`Auto-backup ${inst.name} : déjà en cours, ignoré.`); return; }
    inst._backupRunning = true;
    const instDir = path.join(store.instancesRoot, window.safeDir(inst.name));
    const limit = inst.backupLimit || 5;

    if (ui && ui.showLoading) ui.showLoading(window.t("msg_autobackup_running", "Auto-Backup en cours..."));
    await yieldUI();
    /**
     * @param {any} eventOrData
     * @param {any} [maybeData]
     */
    const onProg = (eventOrData, maybeData) => {
        const data = maybeData !== undefined ? maybeData : eventOrData;
        if (!data || typeof data.percent !== "number") return;
        if (ui && ui.showLoading) {
            ui.showLoading(window.t("msg_autobackup_running", "Auto-Backup en cours...") + ` ${data.percent}%`);
        }
    };
    const cleanupProgress = window.api.on("zip-progress", onProg);
    try {
        const res = await window.api.invoke("auto-backup-instance", { instDir, limit });
        if (res && Array.isArray(res.created)) {
            for (const zipPath of res.created) {
                sysLog(`Auto-backup créé : ${zipPath}`);
            }
        }
    } catch (/** @type {any} */ e) {
        sysLog(`Auto-backup erreur: ${e.message}`, true);
    } finally {
        if (cleanupProgress) cleanupProgress();
        inst._backupRunning = false;
        if (ui && ui.hideLoading) ui.hideLoading();
    }
}

/**
 * @param {string} mcVersion
 * @returns {number}
 */
export function getRequiredJavaVersion(mcVersion) {
    if (!mcVersion) return 21;
    let minor = 0;
    let patch = 0;
    const mcMatch = mcVersion.match(/(?:^|[^\d.])1\.(\d+)(?:\.(\d+))?/);
    if (mcMatch) {
        minor = parseInt(mcMatch[1]) || 0;
        patch = parseInt(mcMatch[2]) || 0;
    } else {
        const parts = mcVersion.split('.');
        if (parts[0] === '1') {
            minor = parseInt(parts[1]) || 0;
            patch = parseInt(parts[2]) || 0;
        } else {
            minor = parseInt(parts[0]) || 0;
            patch = parseInt(parts[1]) || 0;
        }
    }
    if (minor >= 26) return 25;
    if (minor > 20 || (minor === 20 && patch >= 5)) return 21;
    if (minor >= 17) return 17;
    return 8;
}

/**
 * @param {any} inst
 * @param {string} instancePath
 */
export async function detectRequiredJavaVersion(inst, instancePath) {
    const mcVersion = typeof inst === "string" ? inst : inst?.version;
    const fallback = getRequiredJavaVersion(mcVersion);
    if (!mcVersion || !instancePath) return fallback;

    const isOffline = store.globalSettings?.offlineMode || (typeof window !== "undefined" && window.isTrulyOnline === false);
    try {
        const major = await window.api.invoke("detect-required-java-version", {
            instanceDir: instancePath,
            mcVersion,
            offline: Boolean(isOffline),
        });
        if (typeof major === "number" && major >= 8 && major <= 99) {
            return major;
        }
    } catch (_) {}

    return fallback;
}

/**
 * @param {string} instanceName
 * @param {number | null} [exitCode]
 */
export async function analyzeCrash(instanceName, exitCode = null) {
    await new Promise(resolve => setTimeout(resolve, 500));

    const instDir = path.join(store.instancesRoot, window.safeDir(instanceName));
    /** @type {{ cause: string, action: string, logExcerpt: string, mod: string | null, javaNeeded?: string }} */
    const result = {
        cause: window.t("cause_unknown", "Raison inconnue"),
        action: window.t("action_unknown", "Aucune action spécifique recommandée. Vérifiez les logs complets."),
        logExcerpt: "",
        mod: null,
    };
    try {
        const uiLogs = document.getElementById("log-output")?.textContent || "";
        const analyzed = await window.api.invoke("analyze-crash", {
            instDir,
            uiLogs: uiLogs.slice(-60000),
            exitCode: typeof exitCode === "number" ? exitCode : null,
        });
        if (analyzed) {
            let cause = window.t(analyzed.causeKey, analyzed.causeFallback);
            let action = window.t(analyzed.actionKey, analyzed.actionFallback);
            if (analyzed.params && typeof analyzed.params === "object") {
                for (const [k, v] of Object.entries(analyzed.params)) {
                    cause = cause.replaceAll(`{${k}}`, String(v));
                    action = action.replaceAll(`{${k}}`, String(v));
                }
            }
            result.cause = cause;
            result.action = action;
            result.logExcerpt = analyzed.logExcerpt || "";
            result.mod = analyzed.mod ?? null;
            if (analyzed.javaNeeded) result.javaNeeded = analyzed.javaNeeded;
        }
    } catch (/** @type {any} */ e) {
        console.error("Crash analyzer error:", e);
        sysLog("Crash analyzer erreur : " + e.message, true);
    }
    return result;
}
