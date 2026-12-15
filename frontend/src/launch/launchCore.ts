import { store } from "../store";
import { existsSafe, safeDir, safeWriteJSONAsync, showToast, sysLog, t, yieldUI } from "../utils";
import { fsUtils, gameApi, getBootInfo, horizonApi, ipcOn, javaApi, osUtils, pathUtils } from "../tauri/client";
import { renderUI } from "../ui/InstancesUI";

const fs = ({ promises: fsUtils });
const path = pathUtils;

const INSTANCE_CONFIG_KEYS = [
    "version",
    "loader",
    "loaderVersion",
    "ram",
    "javaPath",
    "jvmArgs",
    "launchArgs",
    "jvmProfile",
    "resW",
    "resH",
    "notes",
    "group",
    "backupMode",
    "backupLimit",
    "disableHorizon",
    "autoConnect",
    "modrinthId",
    "servers",
    "icon",
] as const;

const CLOUD_META_SUBPATH = ["gens", "launcher_config.json"] as const;

const SAFE_CLOUD_JVM_BOOL_FLAGS = new Set(["-server", "-da", "-dsa", "-ea", "-esa"]);

const SAFE_CLOUD_JVM_MEM_RE = /^-Xm(?:s|x|n)[1-9]\d*[kmgKMG]?$|^-Xss[1-9]\d*[kmgKMG]?$/;
const SAFE_CLOUD_JVM_XX_BOOL_RE = /^-XX:[+-][A-Za-z][A-Za-z0-9]{1,63}$/;
const SAFE_CLOUD_JVM_XX_NUM_RE = /^-XX:[A-Za-z][A-Za-z0-9]{1,63}=\d+[kmgKMG]?$/;
const SAFE_CLOUD_JVM_D_SAFE_RE =
    /^-D(?:file\.encoding|fml\.ignoreInvalidMinecraftCertificates|fml\.ignorePatchDiscrepancies|user\.language|user\.country|java\.net\.preferIPv4Stack)=[A-Za-z0-9._-]{1,32}$/;

const BLOCKED_CLOUD_XX_NAMES = new Set([
    "onoutofmemoryerror",
    "onerror",
    "compilecommandfile",
    "flightrecorderoptions",
    "logfile",
    "errorfile",
    "heapdumppath",
    "archiveclassesatexit",
    "sharedarchivefile",
    "unlockdiagnosticvmoptions",
]);

/**
 * Filtre strictement (allowlist) les arguments JVM importés depuis le Cloud.
 * Retourne une chaîne filtrée (format attendu par inst.jvmArgs) tout en rejetant
 * tout flag potentiellement dangereux.
 */
function sanitizeSyncedJvmArgs(rawJvmArgs: unknown): string | undefined {
    if (rawJvmArgs == null) return undefined;
    const isStr = typeof rawJvmArgs === "string";
    const tokens = isStr
        ? rawJvmArgs.trim().split(/\s+/).filter(Boolean)
        : Array.isArray(rawJvmArgs)
          ? rawJvmArgs.map((v) => String(v).trim()).filter(Boolean)
          : null;
    if (!tokens) return undefined;

    const accepted: string[] = [];
    for (const arg of tokens.slice(0, 64)) {
        if (/[\0\r\n]/.test(arg) || arg.startsWith("@")) continue;
        if (SAFE_CLOUD_JVM_BOOL_FLAGS.has(arg) || SAFE_CLOUD_JVM_MEM_RE.test(arg) || SAFE_CLOUD_JVM_D_SAFE_RE.test(arg)) {
            accepted.push(arg);
            continue;
        }
        if (SAFE_CLOUD_JVM_XX_BOOL_RE.test(arg) || SAFE_CLOUD_JVM_XX_NUM_RE.test(arg)) {
            const flagName = arg.slice(4).replace(/^[+-]/, "").split("=")[0].toLowerCase();
            if (!BLOCKED_CLOUD_XX_NAMES.has(flagName)) {
                accepted.push(arg);
                continue;
            }
        }
        sysLog(`[HORIZON] Argument JVM cloud non autorisé ignoré : "${arg}"`, true);
    }
    return accepted.join(" ");
}

