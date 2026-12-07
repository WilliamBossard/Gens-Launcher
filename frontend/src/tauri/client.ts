import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { InvokeChannel, ReceiveChannel, SendChannel, Unsubscribe } from "../types/ipc";

export interface BootInfo {
    appData: string;
    platform: string;
    arch: string;
    version: string;
    homedir: string;
    username: string;
    hostname: string;
    tempdir: string;
    totalmem: number;
    freemem: number;
    cpuCount: number;
    isAutoLaunch: boolean;
    isAppImage: boolean;
}

export function getBootInfo(): BootInfo {
    const boot = (window as unknown as { __GENS_BOOT__?: Partial<BootInfo> }).__GENS_BOOT__;
    const ua = typeof navigator !== "undefined" ? navigator.userAgent : "";
    const fallbackPlatform = ua.includes("Windows") ? "win32" : ua.includes("Mac") ? "darwin" : "linux";
    return {
        appData: boot?.appData ?? "",
        platform: boot?.platform ?? fallbackPlatform,
        arch: boot?.arch ?? "x64",
        version: boot?.version ?? "2.0.0",
        homedir: boot?.homedir ?? "",
        username: boot?.username ?? "user",
        hostname: boot?.hostname ?? "localhost",
        tempdir: boot?.tempdir ?? "",
        totalmem: boot?.totalmem ?? 8 * 1024 * 1024 * 1024,
        freemem: boot?.freemem ?? 4 * 1024 * 1024 * 1024,
        cpuCount: boot?.cpuCount ?? (typeof navigator !== "undefined" && navigator.hardwareConcurrency ? navigator.hardwareConcurrency : 1),
        isAutoLaunch: Boolean(boot?.isAutoLaunch),
        isAppImage: Boolean(boot?.isAppImage),
    };
}

export async function tauriInvoke<T = unknown>(cmd: string, args?: Record<string, unknown>): Promise<T> {
    return invoke<T>(cmd, args);
}

export function tauriListen<T = unknown>(event: string, handler: (payload: T) => void): Unsubscribe {
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    listen<T>(event, (ev) => {
        if (!cancelled) handler(ev.payload);
    })
        .then((fn) => {
            if (cancelled) {
                try {
                    fn();
                } catch (_) {}
            } else {
                unlisten = fn;
                if (event === "trigger-auto-launch") {
                    tauriInvoke("cmd_consume_pending_auto_launch")
                        .then((pending) => {
                            if (!cancelled && typeof pending === "string" && pending.length > 0) {
                                handler(pending as unknown as T);
                            }
                        })
                        .catch(() => {});
                }
            }
        })
        .catch(() => {});
    return () => {
        cancelled = true;
        if (unlisten) {
            try {
                unlisten();
            } catch (_) {}
            unlisten = null;
        }
    };
}

export const VALID_SEND_CHANNELS = new Set<string>([
    "set-auto-download",
    "set-offline-mode",
    "download-update",
    "hide-window",
    "minimize-window",
    "show-window",
    "restore-main-window",
    "restart_app",
    "relaunch-app",
    "update-jump-list",
    "launch-game",
    "update-discord",
    "cancel-login-microsoft",
    "set-taskbar-progress",
    "overlay-ready",
    "quit-app",
    "confirm-update",
]);

export const VALID_INVOKE_CHANNELS = new Set<string>([
    "ping-server",
    "login-microsoft",
    "refresh-microsoft",
    "get-horizon-settings",
    "save-horizon-settings",
    "check-horizon-status",
    "call-horizon",
    "install-horizon",
    "horizon:disconnect",
    "horizon:set-e2e-key",
    "horizon:get-e2e-key",
    "check-java",
    "scan-java-versions",
    "java:install-adoptium",
    "java:delete",
    "fetch-curseforge",
    "fetch-mojang-profile",
    "fetch-mojang-raw-skin",
    "extract-tar",
    "get-still-running",
    "force-stop-game",
    "check-for-updates",
    "check-shortcut-exists",
    "delete-desktop-shortcut",
    "create-desktop-shortcut",
    "compress-folder",
    "read-zip-text",
    "read-zip-text-batch",
    "extract-zip",
    "search-modrinth",
    "check-mod-updates",
    "upload-mojang-skin",
    "reconnect-discord",
    "download-file-stream",
    "download-mrpack-files",
    "download-curseforge-files",
    "copy-image-to-sandbox",
    "copy-file-to-sandbox",
    "delete-msa-cache",
    "hash-file",
    "check-internet",
    "do-deb-update",
    "run-forge-installer",
    "duplicate-instance-folder",
    "get-folder-size",
    "fs:readFile",
    "fs:readTail",
    "fs:writeFile",
    "fs:readdir",
    "fs:stat",
    "fs:mkdir",
    "fs:rm",
    "fs:unlink",
    "fs:rename",
    "fs:cp",
    "fs:copyFile",
    "fs:chmod",
    "fs:appendFile",
    "fs:access",
    "fs:exists",
    "system:open-external",
    "system:open-path",
    "system:show-item-in-folder",
    "system:clipboard-write-text",
    "system:get-mem-info",
    "system:export-diagnostic",
    "hash-buffer",
    "nbt:parse",
    "nbt:write",
    "auto-backup-instance",
    "collect-crash-logs",
    "bootstrap-storage",
    "verify-repair-instance",
    "analyze-crash",
    "detect-required-java-version",
    "sync-servers-dat",
    "ensure-loader-profile",
    "prepare-forge-installer",
    "find-managed-java",
    "detect-loader-from-folder",
    "copy-filtered-overrides",
    "inject-default-instance-files",
    "rename-horizon-instance",
    "has-instance-libraries",
    "get-managed-java-status",
    "set-default-instance-profile",
    "read-horizon-json",
    "load-skin-caches",
    "write-horizon-json",
    "get-mojang-versions",
    "inspect-instance-folder",
    "find-instance-icon",
    "clean-instance-icons",
    "read-servers-dat-ips",
    "list-instance-content",
    "toggle-instance-content",
    "delete-instance-content",
    "list-instance-worlds",
]);

