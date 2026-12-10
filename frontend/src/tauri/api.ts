import { bytesToBase64, tauriInvoke } from "./core";

function fireAndForget(label: string, p: Promise<unknown>): void {
    p.catch((err) => {
        console.warn(`[tauri/api] ${label} failed:`, err);
    });
}

export const horizonApi = {
    getSettings: () => tauriInvoke<any>("cmd_get_horizon_settings"),
    saveSettings: (settings: Record<string, unknown>) =>
        tauriInvoke<any>("cmd_save_horizon_settings", { settings }),
    checkStatus: (forceBypassCache = false) =>
        tauriInvoke<any>("cmd_check_horizon_status", { forceBypassCache }),
    call: (args: string | string[]) => tauriInvoke<any>("cmd_call_horizon", { args }),
    install: () => tauriInvoke<any>("cmd_install_horizon"),
    disconnect: (provider?: string | null) =>
        tauriInvoke<any>("cmd_horizon_disconnect", { provider: provider ?? null }),
    setE2eKey: (passphrase: string) =>
        tauriInvoke<any>("cmd_horizon_set_e2e_key", { passphrase }),
    getE2eKey: () => tauriInvoke<any>("cmd_horizon_get_e2e_key"),
    renameInstance: (oldSafeName: string, newSafeName: string) =>
        tauriInvoke<any>("cmd_rename_horizon_instance", { oldSafeName, newSafeName }),
    readJson: (category: string, file: string) =>
        tauriInvoke<any>("cmd_read_horizon_json", { category, file }),
    writeJson: (category: string, file: string, data: unknown) =>
        tauriInvoke<any>("cmd_write_horizon_json", { category, file, data }),
};

export const gameApi = {
    launch: (data: unknown) => tauriInvoke<any>("cmd_launch_game", { data }),
    getStillRunning: () => tauriInvoke<string[]>("cmd_get_still_running"),
    forceStop: (instanceId: string) =>
        tauriInvoke<any>("cmd_force_stop_game", { instanceId }),
    verifyRepairInstance: (instanceDir: string, version: string) =>
        tauriInvoke<any>("cmd_verify_repair_instance", { instanceDir, version }),
    analyzeCrash: (instDir: string, uiLogs?: string | null, exitCode?: number | null) =>
        tauriInvoke<any>("cmd_analyze_crash", { instDir, uiLogs: uiLogs ?? null, exitCode: exitCode ?? null }),
    autoBackup: (instDir: string, limit = 5) =>
        tauriInvoke<any>("cmd_auto_backup_instance", { instDir, limit }),
    collectCrashLogs: (instDir: string) =>
        tauriInvoke<any>("cmd_collect_crash_logs", { instDir }),
    pingServer: (ip: string) => tauriInvoke<any>("cmd_ping_server", { ip }),
    getMojangVersions: (refresh = false, offline?: boolean | null) =>
        tauriInvoke<any>("cmd_get_mojang_versions", { refresh, offline: offline ?? null }),
    ensureLoaderProfile: (opts: {
        instanceDir: string;
        loader: string;
        mcVersion: string;
        loaderVersion?: string | null;
        offline?: boolean | null;
    }) =>
        tauriInvoke<any>("cmd_ensure_loader_profile", {
            instanceDir: opts.instanceDir,
            loader: opts.loader,
            mcVersion: opts.mcVersion,
            loaderVersion: opts.loaderVersion ?? null,
            offline: opts.offline ?? null,
        }),
    prepareForgeInstaller: (opts: {
        instanceDir: string;
        loader: string;
        mcVersion: string;
        loaderVersion: string;
        offline?: boolean | null;
    }) =>
        tauriInvoke<any>("cmd_prepare_forge_installer", {
            instanceDir: opts.instanceDir,
            loader: opts.loader,
            mcVersion: opts.mcVersion,
            loaderVersion: opts.loaderVersion,
            offline: opts.offline ?? null,
        }),
    runForgeInstaller: (opts: { javaPath: string; installerPath: string; rootPath: string }) =>
        tauriInvoke<any>("cmd_run_forge_installer", opts),
    fetchForgeVersions: (mcVersion: string) =>
        tauriInvoke<any>("cmd_fetch_forge_versions", { mcVersion }),
    hasInstanceLibraries: (instanceDir: string) =>
        tauriInvoke<boolean>("cmd_has_instance_libraries", { instanceDir }),
};