export async function writeInstanceMetaForCloud(
    inst: any,
    opts: { preserveTimestamp?: boolean } = {},
): Promise<void> {
    if (!inst) return;
    try {
        const instFolder = path.join(store.instancesRoot, safeDir(inst.name));
        const metaDir = path.join(instFolder, CLOUD_META_SUBPATH[0]);
        const metaPath = path.join(metaDir, CLOUD_META_SUBPATH[1]);

        await fs.promises.mkdir(metaDir, { recursive: true });

        const now = Date.now();
        const ts =
            opts.preserveTimestamp && inst._localConfigUpdatedAt
                ? Number(inst._localConfigUpdatedAt)
                : Math.max(now, Number(inst._localConfigUpdatedAt) || 0);
        inst._localConfigUpdatedAt = ts;

        const config: Record<string, any> = {};
        for (const key of INSTANCE_CONFIG_KEYS) {
            if (key in inst) config[key] = inst[key];
        }
        config._cloudExportedAt = ts;
        config._localConfigUpdatedAt = ts;

        await safeWriteJSONAsync(metaPath, config);
        try {
            await safeWriteJSONAsync(path.join(instFolder, "instance.json"), inst);
        } catch (_) {}
        sysLog(`[HORIZON] Métadonnées d'instance écrites pour upload : "${inst.name}"`);
    } catch (e: any) {
        sysLog(`[HORIZON] Erreur écriture métadonnées cloud pour "${inst?.name}" : ${e.message}`, true);
    }
}