export const VALID_RECEIVE_CHANNELS = new Set<string>([
    "trigger-auto-launch",
    "update-msg",
    "update-available-prompt",
    "update-progress",
    "update-downloaded",
    "microsoft-device-code",
    "mc-progress",
    "mc-data",
    "mc-started",
    "mc-close",
    "horizon-status",
    "zip-progress",
    "launch-game-rejected",
    "horizon-install-progress",
    "download-progress",
    "repair-progress",
]);

function bytesToBase64(u8: Uint8Array): string {
    const CHUNK = 0x8000;
    const parts: string[] = [];
    for (let i = 0; i < u8.length; i += CHUNK) {
        parts.push(String.fromCharCode.apply(null, u8.subarray(i, i + CHUNK) as unknown as number[]));
    }
    return btoa(parts.join(""));
}

function base64ToBytes(b64: string): Uint8Array {
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
}

const TYPED_COMMANDS: Record<string, (arg: any) => Promise<any>> = {
    "ping-server": (ip) => tauriInvoke("cmd_ping_server", { ip: String(ip || "") }),
    "hash-file": (p) => tauriInvoke("cmd_hash_file", { filePath: String(p?.filePath || ""), algo: p?.algo || null }),
    "hash-buffer": (p) =>
        tauriInvoke("cmd_hash_buffer", {
            algo: p?.algo || null,
            bufferB64: typeof p?.bufferB64 === "string" ? p.bufferB64 : null,
            buffer: Array.isArray(p?.buffer) ? p.buffer : null,
        }),
    "nbt:parse": (d) =>
        tauriInvoke("cmd_nbt_parse", {
            dataB64: typeof d === "string" ? d : null,
            data: Array.isArray(d) ? d : null,
        }),
    "nbt:write": (root) => tauriInvoke("cmd_nbt_write", { root: root ?? null }),
    "reconnect-discord": () => tauriInvoke("cmd_reconnect_discord"),
    "download-file-stream": (opts) => tauriInvoke("cmd_download_file_stream", { opts: opts ?? null }),
    "download-mrpack-files": (opts) =>
        tauriInvoke("cmd_download_mrpack_files", {
            instDir: String(opts?.instDir || ""),
            files: Array.isArray(opts?.files) ? opts.files : [],
            blockedRoots: Array.isArray(opts?.blockedRoots) ? opts.blockedRoots : [],
            progressId: opts?.progressId ? String(opts.progressId) : null,
        }),
    "download-curseforge-files": (opts) =>
        tauriInvoke("cmd_download_curseforge_files", {
            instDir: String(opts?.instDir || ""),
            files: Array.isArray(opts?.files) ? opts.files : [],
            apiKey: String(opts?.apiKey || ""),
            mcVersion: String(opts?.mcVersion || ""),
            loaderType: String(opts?.loaderType || ""),
            progressId: opts?.progressId ? String(opts.progressId) : null,
        }),
    "search-modrinth": (url) => tauriInvoke("cmd_search_modrinth", { url: String(url || "") }),
    "check-mod-updates": (opts) =>
        tauriInvoke("cmd_check_mod_updates", {
            modsDir: String(opts?.modsDir || ""),
            loaders: Array.isArray(opts?.loaders) ? opts.loaders : [],
            gameVersion: String(opts?.gameVersion || ""),
            versionTypes: Array.isArray(opts?.versionTypes) ? opts.versionTypes : [],
        }),
    "fetch-curseforge": (opts) => tauriInvoke("cmd_fetch_curseforge", { opts: opts ?? null }),
    "fetch-mojang-raw-skin": (opts) => tauriInvoke("cmd_fetch_mojang_raw_skin", { opts: opts ?? null }),
    "fetch-mojang-profile": (opts) => tauriInvoke("cmd_fetch_mojang_profile", { opts: opts ?? null }),
    "upload-mojang-skin": (opts) =>
        tauriInvoke("cmd_upload_mojang_skin", {
            opts:
                opts && typeof opts === "object" && (opts.skinData instanceof Uint8Array || opts.skinData instanceof ArrayBuffer)
                    ? {
                          ...opts,
                          skinData: bytesToBase64(opts.skinData instanceof Uint8Array ? opts.skinData : new Uint8Array(opts.skinData)),
                      }
                    : (opts ?? null),
        }),
    "login-microsoft": () => tauriInvoke("cmd_login_microsoft"),
    "refresh-microsoft": (rt) => tauriInvoke("cmd_refresh_microsoft", { refreshToken: String(rt || "") }),
    "delete-msa-cache": (id) => tauriInvoke("cmd_delete_msa_cache", { accountId: String(id || "") }),
    "check-internet": () => tauriInvoke("cmd_check_internet"),
    "check-for-updates": () => tauriInvoke("cmd_check_for_updates"),
    "java:install-adoptium": (opts) => tauriInvoke("cmd_install_adoptium_java", { opts: opts ?? null }),
    "java:delete": (opts) => tauriInvoke("cmd_delete_java", { opts: opts ?? null }),
    "install-horizon": () => tauriInvoke("cmd_install_horizon"),
    "system:export-diagnostic": (opts) => tauriInvoke("cmd_export_diagnostic", { opts: opts ?? null }),
    "extract-zip": (p) => tauriInvoke("cmd_extract_zip", { zipPath: String(p?.zipPath || ""), destDir: String(p?.destDir || "") }),
    "extract-tar": (p) => tauriInvoke("cmd_extract_tar", { archivePath: String(p?.archivePath || ""), destDir: String(p?.destDir || "") }),
    "compress-folder": (p) =>
        tauriInvoke("cmd_compress_folder", {
            src: String(p?.src || ""),
            dest: String(p?.dest || ""),
            exclude: Array.isArray(p?.exclude) ? p.exclude : [],
        }),
    "read-zip-text": (p) =>
        tauriInvoke("cmd_read_zip_text", {
            zipPath: String(p?.zipPath || ""),
            entryNames: Array.isArray(p?.entryNames) ? p.entryNames : [],
        }),
    "read-zip-text-batch": (p) =>
        tauriInvoke("cmd_read_zip_text_batch", {
            items: Array.isArray(p?.items) ? p.items : [],
            entryNames: Array.isArray(p?.entryNames) ? p.entryNames : [],
        }),
    "check-java": (jp) => tauriInvoke("cmd_check_java", { javaPath: String(jp || "") }),
    "scan-java-versions": (opts) => tauriInvoke("cmd_scan_java_versions", { opts: opts ?? null }),
    "run-forge-installer": (p) =>
        tauriInvoke("cmd_run_forge_installer", {
            javaPath: String(p?.javaPath || "java"),
            installerPath: String(p?.installerPath || ""),
            rootPath: String(p?.rootPath || ""),
        }),
    "get-still-running": () => tauriInvoke("cmd_get_still_running"),
    "force-stop-game": (id) => tauriInvoke("cmd_force_stop_game", { instanceId: String(id || "") }),
    "get-horizon-settings": () => tauriInvoke("cmd_get_horizon_settings"),
    "save-horizon-settings": (s) => tauriInvoke("cmd_save_horizon_settings", { settings: s ?? {} }),
    "check-horizon-status": (forceBypassCache) =>
        tauriInvoke("cmd_check_horizon_status", { forceBypassCache: Boolean(forceBypassCache) }),
    "call-horizon": (args) => tauriInvoke("cmd_call_horizon", { args: args ?? null }),
    "horizon:set-e2e-key": (p) =>
        tauriInvoke("cmd_horizon_set_e2e_key", { passphrase: typeof p === "string" ? p : String(p?.passphrase ?? p?.key ?? "") }),
    "horizon:get-e2e-key": () => tauriInvoke("cmd_horizon_get_e2e_key"),
    "horizon:disconnect": (p) =>
        tauriInvoke("cmd_horizon_disconnect", { provider: typeof p === "string" ? p : (p?.provider ?? null) }),
    "system:get-mem-info": () => tauriInvoke("cmd_get_mem_info"),
    "system:open-external": (url) => tauriInvoke("cmd_open_external", { url: String(url || "") }),
    "system:open-path": (path) => tauriInvoke("cmd_open_path", { path: String(path || "") }),
    "system:show-item-in-folder": (path) => tauriInvoke("cmd_show_item_in_folder", { path: String(path || "") }),
    "system:clipboard-write-text": (text) => tauriInvoke("cmd_write_clipboard", { text: String(text || "") }),
    "get-folder-size": (path) => tauriInvoke("cmd_get_folder_size", { path: String(path || "") }),
    "duplicate-instance-folder": (p) =>
        tauriInvoke("cmd_duplicate_instance_folder", { srcPath: String(p?.srcPath || ""), destPath: String(p?.destPath || "") }),
    "copy-image-to-sandbox": (p) =>
        tauriInvoke("cmd_copy_image_to_sandbox", {
            srcPath: p?.srcPath ?? null,
            bytesB64: p?.bytesB64 ?? null,
            destName: p?.destName ?? null,
            subDir: p?.subDir ?? null,
        }),
    "copy-file-to-sandbox": (p) =>
        tauriInvoke("cmd_copy_file_to_sandbox", {
            srcPath: p?.srcPath ?? null,
            bytesB64: p?.bytesB64 ?? null,
            destName: p?.destName ?? null,
            subDir: p?.subDir ?? null,
        }),
    "check-shortcut-exists": (p) => tauriInvoke("cmd_check_shortcut_exists", { safeName: String(p?.safeName || "") }),
    "create-desktop-shortcut": (p) =>
        tauriInvoke("cmd_create_desktop_shortcut", { instanceName: String(p?.instanceName || ""), iconPath: p?.iconPath ?? null }),
    "delete-desktop-shortcut": (p) => tauriInvoke("cmd_delete_desktop_shortcut", { instanceName: String(p?.instanceName || "") }),
    "do-deb-update": () => tauriInvoke("cmd_do_deb_update"),
    "auto-backup-instance": (p) =>
        tauriInvoke("cmd_auto_backup_instance", { instDir: String(p?.instDir || ""), limit: typeof p?.limit === "number" ? p.limit : 5 }),
    "collect-crash-logs": (p) => tauriInvoke("cmd_collect_crash_logs", { instDir: String(p?.instDir || "") }),
    "bootstrap-storage": () => tauriInvoke("cmd_bootstrap_storage"),
    "verify-repair-instance": (p) =>
        tauriInvoke("cmd_verify_repair_instance", { instanceDir: String(p?.instanceDir || ""), version: String(p?.version || "") }),
    "analyze-crash": (p) =>
        tauriInvoke("cmd_analyze_crash", {
            instDir: String(p?.instDir || ""),
            uiLogs: p?.uiLogs ?? null,
            exitCode: typeof p?.exitCode === "number" ? p.exitCode : null,
        }),
    "detect-required-java-version": (p) =>
        tauriInvoke("cmd_detect_required_java_version", {
            instanceDir: String(p?.instanceDir || ""),
            mcVersion: String(p?.mcVersion || ""),
            offline: typeof p?.offline === "boolean" ? p.offline : null,
        }),
    "sync-servers-dat": (p) =>
        tauriInvoke("cmd_sync_servers_dat", {
            instanceDir: String(p?.instanceDir || ""),
            servers: Array.isArray(p?.servers) ? p.servers.map(String) : [],
            replace: typeof p?.replace === "boolean" ? p.replace : null,
        }),
    "ensure-loader-profile": (p) =>
        tauriInvoke("cmd_ensure_loader_profile", {
            instanceDir: String(p?.instanceDir || ""),
            loader: String(p?.loader || ""),
            mcVersion: String(p?.mcVersion || ""),
            loaderVersion: p?.loaderVersion ?? null,
            offline: typeof p?.offline === "boolean" ? p.offline : null,
        }),
    "prepare-forge-installer": (p) =>
        tauriInvoke("cmd_prepare_forge_installer", {
            instanceDir: String(p?.instanceDir || ""),
            loader: String(p?.loader || ""),
            mcVersion: String(p?.mcVersion || ""),
            loaderVersion: String(p?.loaderVersion || ""),
            offline: typeof p?.offline === "boolean" ? p.offline : null,
        }),
    "find-managed-java": (p) => tauriInvoke("cmd_find_managed_java", { major: Number(p?.major || 0) }),
    "detect-loader-from-folder": (p) => tauriInvoke("cmd_detect_loader_from_folder", { instDir: String(p?.instDir || "") }),
    "copy-filtered-overrides": (p) =>
        tauriInvoke("cmd_copy_filtered_overrides", {
            srcDir: String(p?.srcDir || ""),
            destDir: String(p?.destDir || ""),
            blockedNames: Array.isArray(p?.blockedNames) ? p.blockedNames.map(String) : [],
        }),
    "inject-default-instance-files": (p) =>
        tauriInvoke("cmd_inject_default_instance_files", {
            instanceDir: String(p?.instanceDir || ""),
            overwrite: Boolean(p?.overwrite),
            includeServers: Boolean(p?.includeServers),
        }),
    "rename-horizon-instance": (p) =>
        tauriInvoke("cmd_rename_horizon_instance", {
            oldSafeName: String(p?.oldSafeName || ""),
            newSafeName: String(p?.newSafeName || ""),
        }),
    "has-instance-libraries": (p) => tauriInvoke("cmd_has_instance_libraries", { instanceDir: String(p?.instanceDir || "") }),
    "get-managed-java-status": (p) =>
        tauriInvoke("cmd_get_managed_java_status", {
            versions: Array.isArray(p?.versions) ? p.versions.map(Number) : [25, 21, 17, 8],
        }),
    "set-default-instance-profile": (p) =>
        tauriInvoke("cmd_set_default_instance_profile", { kind: String(p?.kind || ""), instanceDir: p?.instanceDir ?? null }),
    "read-horizon-json": (p) =>
        tauriInvoke("cmd_read_horizon_json", { category: String(p?.category || "root"), file: String(p?.file || "") }),
    "load-skin-caches": () => tauriInvoke("cmd_load_skin_caches"),
    "write-horizon-json": (p) =>
        tauriInvoke("cmd_write_horizon_json", {
            category: String(p?.category || "cache"),
            file: String(p?.file || ""),
            data: p?.data ?? {},
        }),
    "get-mojang-versions": (p) =>
        tauriInvoke("cmd_get_mojang_versions", {
            refresh: Boolean(p?.refresh),
            offline: typeof p?.offline === "boolean" ? p.offline : null,
        }),
    "inspect-instance-folder": (p) => tauriInvoke("cmd_inspect_instance_folder", { instanceDir: String(p?.instanceDir || "") }),
    "find-instance-icon": (p) => tauriInvoke("cmd_find_instance_icon", { instanceDir: String(p?.instanceDir || "") }),
    "clean-instance-icons": (p) =>
        tauriInvoke("cmd_clean_instance_icons", { instanceDir: String(p?.instanceDir || ""), exceptExt: p?.exceptExt ?? null }),
    "read-servers-dat-ips": (p) => tauriInvoke("cmd_read_servers_dat_ips", { instanceDir: String(p?.instanceDir || "") }),
    "list-instance-content": (p) =>
        tauriInvoke("cmd_list_instance_content", {
            instanceDir: String(p?.instanceDir || ""),
            subdir: String(p?.subdir || ""),
            extensions: Array.isArray(p?.extensions) ? p.extensions.map(String) : [],
        }),
    "toggle-instance-content": (p) =>
        tauriInvoke("cmd_toggle_instance_content", {
            instanceDir: String(p?.instanceDir || ""),
            subdir: String(p?.subdir || ""),
            fileName: String(p?.fileName || ""),
            enabled: Boolean(p?.enabled),
        }),
    "delete-instance-content": (p) =>
        tauriInvoke("cmd_delete_instance_content", {
            instanceDir: String(p?.instanceDir || ""),
            subdir: String(p?.subdir || ""),
            fileName: String(p?.fileName || ""),
        }),
    "list-instance-worlds": (p) => tauriInvoke("cmd_list_instance_worlds", { instanceDir: String(p?.instanceDir || "") }),
};