export const instanceApi = {
    inspectFolder: (instanceDir: string) =>
        tauriInvoke<any>("cmd_inspect_instance_folder", { instanceDir }),
    findIcon: (instanceDir: string) =>
        tauriInvoke<any>("cmd_find_instance_icon", { instanceDir }),
    cleanIcons: (instanceDir: string, exceptExt?: string | null) =>
        tauriInvoke<any>("cmd_clean_instance_icons", { instanceDir, exceptExt: exceptExt ?? null }),
    duplicateFolder: (srcPath: string, destPath: string) =>
        tauriInvoke<any>("cmd_duplicate_instance_folder", { srcPath, destPath }),
    injectDefaultFiles: (instanceDir: string, overwrite: boolean, includeServers: boolean) =>
        tauriInvoke<any>("cmd_inject_default_instance_files", { instanceDir, overwrite, includeServers }),
    setDefaultProfile: (kind: string, instanceDir: string | null) =>
        tauriInvoke<any>("cmd_set_default_instance_profile", { kind, instanceDir }),
    detectLoaderFromFolder: (instDir: string) =>
        tauriInvoke<any>("cmd_detect_loader_from_folder", { instDir }),
    copyFilteredOverrides: (srcDir: string, destDir: string, blockedNames: string[]) =>
        tauriInvoke<any>("cmd_copy_filtered_overrides", { srcDir, destDir, blockedNames }),
    syncServersDat: (instanceDir: string, servers: string[], replace?: boolean | null) =>
        tauriInvoke<any>("cmd_sync_servers_dat", { instanceDir, servers, replace: replace ?? null }),
    readServersDatIps: (instanceDir: string) =>
        tauriInvoke<any>("cmd_read_servers_dat_ips", { instanceDir }),
    listContent: (instanceDir: string, subdir: string, extensions: string[]) =>
        tauriInvoke<any>("cmd_list_instance_content", { instanceDir, subdir, extensions }),
    toggleContent: (instanceDir: string, subdir: string, fileName: string, enabled: boolean) =>
        tauriInvoke<any>("cmd_toggle_instance_content", { instanceDir, subdir, fileName, enabled }),
    deleteContent: (instanceDir: string, subdir: string, fileName: string) =>
        tauriInvoke<any>("cmd_delete_instance_content", { instanceDir, subdir, fileName }),
    listWorlds: (instanceDir: string) =>
        tauriInvoke<any>("cmd_list_instance_worlds", { instanceDir }),
};

export const authApi = {
    loginMicrosoft: () => tauriInvoke<any>("cmd_login_microsoft"),
    cancelLoginMicrosoft: () => fireAndForget("cancelLoginMicrosoft", tauriInvoke("cmd_cancel_login_microsoft")),
    refreshMicrosoft: (refreshToken: string) =>
        tauriInvoke<any>("cmd_refresh_microsoft", { refreshToken }),
    deleteMsaCache: (accountId: string) =>
        tauriInvoke<any>("cmd_delete_msa_cache", { accountId }),
    fetchMojangProfile: (opts: unknown) =>
        tauriInvoke<any>("cmd_fetch_mojang_profile", { opts }),
    fetchMojangRawSkin: (opts: unknown) =>
        tauriInvoke<any>("cmd_fetch_mojang_raw_skin", { opts }),
    loadSkinCaches: () => tauriInvoke<any>("cmd_load_skin_caches"),
    uploadMojangSkin: (opts: unknown) => {
        const o = opts as Record<string, unknown> | null;
        const payload =
            o && typeof o === "object" && (o.skinData instanceof Uint8Array || o.skinData instanceof ArrayBuffer)
                ? {
                      ...o,
                      skinData: bytesToBase64(o.skinData instanceof Uint8Array ? o.skinData : new Uint8Array(o.skinData)),
                  }
                : (opts ?? null);
        return tauriInvoke<any>("cmd_upload_mojang_skin", { opts: payload });
    },
};

export const javaApi = {
    check: (javaPath: string) => tauriInvoke<any>("cmd_check_java", { javaPath }),
    scan: (opts?: unknown) => tauriInvoke<any>("cmd_scan_java_versions", { opts: opts ?? null }),
    installAdoptium: (opts: unknown) =>
        tauriInvoke<any>("cmd_install_adoptium_java", { opts }),
    delete: (opts: unknown) => tauriInvoke<any>("cmd_delete_java", { opts }),
    findManaged: (major: number) =>
        tauriInvoke<any>("cmd_find_managed_java", { major }),
    getManagedStatus: (versions: number[] = [25, 21, 17, 8]) =>
        tauriInvoke<any>("cmd_get_managed_java_status", { versions }),
    detectRequiredVersion: (instanceDir: string, mcVersion: string, offline?: boolean | null) =>
        tauriInvoke<any>("cmd_detect_required_java_version", {
            instanceDir,
            mcVersion,
            offline: offline ?? null,
        }),
};