export async function mergeInstanceConfigFromDisk(instanceSafeName: string | null = null): Promise<boolean> {
    try {
        let changed = false;
        const targets = instanceSafeName
            ? store.allInstances.filter((inst: any) => safeDir(inst.name) === instanceSafeName)
            : store.allInstances;

        for (const inst of targets) {
            const instFolder = path.join(store.instancesRoot, safeDir(inst.name));
            const metaPath = path.join(instFolder, ...CLOUD_META_SUBPATH);
            try {
                const raw = await fs.promises.readFile(metaPath, "utf8");
                const cloudConfig = JSON.parse(raw);

                if (!cloudConfig || typeof cloudConfig !== "object") continue;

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
                    if (key in cloudConfig && JSON.stringify(cloudConfig[key]) !== JSON.stringify((inst as any)[key])) {
                        if (key === "javaPath" && cloudConfig.javaPath) {
                            const normPath = (s: string): string => {
                                const resolved = path.resolve(s);
                                return getBootInfo().platform === "win32" ? resolved.toLowerCase() : resolved;
                            };
                            const cand = normPath(cloudConfig.javaPath);
                            const homedir = osUtils.userInfo?.()?.homedir || "";
                            const blockedBases = [
                                store.instancesRoot,
                                homedir ? path.join(homedir, "Downloads") : "",
                                homedir ? path.join(homedir, "Desktop") : "",
                            ]
                                .filter(Boolean)
                                .map(normPath);
                            const sep = getBootInfo().platform === "win32" ? "\\" : "/";
                            if (blockedBases.some((b) => cand === b || cand.startsWith(b + sep))) {
                                sysLog(`[HORIZON] Bloqué javaPath du cloud dans un répertoire non fiable : "${cloudConfig.javaPath}"`, true);
                                continue;
                            }
                            const exists = await existsSafe(cloudConfig.javaPath);
                            if (!exists) {
                                sysLog(`[HORIZON] Ignoré javaPath du cloud introuvable sur cette machine : "${cloudConfig.javaPath}"`);
                                continue;
                            }
                        }
                        if (key === "jvmArgs") {
                            const safeArgs = sanitizeSyncedJvmArgs(cloudConfig.jvmArgs);
                            if (safeArgs === undefined) continue;
                            if (JSON.stringify(safeArgs) === JSON.stringify(inst.jvmArgs)) continue;
                            inst.jvmArgs = safeArgs;
                            instChanged = true;
                            changed = true;
                            continue;
                        }
                        if (key === "launchArgs") {
                            const raw = typeof cloudConfig.launchArgs === "string" ? cloudConfig.launchArgs.trim().split(/\s+/).filter(Boolean) : [];
                            const safeLaunch = raw
                                .slice(0, 32)
                                .filter((a: string) => /^--?[A-Za-z0-9._-]+(?:=[A-Za-z0-9._-]+)?$/.test(a) && !/^--?(?:accessToken|uuid|username|userType|session|clientToken|xuid)$/i.test(a.split("=")[0]))
                                .join(" ");
                            if (safeLaunch === (inst.launchArgs || "")) continue;
                            inst.launchArgs = safeLaunch;
                            instChanged = true;
                            changed = true;
                            continue;
                        }
                        if (key === "version" || key === "loader" || key === "loaderVersion") {
                            loaderOrVerChanged = true;
                        }
                        (inst as any)[key] = cloudConfig[key];
                        instChanged = true;
                        changed = true;
                    }
                }

                if (cloudTs > 0) {
                    inst._localConfigUpdatedAt = cloudTs;
                }

                if (instChanged) {
                    sysLog(
                        `[HORIZON] Config de "${inst.name}" mise à jour depuis le cloud ` +
                            `(exportée le ${new Date(cloudTs).toLocaleString()}).`,
                    );
                    try {
                        await safeWriteJSONAsync(path.join(instFolder, "instance.json"), inst);
                    } catch (_) {}
                    if (loaderOrVerChanged && typeof window !== "undefined") {
                        const msg = t("msg_cloud_config_updated", `Configuration de "{name}" mise à jour depuis le Cloud.`)
                            .replace("{name}", inst.name);
                        showToast(msg, "info");
                    }
                }
            } catch (e: any) {
                if (e && e.code !== "ENOENT") {
                    sysLog(`[HORIZON] Erreur lecture config cloud de "${inst.name}" : ${e.message}`, true);
                }
            }
        }

        if (changed) {
            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            sysLog("[HORIZON] instances.json mis à jour avec la config venue du cloud.");
            renderUI();
        }
        return changed;
    } catch (e: any) {
        sysLog(`[HORIZON] Erreur mergeInstanceConfigFromDisk : ${e.message}`, true);
        return false;
    }
}

export async function getCloudSettings(): Promise<{ systemEnabled: boolean; autoSync: boolean; autoUpload: boolean }> {
    try {
        const hSettings = await horizonApi.getSettings() as any;
        return {
            systemEnabled: hSettings.systemEnabled === true || hSettings.systemEnabled === "true",
            autoSync: hSettings.autoSync === true || hSettings.autoSync === "true",
            autoUpload: hSettings.autoUpload === true || hSettings.autoUpload === "true",
        };
    } catch (_) {
        return { systemEnabled: false, autoSync: false, autoUpload: false };
    }
}