const TYPED_FS_COMMANDS: Record<string, (...args: any[]) => Promise<any>> = {
    "fs:exists": (path) => tauriInvoke("cmd_fs_exists", { path: String(path || "") }),
    "fs:readFile": (path, encoding) =>
        tauriInvoke("cmd_fs_read_file", { path: String(path || ""), encoding: encoding ?? null }),
    "fs:readTail": (path, maxBytes) =>
        tauriInvoke("cmd_fs_read_tail", {
            path: String(path || ""),
            maxBytes: typeof maxBytes === "number" ? maxBytes : null,
        }),
    "fs:writeFile": (path, data, encoding) =>
        tauriInvoke("cmd_fs_write_file", {
            path: String(path || ""),
            data: encodeFsPayload(data),
            encoding: encoding ?? null,
        }),
    "fs:appendFile": (path, data, encoding) =>
        tauriInvoke("cmd_fs_append_file", {
            path: String(path || ""),
            data: encodeFsPayload(data),
            encoding: encoding ?? null,
        }),
    "fs:readdir": (path) => tauriInvoke("cmd_fs_readdir", { path: String(path || "") }),
    "fs:stat": (path) => tauriInvoke("cmd_fs_stat", { path: String(path || "") }),
    "fs:mkdir": (path, opts) =>
        tauriInvoke("cmd_fs_mkdir", {
            path: String(path || ""),
            recursive: typeof opts?.recursive === "boolean" ? opts.recursive : null,
        }),
    "fs:rm": (path, opts) =>
        tauriInvoke("cmd_fs_rm", {
            path: String(path || ""),
            recursive: typeof opts?.recursive === "boolean" ? opts.recursive : null,
            force: typeof opts?.force === "boolean" ? opts.force : null,
        }),
    "fs:unlink": (path) => tauriInvoke("cmd_fs_unlink", { path: String(path || "") }),
    "fs:rename": (oldPath, newPath) =>
        tauriInvoke("cmd_fs_rename", { oldPath: String(oldPath || ""), newPath: String(newPath || "") }),
    "fs:copyFile": (src, dest) =>
        tauriInvoke("cmd_fs_copy_file", { src: String(src || ""), dest: String(dest || "") }),
    "fs:cp": (src, dest) => tauriInvoke("cmd_fs_cp", { src: String(src || ""), dest: String(dest || "") }),
    "fs:access": (path) => tauriInvoke("cmd_fs_access", { path: String(path || "") }),
    "fs:chmod": (path, mode) => tauriInvoke("cmd_fs_chmod", { path: String(path || ""), mode: mode ?? null }),
};