export const modApi = {
    searchModrinth: (url: string) => tauriInvoke<any>("cmd_search_modrinth", { url }),
    checkModUpdates: (modsDir: string, loaders: string[], gameVersion: string, versionTypes: string[]) =>
        tauriInvoke<any>("cmd_check_mod_updates", { modsDir, loaders, gameVersion, versionTypes }),
    fetchCurseforge: (opts: unknown) =>
        tauriInvoke<any>("cmd_fetch_curseforge", { opts }),
    downloadFileStream: (opts: unknown) =>
        tauriInvoke<any>("cmd_download_file_stream", { opts }),
    downloadMrpackFiles: (opts: {
        instDir: string;
        files: unknown[];
        blockedRoots: unknown[];
        progressId?: string | null;
    }) =>
        tauriInvoke<any>("cmd_download_mrpack_files", {
            instDir: opts.instDir,
            files: opts.files,
            blockedRoots: opts.blockedRoots,
            progressId: opts.progressId ?? null,
        }),
    downloadCurseforgeFiles: (opts: {
        instDir: string;
        files: unknown[];
        apiKey: string;
        mcVersion: string;
        loaderType: string;
        progressId?: string | null;
    }) =>
        tauriInvoke<any>("cmd_download_curseforge_files", {
            instDir: opts.instDir,
            files: opts.files,
            apiKey: opts.apiKey,
            mcVersion: opts.mcVersion,
            loaderType: opts.loaderType,
            progressId: opts.progressId ?? null,
        }),
};

export const archiveApi = {
    extractZip: (zipPath: string, destDir: string) =>
        tauriInvoke<any>("cmd_extract_zip", { zipPath, destDir }),
    compressFolder: (src: string, dest: string, exclude: string[] = []) =>
        tauriInvoke<any>("cmd_compress_folder", { src, dest, exclude }),
    readZipText: (zipPath: string, entryNames: string[]) =>
        tauriInvoke<any>("cmd_read_zip_text", { zipPath, entryNames }),
    readZipTextBatch: (items: unknown[], entryNames: string[]) =>
        tauriInvoke<any>("cmd_read_zip_text_batch", { items, entryNames }),
};

export const updaterApi = {
    checkForUpdates: () => tauriInvoke<any>("cmd_check_for_updates"),
    setAutoDownload: (enabled: boolean) =>
        fireAndForget("setAutoDownload", tauriInvoke("cmd_set_auto_download", { enabled })),
    downloadUpdate: () => fireAndForget("downloadUpdate", tauriInvoke("cmd_download_update")),
    confirmUpdate: () => fireAndForget("confirmUpdate", tauriInvoke("cmd_confirm_update")),
    restartApp: () => fireAndForget("restartApp", tauriInvoke("cmd_restart_app")),
    doDebUpdate: () => tauriInvoke<any>("cmd_do_deb_update"),
};

export const appApi = {
    showWindow: () => fireAndForget("showWindow", tauriInvoke("cmd_show_window")),
    hideWindow: () => fireAndForget("hideWindow", tauriInvoke("cmd_hide_window")),
    minimizeWindow: () => fireAndForget("minimizeWindow", tauriInvoke("cmd_minimize_window")),
    restoreMainWindow: () => fireAndForget("restoreMainWindow", tauriInvoke("cmd_restore_main_window")),
    overlayReady: () => fireAndForget("overlayReady", tauriInvoke("cmd_overlay_ready")),
    relaunchApp: () => fireAndForget("relaunchApp", tauriInvoke("cmd_relaunch_app")),
    quitApp: () => fireAndForget("quitApp", tauriInvoke("cmd_quit_app")),
    setOfflineMode: (offline: boolean) =>
        fireAndForget("setOfflineMode", tauriInvoke("cmd_set_offline_mode", { offline })),
    setTaskbarProgress: (progress: number) =>
        fireAndForget("setTaskbarProgress", tauriInvoke("cmd_set_taskbar_progress", { progress })),
    updateJumpList: (data: unknown) =>
        fireAndForget("updateJumpList", tauriInvoke("cmd_update_jump_list", { data })),
    updateDiscord: (data: unknown) =>
        fireAndForget("updateDiscord", tauriInvoke("cmd_update_discord", { data })),
    reconnectDiscord: () => tauriInvoke<any>("cmd_reconnect_discord"),
    exportDiagnostic: (opts?: unknown) =>
        tauriInvoke<any>("cmd_export_diagnostic", { opts: opts ?? null }),
    getFolderSize: (path: string) => tauriInvoke<any>("cmd_get_folder_size", { path }),
    checkShortcutExists: (safeName: string) =>
        tauriInvoke<boolean>("cmd_check_shortcut_exists", { safeName }),
    createDesktopShortcut: (instanceName: string, iconPath?: string | null) =>
        tauriInvoke<any>("cmd_create_desktop_shortcut", { instanceName, iconPath: iconPath ?? null }),
    deleteDesktopShortcut: (instanceName: string) =>
        tauriInvoke<any>("cmd_delete_desktop_shortcut", { instanceName }),
};