export async function performAutoBackup(inst: any, mode: string, ui?: any): Promise<void> {
    sysLog(`[DEBUG] performAutoBackup called for ${inst?.name}, mode=${mode}, inst.backupMode=${inst?.backupMode}`);
    if (!inst || inst.backupMode !== mode) return;
    if (inst._backupRunning) {
        sysLog(`Auto-backup ${inst.name} : déjà en cours, ignoré.`);
        return;
    }
    inst._backupRunning = true;
    const instDir = path.join(store.instancesRoot, safeDir(inst.name));
    const limit = inst.backupLimit || 5;

    if (ui?.showLoading) ui.showLoading(t("msg_autobackup_running", "Auto-Backup en cours..."));
    await yieldUI();
    const onProg = (eventOrData: any, maybeData?: any) => {
        const data = maybeData !== undefined ? maybeData : eventOrData;
        if (!data || typeof data.percent !== "number") return;
        if (ui?.showLoading) {
            ui.showLoading(t("msg_autobackup_running", "Auto-Backup en cours...") + ` ${data.percent}%`);
        }
    };
    const cleanupProgress = ipcOn("zip-progress", onProg);
    try {
        const res = await gameApi.autoBackup(instDir, limit) as any;
        if (res && Array.isArray(res.created)) {
            for (const zipPath of res.created) {
                sysLog(`Auto-backup créé : ${zipPath}`);
            }
        }
    } catch (e: any) {
        sysLog(`Auto-backup erreur: ${e.message}`, true);
    } finally {
        if (cleanupProgress) cleanupProgress();
        inst._backupRunning = false;
        if (ui?.hideLoading) ui.hideLoading();
    }
}

export function getRequiredJavaVersion(mcVersion: string): number {
    if (!mcVersion) return 21;
    let minor = 0;
    let patch = 0;
    const mcMatch = mcVersion.match(/(?:^|[^\d.])1\.(\d+)(?:\.(\d+))?/);
    if (mcMatch) {
        minor = parseInt(mcMatch[1], 10) || 0;
        patch = parseInt(mcMatch[2], 10) || 0;
    } else {
        const parts = mcVersion.split(".");
        if (parts[0] === "1") {
            minor = parseInt(parts[1], 10) || 0;
            patch = parseInt(parts[2], 10) || 0;
        } else {
            minor = parseInt(parts[0], 10) || 0;
            patch = parseInt(parts[1], 10) || 0;
        }
    }
    if (minor >= 26) return 25;
    if (minor > 20 || (minor === 20 && patch >= 5)) return 21;
    if (minor >= 17) return 17;
    return 8;
}

export async function detectRequiredJavaVersion(inst: any, instancePath: string): Promise<number> {
    const mcVersion = typeof inst === "string" ? inst : inst?.version;
    const fallback = getRequiredJavaVersion(mcVersion);
    if (!mcVersion || !instancePath) return fallback;

    const isOffline = store.globalSettings?.offlineMode || (typeof window !== "undefined" && store.isTrulyOnline === false);
    try {
        const major = await javaApi.detectRequiredVersion(
            instancePath,
            mcVersion,
            Boolean(isOffline),
        ) as number;
        if (typeof major === "number" && major >= 8 && major <= 99) {
            return major;
        }
    } catch (_) {}

    return fallback;
}

export interface CrashAnalysisResult {
    cause: string;
    action: string;
    logExcerpt: string;
    mod: string | null;
    javaNeeded?: string;
}

export async function analyzeCrash(instanceName: string, exitCode: number | null = null): Promise<CrashAnalysisResult> {
    await new Promise((resolve) => setTimeout(resolve, 500));

    const instDir = path.join(store.instancesRoot, safeDir(instanceName));
    const result: CrashAnalysisResult = {
        cause: t("cause_unknown", "Raison inconnue"),
        action: t("action_unknown", "Aucune action spécifique recommandée. Vérifiez les logs complets."),
        logExcerpt: "",
        mod: null,
    };
    try {
        const uiLogs = document.getElementById("log-output")?.textContent || "";
        const analyzed = await gameApi.analyzeCrash(
            instDir,
            uiLogs.slice(-60000),
            typeof exitCode === "number" ? exitCode : null,
        ) as any;
        if (analyzed) {
            let cause = t(analyzed.causeKey, analyzed.causeFallback);
            let action = t(analyzed.actionKey, analyzed.actionFallback);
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
    } catch (e: any) {
        console.error("Crash analyzer error:", e);
        sysLog("Crash analyzer erreur : " + e.message, true);
    }
    return result;
}