function encodeFsPayload(data: unknown): unknown {
    if (data instanceof Uint8Array) return { __bytes_b64: bytesToBase64(data) };
    if (data instanceof ArrayBuffer) return { __bytes_b64: bytesToBase64(new Uint8Array(data)) };
    return data ?? null;
}

const _uploadedFiles = new Map<string, File>();
const MAX_CACHED_UPLOAD_FILES = 64;
let _uploadSeq = 0;

async function invokeChannelRaw(channel: string, ...args: any[]): Promise<any> {
    if (Object.hasOwn(TYPED_COMMANDS, channel)) {
        return TYPED_COMMANDS[channel](args[0]);
    }
    if (Object.hasOwn(TYPED_FS_COMMANDS, channel)) {
        return TYPED_FS_COMMANDS[channel](...args);
    }
    throw new Error(`Canal non implémenté: ${channel}`);
}

async function copyMaybeUploaded(channel: string, srcPath: string, destName?: string, subDir?: string): Promise<any> {
    if (typeof srcPath === "string" && _uploadedFiles.has(srcPath)) {
        const file = _uploadedFiles.get(srcPath);
        _uploadedFiles.delete(srcPath);
        if (!file) return invokeChannelRaw(channel, { srcPath, destName, subDir });
        const buf = new Uint8Array(await file.arrayBuffer());
        return invokeChannelRaw(channel, {
            bytesB64: bytesToBase64(buf),
            destName: destName || file.name,
            subDir: subDir || "",
        });
    }
    return invokeChannelRaw(channel, { srcPath, destName, subDir });
}

