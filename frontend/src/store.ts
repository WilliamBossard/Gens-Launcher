import { getBootInfo, pathUtils } from "./tauri/client";
import type { HorizonCloudRichItem, MinecraftAccount, MinecraftInstance } from "./types/models";

const dataDir = pathUtils.join(getBootInfo().appData, "GensLauncher");

export const store = {
    dataDir: dataDir,
    instancesRoot: pathUtils.join(dataDir, "instances"),
    langDir: pathUtils.join(dataDir, "lang"),
    logsDir: pathUtils.join(dataDir, "logs"),
    instanceFile: pathUtils.join(dataDir, "instances.json"),
    accountFile: pathUtils.join(dataDir, "accounts.json"),
    settingsFile: pathUtils.join(dataDir, "settings.json"),
    cfApiKeyFile: pathUtils.join(dataDir, "cf_api_key.enc"),
    allInstances: [] as MinecraftInstance[],
    allAccounts: [] as MinecraftAccount[],
    rawVersions: [] as any[],
    globalSettings: {
        defaultRam: 4096,
        unlockedAchievements: [] as string[],
        defaultJavaPath: "",
        cfApiKey: "",
        serverIp: "",
        language: null as string | null,
        theme: { accent: "#007acc", bg: "", dim: 0.5, blur: 5, panelOpacity: 0.6 },
        launcherVisibility: "keep",
        newsCollapsed: false,
        enableNewsBanner: true,
        disableRPC: false,
        offlineMode: false,
        fastSizeOnly: false,
        multiInstance: false,
        autoDownloadUpdates: false,
        totalInstancesCreated: 0,
        collapsedGroups: {} as Record<string, boolean>,
        groupOrder: [] as string[],
        disableAnimations: false,
        disableTransparency: false,
        defaultOptionsInstance: null as string | null,
        defaultServersInstance: null as string | null,
    },
    currentLangObj: {} as Record<string, string>,
    selectedInstanceIdx: null as number | null,
    selectedInstanceId: null as string | null,
    selectedAccountIdx: null as number | null,
    selectedAccountId: null as string | null,
    uiSelectedAccRow: null as any,
    isGameRunning: false,
    activeInstances: new Set<string>(),
    busyInstances: new Set<string>(),
    sessionStartTime: 0,
    maxSafeRam: 4096,
    pendingIconPath: null as string | null,
    primaryRpcInstance: null as string | null,
    pendingLauncherUpdate: null as any,
    horizonActive: false,
    cloudTarget: null as string | null,
    cloudTargetSlug: null as string | null,
    _diskSizeCache: null as { value: string; ts: number } | null,
    isTrulyOnline: true,
    _isAutoLaunch: false,
    _isAppImage: false,
    _isStorageLoaded: false,
    _isManualHorizon: false,
    _isInternalDrag: false,
    _msLoginSessionActive: false,
    _currentCrashLog: null as string | null,
    _gameLogFiles: {} as Record<string, string>,
    _lastCloudGridHtml: "",
    _lastQuotaHtml: "",
    _cloudInstances: [] as string[],
    _cloudRichData: [] as HorizonCloudRichItem[],
    _pendingAutoLaunch: null as string | null,
    _serverStatusInterval: null as ReturnType<typeof setInterval> | null,
    lastLoadedSkinUrl: null as string | null,
    ctxTargetIdx: null as number | null,
    activeModal: null as string | null,
    _pendingQuickPlay: null as { type: string; identifier: string; path?: string } | null,
    defaultIcons: {
        vanilla:
            "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 8 8'%3E%3Crect width='8' height='8' fill='%2317B139'/%3E%3Crect x='1' y='2' width='2' height='2' fill='%23000'/%3E%3Crect x='5' y='2' width='2' height='2' fill='%23000'/%3E%3Crect x='3' y='4' width='2' height='3' fill='%23000'/%3E%3C/svg%3E",
        forge:
            "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' fill='%232b2b2b'/%3E%3Cpath d='M3 4h10v3H3zM6 7h4v2H6zM4 9h8v2H4zM2 11h12v3H2z' fill='%238c8c8c'/%3E%3C/svg%3E",
        fabric:
            "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' fill='%23e2d4b7'/%3E%3Cpath d='M0 4h16v2H0zM0 10h16v2H0zM4 0h2v16H4zM10 0h2v16H10z' fill='%23c8b593'/%3E%3C/svg%3E",
        quilt:
            "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' fill='%237c3aed'/%3E%3Crect x='0' y='0' width='8' height='8' fill='%239f67f5'/%3E%3Crect x='8' y='8' width='8' height='8' fill='%239f67f5'/%3E%3Crect x='3' y='3' width='2' height='2' fill='%23fff'/%3E%3Crect x='11' y='11' width='2' height='2' fill='%23fff'/%3E%3C/svg%3E",
        neoforge:
            "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Crect width='16' height='16' fill='%23f48a21'/%3E%3Cpath d='M3 4h10v3H3zM6 7h4v2H6zM4 9h8v2H4zM2 11h12v3H2z' fill='%23ffffff'/%3E%3C/svg%3E",
    } as Record<string, string> & {
        vanilla: string;
        forge: string;
        fabric: string;
        quilt: string;
        neoforge: string;
    },
};
