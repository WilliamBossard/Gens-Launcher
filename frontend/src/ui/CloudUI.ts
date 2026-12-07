import { store } from "../store";
import { getBootInfo, ipcInvoke } from "../tauri/client";
import { showToast, t } from "../utils";

let _checkCloudAtStartup: (...args: any[]) => any = () => {};
export function checkCloudAtStartup(...args: any[]): any {
    return _checkCloudAtStartup(...args);
}
let _checkHorizonUpdateAtStartup: (...args: any[]) => any = () => {};
export function checkHorizonUpdateAtStartup(...args: any[]): any {
    return _checkHorizonUpdateAtStartup(...args);
}
let _invalidateCloudCache: (...args: any[]) => any = () => {};
export function invalidateCloudCache(...args: any[]): any {
    return _invalidateCloudCache(...args);
}


function asBool(value: unknown): boolean {
    return value === true || value === "true";
}

type HorizonCategory = "auth" | "cache" | "manifests" | "metadata" | "root";

async function readSettingsDirect(
    root: HorizonCategory,
    file: string
): Promise<{ exists: boolean; data: Record<string, unknown> }> {
    try {
        const res = await ipcInvoke("read-horizon-json", { category: root, file });
        if (res && typeof res.exists === "boolean") {
            return {
                exists: res.exists,
                data: res.data && typeof res.data === "object" ? res.data : {},
            };
        }
    } catch {
        // ignore read error
    }
    return { exists: false, data: {} };
}

export function setupCloud(): void {
    let _sharedStatusPromise: Promise<any> | null = null;
    let _sharedSettingsPromise: Promise<{ exists: boolean; data: Record<string, unknown> }> | null =
        null;

    const getCoalescedHorizonStatus = (): Promise<any> => {
        if (!_sharedStatusPromise) {
            _sharedStatusPromise = ipcInvoke("check-horizon-status").finally(() => {
                setTimeout(() => {
                    _sharedStatusPromise = null;
                }, 2000);
            });
        }
        return _sharedStatusPromise;
    };

    const getCoalescedHorizonSettings = (): Promise<{
        exists: boolean;
        data: Record<string, unknown>;
    }> => {
        if (!_sharedSettingsPromise) {
            _sharedSettingsPromise = readSettingsDirect("root", "horizon_settings.json").finally(
                () => {
                    setTimeout(() => {
                        _sharedSettingsPromise = null;
                    }, 2000);
                }
            );
        }
        return _sharedSettingsPromise;
    };

    _invalidateCloudCache = () => {
        _sharedStatusPromise = null;
        _sharedSettingsPromise = null;
    };

    _checkCloudAtStartup = async () => {
        if (store.globalSettings.offlineMode || !store.isTrulyOnline) return;
        try {
            const { exists, data: parsed } = await getCoalescedHorizonSettings();
            if (!exists) return;
            const systemEnabled = asBool(parsed.systemEnabled);
            const autoSyncEnabled = asBool(parsed.autoSync);

            if (!systemEnabled || !autoSyncEnabled) return;

            const status = await getCoalescedHorizonStatus();
            if (status.installed && status.linked && !status.offline) {
                ipcInvoke("call-horizon", ["--check"]).catch(() => {});
            }
        } catch (e) {
            console.error("[Cloud] Erreur démarrage:", e);
        }
    };

    _checkHorizonUpdateAtStartup = async () => {
        if (store.globalSettings.offlineMode || !store.isTrulyOnline) {
            store.horizonActive = false;
            return;
        }
        try {
            const [status, settingsRes] = await Promise.all([
                getCoalescedHorizonStatus(),
                getCoalescedHorizonSettings(),
            ]);
            const isInstalled = Boolean(status?.installed);
            const systemEnabled = settingsRes.exists
                ? asBool(settingsRes.data.systemEnabled)
                : false;
            store.horizonActive = isInstalled && !status.offline && systemEnabled;
            const isWin = getBootInfo().platform === "win32";
            console.log(
                `[Horizon] Détection OK : Installé=${isInstalled}, Activé=${systemEnabled}, OS=${isWin ? "Windows" : "Linux/Mac"}`
            );

            if (!status.installed || status.offline || !status.needsUpdate) return;
            const horizonBadge = document.getElementById("horizon-update-badge");
            if (horizonBadge) horizonBadge.style.display = "block";
            const tabBadge = document.getElementById("horizon-tab-badge");
            if (tabBadge) tabBadge.style.display = "block";
            const msg = t(
                "horizon_update_toast",
                "Gens Horizon a une mise à jour disponible ({version}). Ouvrez les Paramètres → Horizon pour l'installer.",
            ).replace("{version}", status.latestVersion || "");
            showToast(msg, "info");
        } catch (e) {
            const message =
                e && typeof e === "object" && "message" in e
                    ? (e as { message?: string }).message
                    : String(e);
            console.log("[Horizon] Vérification MAJ démarrage échouée :", message);
        }
    };
}