const TYPED_SEND_COMMANDS: Record<string, (payload?: any) => Promise<void>> = {
    "set-auto-download": (enabled) => tauriInvoke("cmd_set_auto_download", { enabled: Boolean(enabled) }),
    "set-offline-mode": (offline) => tauriInvoke("cmd_set_offline_mode", { offline: Boolean(offline) }),
    "download-update": () => tauriInvoke("cmd_download_update"),
    "confirm-update": () => tauriInvoke("cmd_confirm_update"),
    "hide-window": () => tauriInvoke("cmd_hide_window"),
    "minimize-window": () => tauriInvoke("cmd_minimize_window"),
    "show-window": () => tauriInvoke("cmd_show_window"),
    "overlay-ready": () => tauriInvoke("cmd_overlay_ready"),
    "restore-main-window": () => tauriInvoke("cmd_restore_main_window"),
    "restart_app": () => tauriInvoke("cmd_restart_app"),
    "relaunch-app": () => tauriInvoke("cmd_relaunch_app"),
    "quit-app": () => tauriInvoke("cmd_quit_app"),
    "update-jump-list": (data) => tauriInvoke("cmd_update_jump_list", { data: data ?? null }),
    "launch-game": (data) => tauriInvoke("cmd_launch_game", { data: data ?? null }),
    "update-discord": (data) => tauriInvoke("cmd_update_discord", { data: data ?? null }),
    "cancel-login-microsoft": () => tauriInvoke("cmd_cancel_login_microsoft"),
    "set-taskbar-progress": (progress) =>
        tauriInvoke("cmd_set_taskbar_progress", { progress: typeof progress === "number" ? progress : -1.0 }),
};

export function ipcSend(channel: SendChannel | (string & {}), payload?: unknown): void {
    if (!VALID_SEND_CHANNELS.has(channel) || !Object.hasOwn(TYPED_SEND_COMMANDS, channel)) return;
    TYPED_SEND_COMMANDS[channel](payload).catch((err) => {
        console.warn(`[tauri/client] ipcSend("${channel}") failed:`, err);
    });
}

export function ipcInvoke<T = any>(channel: InvokeChannel | (string & {}), data?: any): Promise<T> {
    if (!VALID_INVOKE_CHANNELS.has(channel)) {
        return Promise.reject(new Error(`Canal non autorisé: ${channel}`));
    }
    if (
        (channel === "copy-file-to-sandbox" || channel === "copy-image-to-sandbox") &&
        data &&
        typeof data.srcPath === "string" &&
        _uploadedFiles.has(data.srcPath)
    ) {
        return copyMaybeUploaded(channel, data.srcPath, data.destName, data.subDir);
    }
    return invokeChannelRaw(channel, data);
}

export function ipcOn<T = any>(channel: ReceiveChannel | (string & {}), handler: (payload: T) => void): Unsubscribe {
    if (typeof handler !== "function" || !VALID_RECEIVE_CHANNELS.has(channel)) return () => {};
    return tauriListen<T>(channel, handler);
}

export function openExternalUrl(url: string): Promise<unknown> {
    return tauriInvoke("cmd_open_external", { url: String(url || "") });
}

export function openLocalPath(targetPath: string): Promise<unknown> {
    return tauriInvoke("cmd_open_path", { path: String(targetPath || "") });
}

function normalizeArray(parts: string[], allowAboveRoot: boolean): string[] {
    const res: string[] = [];
    for (const p of parts) {
        if (!p || p === ".") continue;
        if (p === "..") {
            if (res.length > 0 && res[res.length - 1] !== "..") res.pop();
            else if (allowAboveRoot) res.push("..");
        } else {
            res.push(p);
        }
    }
    return res;
}

export const pathUtils = {
    join(...args: string[]): string {
        const isWin = getBootInfo().platform === "win32";
        const sep = isWin ? "\\" : "/";
        const paths = args.filter((p) => typeof p === "string" && p.length > 0);
        if (!paths.length) return ".";
        let joined = paths.join(sep);
        if (isWin) joined = joined.replace(/\//g, "\\");
        if (isWin && joined.startsWith("\\\\")) {
            const rest = joined.replace(/^\\+/, "");
            const parts = normalizeArray(rest.split(/[\\/]+/), false);
            return `\\\\${parts.join("\\")}`;
        }
        const drive = isWin ? joined.match(/^([a-zA-Z]:)(.*)/) : null;
        if (drive) {
            const isDriveAbs = drive[2].startsWith("\\");
            const parts = normalizeArray(drive[2].split(/[\\/]+/), !isDriveAbs);
            return drive[1] + (isDriveAbs ? "\\" : "") + parts.join("\\");
        }
        const isAbs = isWin ? joined.startsWith("\\") : joined.startsWith("/");
        const parts = normalizeArray(joined.split(/[\\/]+/), !isAbs);
        return (isAbs ? sep : "") + parts.join(sep);
    },
    dirname(p: string): string {
        const isWin = getBootInfo().platform === "win32";
        const sep = isWin ? "\\" : "/";
        let s = isWin ? String(p || "").replace(/\//g, "\\") : String(p || "");
        if (!s) return ".";
        if (s.length > 1) s = s.replace(/[\\/]+$/, "");
        if (!s) return sep;
        const idx = s.lastIndexOf(sep);
        if (idx === -1) return ".";
        if (idx === 0) return sep;
        if (isWin && idx === 2 && /^[a-zA-Z]:\\/.test(s)) return s.slice(0, 3);
        return s.slice(0, idx);
    },
    resolve(...args: string[]): string {
        const isWin = getBootInfo().platform === "win32";
        const sep = isWin ? "\\" : "/";
        let out = "";
        for (let i = args.length - 1; i >= 0; i--) {
            const p = args[i];
            if (!p) continue;
            out = p + (out ? sep + out : "");
            if (isWin ? /^[a-zA-Z]:[\\/]/.test(p) || p.startsWith("\\\\") : p.startsWith("/")) break;
        }
        return pathUtils.join(out);
    },
    basename(p: string, ext?: string): string {
        const isWin = getBootInfo().platform === "win32";
        const sep = isWin ? "\\" : "/";
        const s = isWin ? String(p || "").replace(/\//g, "\\") : String(p || "");
        const idx = s.lastIndexOf(sep);
        let b = idx === -1 ? s : s.slice(idx + 1);
        if (ext && b.endsWith(ext) && b !== ext) b = b.slice(0, -ext.length);
        return b;
    },
    extname(p: string): string {
        const b = pathUtils.basename(p);
        const idx = b.lastIndexOf(".");
        return idx <= 0 ? "" : b.slice(idx);
    },
};

interface FsOpResult<T = unknown> {
    ok: boolean;
    data?: T;
    error?: { message?: string; code?: string };
}

export async function fsCall<T = unknown>(channel: string, ...args: unknown[]): Promise<T> {
    if (!Object.hasOwn(TYPED_FS_COMMANDS, channel)) {
        throw new Error(`Canal FS non autorisé: ${channel}`);
    }
    const res = await TYPED_FS_COMMANDS[channel](...args) as FsOpResult<T>;
    if (!res?.ok) {
        const err = new Error(res?.error?.message || "Erreur FS") as Error & { code?: string };
        if (res?.error?.code) err.code = res.error.code;
        throw err;
    }
    if (res.data && typeof res.data === "object" && typeof (res.data as unknown as { __bytes_b64?: unknown }).__bytes_b64 === "string") {
        return base64ToBytes((res.data as unknown as { __bytes_b64: string }).__bytes_b64) as unknown as T;
    }
    return res.data as T;
}

export const fsUtils = {
    async readFile(filePath: string, encoding?: string): Promise<any> {
        if (typeof filePath === "string") {
            const norm = filePath.replace(/\\/g, "/").replace(/^\.\//, "").replace(/^\/+/, "");
            if (norm.startsWith("src/locales/") && !norm.includes("..")) {
                const resp = await fetch(`./${norm}`);
                if (resp.ok) return await resp.text();
            }
        }
        return fsCall("fs:readFile", filePath, encoding);
    },
    readTail: (filePath: string, maxBytes?: number): Promise<string> => fsCall<string>("fs:readTail", filePath, maxBytes),
    readdir: (dirPath: string): Promise<string[]> => fsCall<string[]>("fs:readdir", dirPath),
    async stat(filePath: string): Promise<{
        isDirectory: boolean | (() => boolean);
        isFile: boolean | (() => boolean);
        size: number;
        mtime: Date;
        mtimeMs: number;
        birthtime: Date;
    }> {
        const s = await fsCall<any>("fs:stat", filePath);
        return {
            isDirectory: Boolean(s.isDirectory),
            isFile: Boolean(s.isFile),
            size: Number(s.size || 0),
            mtime: new Date(s.mtimeMs || s.mtime || 0),
            mtimeMs: Number(s.mtimeMs || s.mtime || 0),
            birthtime: new Date(s.birthtime || s.mtimeMs || 0),
        };
    },
    writeFile: (filePath: string, data: string | Uint8Array, encoding?: string): Promise<void> =>
        fsCall<void>("fs:writeFile", filePath, data, encoding),
    rm: (targetPath: string, opts?: { recursive?: boolean; force?: boolean }): Promise<void> =>
        fsCall<void>("fs:rm", targetPath, opts),
    cp: (
        src: string,
        dest: string,
        opts?: { recursive?: boolean; filter?: (src: string, dest: string) => boolean; [key: string]: unknown },
    ): Promise<void> => fsCall<void>("fs:cp", src, dest, opts),
    unlink: (filePath: string): Promise<void> => fsCall<void>("fs:unlink", filePath),
    chmod: (filePath: string, mode: number): Promise<void> => fsCall<void>("fs:chmod", filePath, mode),
    mkdir: (dirPath: string, opts: { recursive?: boolean } = { recursive: true }): Promise<void> =>
        fsCall<void>("fs:mkdir", dirPath, opts),
    rename: (oldPath: string, newPath: string): Promise<void> => fsCall<void>("fs:rename", oldPath, newPath),
    appendFile: (filePath: string, data: string, encoding?: string): Promise<void> =>
        fsCall<void>("fs:appendFile", filePath, data, encoding),
    access: (targetPath: string, mode?: number): Promise<void> => fsCall<void>("fs:access", targetPath, mode),
    copyFile: (src: string, dest: string): Promise<void> => fsCall<void>("fs:copyFile", src, dest),
    async exists(targetPath: string): Promise<boolean> {
        try {
            return Boolean(await fsCall<boolean>("fs:exists", targetPath));
        } catch {
            return false;
        }
    },
};

export function fsReadText(filePath: string): Promise<string> {
    return fsCall<string>("fs:readFile", filePath, "utf8");
}

export function fsWriteText(filePath: string, data: string): Promise<void> {
    return fsCall<void>("fs:writeFile", filePath, data, "utf8");
}

export function fsReaddir(dirPath: string): Promise<string[]> {
    return fsCall<string[]>("fs:readdir", dirPath);
}

export function fsMkdir(dirPath: string, opts: { recursive?: boolean } = { recursive: true }): Promise<void> {
    return fsCall<void>("fs:mkdir", dirPath, opts);
}

const ALLOWED_HASH_ALGOS = new Set(["sha1", "sha256", "sha512", "md5"]);
const MAX_NBT_BYTES = 5 * 1024 * 1024;

export const nbtUtils = {
    async parse(arr: Uint8Array | ArrayBuffer): Promise<any> {
        const u8 = arr instanceof Uint8Array ? arr : new Uint8Array(arr);
        if (u8.byteLength > MAX_NBT_BYTES) throw new Error("Fichier NBT trop volumineux (> 5Mo).");
        const b64 = bytesToBase64(u8);
        const res = await invokeChannelRaw("nbt:parse", b64);
        if (!res?.success) throw new Error(res?.error || "NBT parse error");
        return res.data;
    },
    async write(data: any): Promise<Uint8Array> {
        const res = await invokeChannelRaw("nbt:write", data);
        if (!res?.success || typeof res.dataB64 !== "string") {
            throw new Error(res?.error || "NBT write error");
        }
        return base64ToBytes(res.dataB64);
    },
};

export const toolsUtils = {
    async hashFile(filePath: string, algo: string): Promise<string> {
        if (!ALLOWED_HASH_ALGOS.has(algo)) throw new Error(`Algorithme de hash non autorisé : ${algo}`);
        const r = await invokeChannelRaw("hash-file", { filePath, algo });
        if (!r?.success) throw new Error(r?.error || "hash failed");
        return r.hash;
    },
    async hashBuffer(arr: Uint8Array | ArrayBuffer, algo: string): Promise<string> {
        if (!ALLOWED_HASH_ALGOS.has(algo)) throw new Error(`Algorithme de hash non autorisé : ${algo}`);
        const b64 = bytesToBase64(arr instanceof Uint8Array ? arr : new Uint8Array(arr));
        const r = await invokeChannelRaw("hash-buffer", { bufferB64: b64, algo });
        if (!r?.success) throw new Error(r?.error || "hash failed");
        return r.hash;
    },
    extractTar: (archivePath: string, destDir: string): Promise<any> =>
        invokeChannelRaw("extract-tar", { archivePath, destDir }),
};

let _cachedFreemem: number | null = null;
let _lastFreememRefresh = 0;

export const osUtils = {
    totalmem: (): number => getBootInfo().totalmem,
    freemem: (): number => {
        const boot = getBootInfo();
        if (_cachedFreemem === null) _cachedFreemem = boot.freemem;
        const now = Date.now();
        if (now - _lastFreememRefresh > 2000) {
            _lastFreememRefresh = now;
            invokeChannelRaw("system:get-mem-info")
                .then((info) => {
                    if (info && typeof info.freemem === "number") _cachedFreemem = info.freemem;
                })
                .catch(() => {});
        }
        return _cachedFreemem;
    },
    getMemInfo: (): Promise<{ totalmem: number; freemem: number }> => invokeChannelRaw("system:get-mem-info"),
    cpus: () => Array.from({ length: Math.max(1, Number(getBootInfo().cpuCount) || 1) }, () => ({ model: "CPU", speed: 0 })),
    hostname: (): string => getBootInfo().hostname,
    userInfo: () => {
        const boot = getBootInfo();
        return { username: boot.username, homedir: boot.homedir };
    },
};

export const shellUtils = {
    openExternal: (url: string): Promise<any> => invokeChannelRaw("system:open-external", url),
    openPath: (targetPath: string): Promise<any> => invokeChannelRaw("system:open-path", targetPath),
    showItemInFolder: (targetPath: string): Promise<any> => invokeChannelRaw("system:show-item-in-folder", targetPath),
};

export const clipboardUtils = {
    writeText: (text: string): Promise<any> => invokeChannelRaw("system:clipboard-write-text", text),
};

export const dialogUtils = {
    async openFile(opts?: { title?: string; filters?: Array<{ name: string; extensions: string[] }> }): Promise<string | null> {
        const filters = opts?.filters;
        const selected = await tauriInvoke("cmd_open_file_dialog", {
            title: opts?.title ?? null,
            filters: Array.isArray(filters) ? filters : null,
        });
        return typeof selected === "string" ? selected : null;
    },
};

export function getFilePath(file: File & { path?: string }): string {
    if (!file) return "";
    if (typeof file.path === "string" && file.path.length > 0) return file.path;
    if (_uploadedFiles.size >= MAX_CACHED_UPLOAD_FILES) {
        const oldestKey = _uploadedFiles.keys().next().value;
        if (oldestKey !== undefined) _uploadedFiles.delete(oldestKey);
    }
    const token = `__tauri_file__:${++_uploadSeq}:${file.name || "file"}`;
    _uploadedFiles.set(token, file);
    return token;
}

export function copyImageToSandbox(srcPath: string, destName?: string, subDir?: string): Promise<any> {
    return copyMaybeUploaded("copy-image-to-sandbox", srcPath, destName, subDir);
}

export function copyFileToSandbox(srcPath: string, destName?: string, subDir?: string): Promise<any> {
    return copyMaybeUploaded("copy-file-to-sandbox", srcPath, destName, subDir);
}

const _pendingWrites = new Map<string, Promise<void>>();

function normalizeSecureKey(p: string): string {
    return getBootInfo().platform === "win32" ? p.toLowerCase() : p;
}

export async function writeSecureJson(filePath: string, data: unknown): Promise<void> {
    const boot = getBootInfo();
    const safeDataDir = pathUtils.join(boot.appData, "GensLauncher");
    const allowedEncryptedWritePaths = new Set([
        normalizeSecureKey(pathUtils.join(safeDataDir, "accounts.json")),
        normalizeSecureKey(pathUtils.join(safeDataDir, "cf_api_key.enc")),
    ]);
    const resolved = pathUtils.resolve(filePath);
    const writeKey = normalizeSecureKey(resolved);
    if (!allowedEncryptedWritePaths.has(writeKey)) {
        throw new Error("Accès refusé : writeSecureJson est réservé aux fichiers sécurisés autorisés (accounts.json, cf_api_key.enc).");
    }
    const previousWrite = _pendingWrites.get(writeKey) || Promise.resolve();
    const currentWrite = previousWrite
        .catch(() => {})
        .then(async () => {
            await tauriInvoke("cmd_write_secure_json", { filePath: resolved, data });
        });
    const tailWrite = currentWrite.catch(() => {});
    _pendingWrites.set(writeKey, tailWrite);
    try {
        return await currentWrite;
    } finally {
        if (_pendingWrites.get(writeKey) === tailWrite) {
            _pendingWrites.delete(writeKey);
        }
    }
}

export function readSecureJson<T = any>(filePath: string): Promise<T | null> {
    const boot = getBootInfo();
    const safeDataDir = pathUtils.join(boot.appData, "GensLauncher");
    const allowedMigrationReadPaths = new Set([
        normalizeSecureKey(pathUtils.join(safeDataDir, "accounts.json")),
        normalizeSecureKey(pathUtils.join(safeDataDir, "cf_api_key.enc")),
        normalizeSecureKey(pathUtils.join(safeDataDir, "settings.json")),
        normalizeSecureKey(pathUtils.join(safeDataDir, "instances.json")),
    ]);
    const resolved = pathUtils.resolve(filePath);
    if (!allowedMigrationReadPaths.has(normalizeSecureKey(resolved))) {
        throw new Error("Accès refusé : readSecureJson est restreint aux fichiers autorisés.");
    }
    return tauriInvoke<T | null>("cmd_read_secure_json", { filePath: resolved });
}

export function pathToFileUrl(p: string): string {
    if (!p || typeof p !== "string") return "";
    if (p.startsWith("data:") || p.startsWith("http://") || p.startsWith("https://") || p.startsWith("asset://")) {
        return p;
    }
    if (typeof convertFileSrc === "function") {
        return convertFileSrc(p);
    }
    const normalized = p.replace(/\\/g, "/");
    const prefix = normalized.startsWith("/") ? "file://" : "file:///";
    return prefix + encodeURI(normalized).replace(/#/g, "%23").replace(/\?/g, "%3F");
}

export function initPathToFileUrl(): void {
    const win = typeof window !== "undefined" ? (window as unknown as Record<string, unknown>) : null;
    if (!win) return;
    Object.defineProperty(win, "pathToFileUrl", {
        configurable: true,
        get() {
            return pathToFileUrl;
        },
        set() {},
    });
}
