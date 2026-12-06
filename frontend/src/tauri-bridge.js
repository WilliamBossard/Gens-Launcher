// @ts-check
// Pont 1:1 window.api pour Tauri v2 (inactif si Electron preload.js a déjà défini window.api)
(function () {
    /** @type {any} */
    const win = typeof window !== "undefined" ? window : null;
    if (!win || win.api || !win.__TAURI__) return;

    /** @type {(cmd: string, args?: Record<string, any>) => Promise<any>} */
    const tauriInvoke = win.__TAURI__.core.invoke;
    /** @type {(event: string, handler: (ev: { payload: any }) => void) => Promise<() => void>} */
    const tauriListen = win.__TAURI__.event.listen;

    const boot = win.__GENS_BOOT__ || {
        appData: "",
        platform: navigator.userAgent.includes("Windows") ? "win32" : (navigator.userAgent.includes("Mac") ? "darwin" : "linux"),
        arch: "x64",
        version: "2.0.0",
        homedir: "",
        username: "user",
        hostname: "localhost",
        tempdir: "",
        totalmem: 8 * 1024 * 1024 * 1024,
        freemem: 4 * 1024 * 1024 * 1024,
        cpuCount: (typeof navigator !== "undefined" && navigator.hardwareConcurrency) ? navigator.hardwareConcurrency : 1,
        isAutoLaunch: false,
        isAppImage: false
    };

    const isWin = boot.platform === "win32";
    const sep = isWin ? "\\" : "/";
    let _cachedFreemem = boot.freemem;
    let _lastFreememRefresh = 0;

    /**
     * @param {string[]} parts
     * @param {boolean} allowAboveRoot
     * @returns {string[]}
     */
    function normalizeArray(parts, allowAboveRoot) {
        /** @type {string[]} */
        const res = [];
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

    const pathShim = {
        /** @param {...string} args */
        join(...args) {
            const paths = args.filter((p) => typeof p === "string" && p.length > 0);
            if (!paths.length) return ".";
            let joined = paths.join(sep);
            if (isWin) joined = joined.replace(/\//g, "\\");
            if (isWin && joined.startsWith("\\\\")) {
                const rest = joined.replace(/^\\+/, "");
                const parts = normalizeArray(rest.split(/[\\\/]+/), false);
                return "\\\\" + parts.join("\\");
            }
            const drive = isWin ? joined.match(/^([a-zA-Z]:)(.*)/) : null;
            if (drive) {
                const isDriveAbs = drive[2].startsWith("\\");
                const parts = normalizeArray(drive[2].split(/[\\\/]+/), !isDriveAbs);
                return drive[1] + (isDriveAbs ? "\\" : "") + parts.join("\\");
            }
            const isAbs = isWin ? joined.startsWith("\\") : joined.startsWith("/");
            const parts = normalizeArray(joined.split(/[\\\/]+/), !isAbs);
            return (isAbs ? sep : "") + parts.join(sep);
        },
        /** @param {...string} args */
        resolve(...args) {
            let out = "";
            for (let i = args.length - 1; i >= 0; i--) {
                const p = args[i];
                if (!p) continue;
                out = p + (out ? sep + out : "");
                if (isWin ? (/^[a-zA-Z]:[\\\/]/.test(p) || p.startsWith("\\\\")) : p.startsWith("/")) break;
            }
            return pathShim.join(out);
        },
        /** @param {string} p */
        dirname(p) {
            let s = isWin ? String(p || "").replace(/\//g, "\\") : String(p || "");
            if (!s) return ".";
            if (s.length > 1) s = s.replace(/[\\\/]+$/, "");
            if (!s) return sep;
            const idx = s.lastIndexOf(sep);
            if (idx === -1) return ".";
            if (idx === 0) return sep;
            if (isWin && idx === 2 && /^[a-zA-Z]:\\/.test(s)) return s.slice(0, 3);
            return s.slice(0, idx);
        },
        /**
         * @param {string} p
         * @param {string} [ext]
         */
        basename(p, ext) {
            const s = isWin ? String(p || "").replace(/\//g, "\\") : String(p || "");
            const idx = s.lastIndexOf(sep);
            let b = idx === -1 ? s : s.slice(idx + 1);
            if (ext && b.endsWith(ext) && b !== ext) b = b.slice(0, -ext.length);
            return b;
        },
        /** @param {string} p */
        extname(p) {
            const b = pathShim.basename(p);
            const idx = b.lastIndexOf(".");
            return idx <= 0 ? "" : b.slice(idx);
        }
    };

    /**
     * Chunked Uint8Array -> base64 conversion to avoid quadratic string concatenation on large files.
     * @param {Uint8Array} u8
     * @returns {string}
     */
    function bytesToBase64(u8) {
        const CHUNK = 0x8000;
        /** @type {string[]} */
        const parts = [];
        for (let i = 0; i < u8.length; i += CHUNK) {
            parts.push(String.fromCharCode.apply(null, /** @type {any} */ (u8.subarray(i, i + CHUNK))));
        }
        return btoa(parts.join(""));
    }

    /**
     * @param {string} b64
     * @returns {Uint8Array}
     */
    function base64ToBytes(b64) {
        const bin = atob(b64);
        const out = new Uint8Array(bin.length);
        for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
        return out;
    }

    /**
     * Direct routing for strongly-typed Tauri v2 commands (bypassing generic ipc_invoke).
     * @type {Record<string, (arg: any) => Promise<any>>}
     */
    const TYPED_COMMANDS = {
        "ping-server": (ip) => tauriInvoke("cmd_ping_server", { ip: String(ip || "") }),
        "hash-file": (p) => tauriInvoke("cmd_hash_file", { filePath: String(p?.filePath || ""), algo: p?.algo || null }),
        "hash-buffer": (p) => tauriInvoke("cmd_hash_buffer", { algo: p?.algo || null, bufferB64: typeof p?.bufferB64 === "string" ? p.bufferB64 : null, buffer: Array.isArray(p?.buffer) ? p.buffer : null }),
        "nbt:parse": (d) => tauriInvoke("cmd_nbt_parse", { dataB64: typeof d === "string" ? d : null, data: Array.isArray(d) ? d : null }),
        "reconnect-discord": () => tauriInvoke("cmd_reconnect_discord"),
        "download-file-stream": (opts) => tauriInvoke("cmd_download_file_stream", { opts: opts ?? null }),
        "search-modrinth": (url) => tauriInvoke("cmd_search_modrinth", { url: String(url || "") }),
        "fetch-curseforge": (opts) => tauriInvoke("cmd_fetch_curseforge", { opts: opts ?? null }),
        "fetch-mojang-raw-skin": (opts) => tauriInvoke("cmd_fetch_mojang_raw_skin", { opts: opts ?? null }),
        "fetch-mojang-profile": (opts) => tauriInvoke("cmd_fetch_mojang_profile", { opts: opts ?? null }),
        "upload-mojang-skin": (opts) => tauriInvoke("cmd_upload_mojang_skin", { opts: opts && typeof opts === "object" && (opts.skinData instanceof Uint8Array || opts.skinData instanceof ArrayBuffer) ? { ...opts, skinData: bytesToBase64(opts.skinData instanceof Uint8Array ? opts.skinData : new Uint8Array(opts.skinData)) } : (opts ?? null) }),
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
        "compress-folder": (p) => tauriInvoke("cmd_compress_folder", { src: String(p?.src || ""), dest: String(p?.dest || ""), exclude: Array.isArray(p?.exclude) ? p.exclude : [] }),
        "read-zip-text": (p) => tauriInvoke("cmd_read_zip_text", { zipPath: String(p?.zipPath || ""), entryNames: Array.isArray(p?.entryNames) ? p.entryNames : [] }),
        "read-zip-text-batch": (p) => tauriInvoke("cmd_read_zip_text_batch", { items: Array.isArray(p?.items) ? p.items : [], entryNames: Array.isArray(p?.entryNames) ? p.entryNames : [] }),
        "check-java": (jp) => tauriInvoke("cmd_check_java", { javaPath: String(jp || "") }),
        "scan-java-versions": (opts) => tauriInvoke("cmd_scan_java_versions", { opts: opts ?? null }),
        "run-forge-installer": (p) => tauriInvoke("cmd_run_forge_installer", { javaPath: String(p?.javaPath || "java"), installerPath: String(p?.installerPath || ""), rootPath: String(p?.rootPath || "") }),
        "get-still-running": () => tauriInvoke("cmd_get_still_running"),
        "force-stop-game": (id) => tauriInvoke("cmd_force_stop_game", { instanceId: String(id || "") }),
        "get-horizon-settings": () => tauriInvoke("cmd_get_horizon_settings"),
        "save-horizon-settings": (s) => tauriInvoke("cmd_save_horizon_settings", { settings: s ?? {} }),
        "check-horizon-status": (forceBypassCache) => tauriInvoke("cmd_check_horizon_status", { forceBypassCache: Boolean(forceBypassCache) }),
        "call-horizon": (args) => tauriInvoke("cmd_call_horizon", { args: args ?? null }),
        "horizon:set-e2e-key": (p) => tauriInvoke("cmd_horizon_set_e2e_key", { passphrase: typeof p === "string" ? p : String(p?.passphrase ?? p?.key ?? "") }),
        "horizon:get-e2e-key": () => tauriInvoke("cmd_horizon_get_e2e_key"),
        "horizon:disconnect": (p) => tauriInvoke("cmd_horizon_disconnect", { provider: typeof p === "string" ? p : (p?.provider ?? null) }),
        "system:get-mem-info": () => tauriInvoke("cmd_get_mem_info"),
        "system:open-external": (url) => tauriInvoke("cmd_open_external", { url: String(url || "") }),
        "system:open-path": (path) => tauriInvoke("cmd_open_path", { path: String(path || "") }),
        "system:show-item-in-folder": (path) => tauriInvoke("cmd_show_item_in_folder", { path: String(path || "") }),
        "system:clipboard-write-text": (text) => tauriInvoke("cmd_write_clipboard", { text: String(text || "") }),
        "get-folder-size": (path) => tauriInvoke("cmd_get_folder_size", { path: String(path || "") }),
        "duplicate-instance-folder": (p) => tauriInvoke("cmd_duplicate_instance_folder", { srcPath: String(p?.srcPath || ""), destPath: String(p?.destPath || "") }),
        "copy-image-to-sandbox": (p) => tauriInvoke("cmd_copy_image_to_sandbox", { srcPath: p?.srcPath ?? null, bytesB64: p?.bytesB64 ?? null, destName: p?.destName ?? null, subDir: p?.subDir ?? null }),
        "copy-file-to-sandbox": (p) => tauriInvoke("cmd_copy_file_to_sandbox", { srcPath: p?.srcPath ?? null, bytesB64: p?.bytesB64 ?? null, destName: p?.destName ?? null, subDir: p?.subDir ?? null }),
        "check-shortcut-exists": (p) => tauriInvoke("cmd_check_shortcut_exists", { safeName: String(p?.safeName || "") }),
        "create-desktop-shortcut": (p) => tauriInvoke("cmd_create_desktop_shortcut", { instanceName: String(p?.instanceName || ""), iconPath: p?.iconPath ?? null }),
        "delete-desktop-shortcut": (p) => tauriInvoke("cmd_delete_desktop_shortcut", { instanceName: String(p?.instanceName || "") }),
        "do-deb-update": () => tauriInvoke("cmd_do_deb_update"),
        "auto-backup-instance": (p) => tauriInvoke("cmd_auto_backup_instance", { instDir: String(p?.instDir || ""), limit: typeof p?.limit === "number" ? p.limit : 5 }),
        "collect-crash-logs": (p) => tauriInvoke("cmd_collect_crash_logs", { instDir: String(p?.instDir || "") }),
        "bootstrap-storage": () => tauriInvoke("cmd_bootstrap_storage"),
        "verify-repair-instance": (p) => tauriInvoke("cmd_verify_repair_instance", { instanceDir: String(p?.instanceDir || ""), version: String(p?.version || "") }),
        "analyze-crash": (p) => tauriInvoke("cmd_analyze_crash", { instDir: String(p?.instDir || ""), uiLogs: p?.uiLogs ?? null, exitCode: typeof p?.exitCode === "number" ? p.exitCode : null }),
        "detect-required-java-version": (p) => tauriInvoke("cmd_detect_required_java_version", { instanceDir: String(p?.instanceDir || ""), mcVersion: String(p?.mcVersion || ""), offline: typeof p?.offline === "boolean" ? p.offline : null }),
        "sync-servers-dat": (p) => tauriInvoke("cmd_sync_servers_dat", { instanceDir: String(p?.instanceDir || ""), servers: Array.isArray(p?.servers) ? p.servers.map(String) : [], replace: typeof p?.replace === "boolean" ? p.replace : null }),
        "ensure-loader-profile": (p) => tauriInvoke("cmd_ensure_loader_profile", { instanceDir: String(p?.instanceDir || ""), loader: String(p?.loader || ""), mcVersion: String(p?.mcVersion || ""), loaderVersion: p?.loaderVersion ?? null, offline: typeof p?.offline === "boolean" ? p.offline : null }),
        "prepare-forge-installer": (p) => tauriInvoke("cmd_prepare_forge_installer", { instanceDir: String(p?.instanceDir || ""), loader: String(p?.loader || ""), mcVersion: String(p?.mcVersion || ""), loaderVersion: String(p?.loaderVersion || ""), offline: typeof p?.offline === "boolean" ? p.offline : null }),
        "find-managed-java": (p) => tauriInvoke("cmd_find_managed_java", { major: Number(p?.major || 0) }),
        "detect-loader-from-folder": (p) => tauriInvoke("cmd_detect_loader_from_folder", { instDir: String(p?.instDir || "") }),
        "copy-filtered-overrides": (p) => tauriInvoke("cmd_copy_filtered_overrides", { srcDir: String(p?.srcDir || ""), destDir: String(p?.destDir || ""), blockedNames: Array.isArray(p?.blockedNames) ? p.blockedNames.map(String) : [] }),
        "inject-default-instance-files": (p) => tauriInvoke("cmd_inject_default_instance_files", { instanceDir: String(p?.instanceDir || ""), overwrite: Boolean(p?.overwrite), includeServers: Boolean(p?.includeServers) }),
        "rename-horizon-instance": (p) => tauriInvoke("cmd_rename_horizon_instance", { oldSafeName: String(p?.oldSafeName || ""), newSafeName: String(p?.newSafeName || "") }),
        "has-instance-libraries": (p) => tauriInvoke("cmd_has_instance_libraries", { instanceDir: String(p?.instanceDir || "") }),
        "get-managed-java-status": (p) => tauriInvoke("cmd_get_managed_java_status", { versions: Array.isArray(p?.versions) ? p.versions.map(Number) : [25, 21, 17, 8] }),
        "set-default-instance-profile": (p) => tauriInvoke("cmd_set_default_instance_profile", { kind: String(p?.kind || ""), instanceDir: p?.instanceDir ?? null }),
        "read-horizon-json": (p) => tauriInvoke("cmd_read_horizon_json", { category: String(p?.category || "root"), file: String(p?.file || "") }),
        "load-skin-caches": () => tauriInvoke("cmd_load_skin_caches"),
        "write-horizon-json": (p) => tauriInvoke("cmd_write_horizon_json", { category: String(p?.category || "cache"), file: String(p?.file || ""), data: p?.data ?? {} }),
        "get-mojang-versions": (p) => tauriInvoke("cmd_get_mojang_versions", { refresh: Boolean(p?.refresh), offline: typeof p?.offline === "boolean" ? p.offline : null }),
        "inspect-instance-folder": (p) => tauriInvoke("cmd_inspect_instance_folder", { instanceDir: String(p?.instanceDir || "") }),
        "find-instance-icon": (p) => tauriInvoke("cmd_find_instance_icon", { instanceDir: String(p?.instanceDir || "") }),
        "clean-instance-icons": (p) => tauriInvoke("cmd_clean_instance_icons", { instanceDir: String(p?.instanceDir || ""), exceptExt: p?.exceptExt ?? null }),
        "read-servers-dat-ips": (p) => tauriInvoke("cmd_read_servers_dat_ips", { instanceDir: String(p?.instanceDir || "") }),
        "list-instance-content": (p) => tauriInvoke("cmd_list_instance_content", { instanceDir: String(p?.instanceDir || ""), subdir: String(p?.subdir || ""), extensions: Array.isArray(p?.extensions) ? p.extensions.map(String) : [] }),
        "toggle-instance-content": (p) => tauriInvoke("cmd_toggle_instance_content", { instanceDir: String(p?.instanceDir || ""), subdir: String(p?.subdir || ""), fileName: String(p?.fileName || ""), enabled: Boolean(p?.enabled) }),
        "delete-instance-content": (p) => tauriInvoke("cmd_delete_instance_content", { instanceDir: String(p?.instanceDir || ""), subdir: String(p?.subdir || ""), fileName: String(p?.fileName || "") }),
        "list-instance-worlds": (p) => tauriInvoke("cmd_list_instance_worlds", { instanceDir: String(p?.instanceDir || "") })
    };

    /**
     * @param {string} channel
     * @param {...any} args
     * @returns {Promise<any>}
     */
    async function invoke(channel, ...args) {
        if (Object.prototype.hasOwnProperty.call(TYPED_COMMANDS, channel)) {
            return TYPED_COMMANDS[channel](args[0]);
        }
        if (channel.startsWith("fs:")) {
            const mapped = args.map((a) => {
                if (a instanceof Uint8Array) return { __bytes_b64: bytesToBase64(a) };
                if (a instanceof ArrayBuffer) return { __bytes_b64: bytesToBase64(new Uint8Array(a)) };
                return a;
            });
            return tauriInvoke("cmd_fs_op", { channel, args: mapped });
        }
        throw new Error("Canal non implémenté: " + channel);
    }

    /**
     * @param {string} channel
     * @param {...any} args
     * @returns {Promise<any>}
     */
    async function fsCall(channel, ...args) {
        const mapped = args.map((a) => (a instanceof Uint8Array ? { __bytes_b64: bytesToBase64(a) } : a));
        const res = await invoke(channel, ...mapped);
        if (!res || !res.ok) {
            /** @type {Error & { code?: string }} */
            const err = new Error(res?.error?.message || "Erreur FS");
            if (res?.error?.code) err.code = res.error.code;
            throw err;
        }
        if (res.data && typeof res.data === "object" && typeof res.data.__bytes_b64 === "string") {
            return base64ToBytes(res.data.__bytes_b64);
        }
        return res.data;
    }

    // Pure NBT writer (identique à preload.js)
    /** @type {Record<string, number>} */
    const typeIds = { end: 0, byte: 1, short: 2, int: 3, long: 4, float: 5, double: 6, byteArray: 7, string: 8, list: 9, compound: 10, intArray: 11, longArray: 12 };

    /**
     * @param {{ type: string; name?: string; value: any }} root
     * @returns {Uint8Array}
     */
    function writePureNBT(root) {
        const enc = new TextEncoder();
        let buf = new Uint8Array(65536), view = new DataView(buf.buffer), off = 0;
        /** @param {number} n */
        const grow = (n) => {
            if (off + n <= buf.length) return;
            const nb = new Uint8Array(buf.length * 2 + n);
            nb.set(buf); buf = nb; view = new DataView(buf.buffer);
        };
        /** @param {string} s */
        const wStr = (s) => {
            const b = enc.encode(s || "");
            if (b.length > 65535) throw new Error("NBT string exceeds 65535 UTF-8 bytes");
            grow(2 + b.length);
            view.setUint16(off, b.length, false);
            off += 2;
            buf.set(b, off);
            off += b.length;
        };
        /**
         * @param {any} v
         */
        const wLong = (v) => {
            grow(8);
            if (Array.isArray(v)) {
                view.setInt32(off, v[0], false);
                view.setInt32(off + 4, v[1], false);
            } else if (typeof v === "bigint") {
                view.setBigInt64(off, v, false);
            } else {
                view.setBigInt64(off, BigInt(Math.trunc(Number(v) || 0)), false);
            }
            off += 8;
        };
        /**
         * @param {number} t
         * @param {any} v
         * @param {number} [depth]
         */
        const wTag = (t, v, depth = 0) => {
            if (depth > 64) throw new RangeError("Profondeur maximale NBT dépassée (> 64).");
            if (t === 1) { grow(1); view.setInt8(off++, v); }
            else if (t === 2) { grow(2); view.setInt16(off, v, false); off += 2; }
            else if (t === 3) { grow(4); view.setInt32(off, v, false); off += 4; }
            else if (t === 4) { wLong(v); }
            else if (t === 5) { grow(4); view.setFloat32(off, v, false); off += 4; }
            else if (t === 6) { grow(8); view.setFloat64(off, v, false); off += 8; }
            else if (t === 7) {
                const bytes = v instanceof Uint8Array ? v : Uint8Array.from(v || []);
                grow(4 + bytes.length);
                view.setInt32(off, bytes.length, false); off += 4;
                buf.set(bytes, off); off += bytes.length;
            }
            else if (t === 8) wStr(v);
            else if (t === 9) {
                const lt = v.type === "end" ? 0 : typeIds[v.type];
                if (lt === undefined) throw new TypeError(`Type de liste NBT inconnu : ${v?.type}`);
                grow(5); view.setInt8(off++, lt); view.setInt32(off, v.value.length, false); off += 4;
                for (const it of v.value) wTag(lt, it, depth + 1);
            }
            else if (t === 10) {
                for (const [k, tv] of Object.entries(v)) {
                    const ct = typeIds[tv?.type];
                    if (ct === undefined) throw new TypeError(`Type de tag NBT inconnu pour "${k}" : ${tv?.type}`);
                    grow(1); view.setInt8(off++, ct); wStr(k); wTag(ct, tv.value, depth + 1);
                }
                grow(1); view.setInt8(off++, 0);
            }
            else if (t === 11) {
                const arr = Array.isArray(v) ? v : Array.from(v || []);
                grow(4 + arr.length * 4);
                view.setInt32(off, arr.length, false); off += 4;
                for (const it of arr) { view.setInt32(off, it, false); off += 4; }
            }
            else if (t === 12) {
                const arr = Array.isArray(v) ? v : Array.from(v || []);
                grow(4);
                view.setInt32(off, arr.length, false); off += 4;
                for (const it of arr) wLong(it);
            }
            else {
                throw new TypeError(`Type de tag NBT non supporté : ${t}`);
            }
        };
        const rt = typeIds[root?.type];
        if (rt === undefined) throw new TypeError(`Type racine NBT inconnu : ${root?.type}`);
        grow(1); view.setInt8(off++, rt); wStr(root.name || ""); wTag(rt, root.value, 0);
        return buf.subarray(0, off);
    }

    const VALID_SEND_CHANNELS = new Set([
        "set-auto-download", "set-offline-mode", "download-update", "hide-window",
        "minimize-window", "show-window", "restore-main-window", "restart_app", "relaunch-app",
        "update-jump-list", "launch-game", "update-discord", "cancel-login-microsoft",
        "set-taskbar-progress", "overlay-ready", "quit-app", "confirm-update"
    ]);

    const VALID_INVOKE_CHANNELS = new Set([
        "ping-server", "login-microsoft", "refresh-microsoft", "get-horizon-settings",
        "save-horizon-settings", "check-horizon-status", "call-horizon", "install-horizon",
        "horizon:disconnect", "horizon:set-e2e-key", "horizon:get-e2e-key",
        "check-java", "scan-java-versions", "java:install-adoptium", "java:delete",
        "fetch-curseforge", "fetch-mojang-profile", "fetch-mojang-raw-skin", "extract-tar",
        "get-still-running", "force-stop-game", "check-for-updates", "check-shortcut-exists",
        "delete-desktop-shortcut", "create-desktop-shortcut", "compress-folder", "read-zip-text",
        "read-zip-text-batch", "extract-zip", "search-modrinth", "upload-mojang-skin",
        "reconnect-discord", "download-file-stream", "copy-image-to-sandbox", "copy-file-to-sandbox",
        "delete-msa-cache", "hash-file", "check-internet", "do-deb-update", "run-forge-installer",
        "duplicate-instance-folder", "get-folder-size",
        "fs:readFile", "fs:readTail", "fs:writeFile", "fs:readdir", "fs:stat", "fs:mkdir", "fs:rm",
        "fs:unlink", "fs:rename", "fs:cp", "fs:copyFile", "fs:chmod", "fs:appendFile",
        "fs:access", "fs:exists", "system:open-external", "system:open-path",
        "system:show-item-in-folder", "system:clipboard-write-text", "system:get-mem-info",
        "system:export-diagnostic", "hash-buffer", "nbt:parse",
        "auto-backup-instance", "collect-crash-logs", "bootstrap-storage", "verify-repair-instance", "analyze-crash", "detect-required-java-version", "sync-servers-dat", "ensure-loader-profile", "prepare-forge-installer", "find-managed-java", "detect-loader-from-folder", "copy-filtered-overrides", "inject-default-instance-files", "rename-horizon-instance", "has-instance-libraries", "get-managed-java-status", "set-default-instance-profile", "read-horizon-json", "load-skin-caches", "write-horizon-json", "get-mojang-versions", "inspect-instance-folder", "find-instance-icon", "clean-instance-icons", "read-servers-dat-ips", "list-instance-content", "toggle-instance-content", "delete-instance-content", "list-instance-worlds"
    ]);

    const VALID_RECEIVE_CHANNELS = new Set([
        "trigger-auto-launch", "update-msg", "update-available-prompt", "update-progress",
        "update-downloaded", "microsoft-device-code", "mc-progress", "mc-data",
        "mc-started", "mc-close", "horizon-status", "zip-progress", "launch-game-rejected",
        "horizon-install-progress", "download-progress", "repair-progress"
    ]);

    const ALLOWED_HASH_ALGOS = new Set(["sha1", "sha256", "sha512", "md5"]);
    const MAX_NBT_BYTES = 5 * 1024 * 1024;

    const safeDataDir = pathShim.join(boot.appData, "GensLauncher");
    /** @param {string} s */
    const _normPath = (s) => (isWin ? s.toLowerCase() : s);
    const _allowedAccountsPath = _normPath(pathShim.join(safeDataDir, "accounts.json"));
    const _allowedCfKeyPath = _normPath(pathShim.join(safeDataDir, "cf_api_key.enc"));
    const _allowedEncryptedWritePaths = new Set([_allowedAccountsPath, _allowedCfKeyPath]);
    const _allowedMigrationReadPaths = new Set([
        _allowedAccountsPath,
        _allowedCfKeyPath,
        _normPath(pathShim.join(safeDataDir, "settings.json")),
        _normPath(pathShim.join(safeDataDir, "instances.json"))
    ]);
    /** @type {Map<string, Promise<any>>} */
    const _pendingWrites = new Map();

    /**
     * @param {string} filePath
     * @param {any} data
     */
    const _writeJSONAsync = async (filePath, data) => {
        const resolved = pathShim.resolve(filePath);
        const writeKey = _normPath(resolved);
        if (!_allowedEncryptedWritePaths.has(writeKey)) {
            throw new Error("Accès refusé : security.writeJSON est réservé aux fichiers sécurisés autorisés (accounts.json, cf_api_key.enc).");
        }
        const previousWrite = _pendingWrites.get(writeKey) || Promise.resolve();
        const currentWrite = previousWrite.catch(() => {}).then(async () => {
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
    };

    /**
     * @param {string} filePath
     * @returns {Promise<any>}
     */
    const _readJSONAsync = async (filePath) => {
        const resolved = pathShim.resolve(filePath);
        const normKey = _normPath(resolved);
        if (!_allowedMigrationReadPaths.has(normKey)) {
            throw new Error("Accès refusé : security.readJSON est restreint aux fichiers autorisés.");
        }
        return tauriInvoke("cmd_read_secure_json", { filePath: resolved });
    };

    /** @type {Map<string, File>} */
    const _uploadedFiles = new Map();
    const MAX_CACHED_UPLOAD_FILES = 64;
    let _uploadSeq = 0;

    /**
     * @param {string} channel
     * @param {string} srcPath
     * @param {string} [destName]
     * @param {string} [subDir]
     */
    async function _copyMaybeUploaded(channel, srcPath, destName, subDir) {
        if (typeof srcPath === "string" && _uploadedFiles.has(srcPath)) {
            const file = _uploadedFiles.get(srcPath);
            _uploadedFiles.delete(srcPath);
            if (!file) return invoke(channel, { srcPath, destName, subDir });
            const buf = new Uint8Array(await file.arrayBuffer());
            return invoke(channel, {
                bytesB64: bytesToBase64(buf),
                destName: destName || file.name,
                subDir: subDir || ""
            });
        }
        return invoke(channel, { srcPath, destName, subDir });
    }

    // Override pathToFileUrl pour Tauri asset:// (WebView2 bloque file:///)
    /** @type {((filePath: string) => string) | undefined} */
    const convertFileSrc = win.__TAURI__?.core?.convertFileSrc;
    if (typeof convertFileSrc === "function") {
        Object.defineProperty(win, "pathToFileUrl", {
            configurable: true,
            get() {
                /** @param {string} p */
                return (p) => {
                    if (!p || typeof p !== "string") return "";
                    if (p.startsWith("data:") || p.startsWith("http://") || p.startsWith("https://") || p.startsWith("asset://")) return p;
                    return convertFileSrc(p);
                };
            },
            set() { /* garder le convertisseur Tauri asset:// prioritaire */ }
        });
    }

    win.api = {
        /** @param {string} channel @param {any} [data] */
        send: (channel, data) => {
            if (!VALID_SEND_CHANNELS.has(channel)) return;
            tauriInvoke("ipc_send", { channel, data: data ?? null }).catch(() => {});
        },
        /** @param {string} channel @param {any} [data] */
        invoke: (channel, data) => {
            if (!VALID_INVOKE_CHANNELS.has(channel)) {
                return Promise.reject(new Error("Canal non autorisé: " + channel));
            }
            if ((channel === "copy-file-to-sandbox" || channel === "copy-image-to-sandbox") && data && typeof data.srcPath === "string" && _uploadedFiles.has(data.srcPath)) {
                return _copyMaybeUploaded(channel, data.srcPath, data.destName, data.subDir);
            }
            return invoke(channel, data);
        },
        /** @param {string} channel @param {(payload: any) => void} func */
        on: (channel, func) => {
            if (typeof func !== "function" || !VALID_RECEIVE_CHANNELS.has(channel)) return;
            /** @type {(() => void) | null} */
            let unlisten = null;
            let cancelled = false;
            tauriListen(channel, (ev) => { if (!cancelled) func(ev.payload); })
                .then((u) => {
                    if (cancelled) {
                        u();
                    } else {
                        unlisten = u;
                        if (channel === "trigger-auto-launch") {
                            tauriInvoke("cmd_consume_pending_auto_launch")
                                .then((pending) => {
                                    if (!cancelled && typeof pending === "string" && pending.length > 0) {
                                        func(pending);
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
                    unlisten();
                    unlisten = null;
                }
            };
        },
        nbt: {
            /** @param {ArrayBuffer | Uint8Array | number[]} arr */
            parse: async (arr) => {
                const u8 = arr instanceof Uint8Array ? arr : new Uint8Array(arr);
                if (u8.byteLength > MAX_NBT_BYTES) throw new Error("Fichier NBT trop volumineux (> 5Mo).");
                const b64 = bytesToBase64(u8);
                const res = await invoke("nbt:parse", b64);
                if (!res?.success) throw new Error(res?.error || "NBT parse error");
                return res.data;
            },
            /** @param {{ type: string; name?: string; value: any }} data */
            write: (data) => writePureNBT(data)
        },
        security: {
            writeJSON: _writeJSONAsync,
            readJSON: _readJSONAsync,
            writeJSONAsync: _writeJSONAsync,
            readJSONAsync: _readJSONAsync
        },
        tools: {
            /** @param {string} filePath @param {string} algo */
            hashFile: async (filePath, algo) => {
                if (!ALLOWED_HASH_ALGOS.has(algo)) throw new Error(`Algorithme de hash non autorisé : ${algo}`);
                const r = await invoke("hash-file", { filePath, algo });
                if (!r?.success) throw new Error(r?.error || "hash failed");
                return r.hash;
            },
            /** @param {ArrayBuffer | Uint8Array | number[]} arr @param {string} algo */
            hashBuffer: async (arr, algo) => {
                if (!ALLOWED_HASH_ALGOS.has(algo)) throw new Error(`Algorithme de hash non autorisé : ${algo}`);
                const b64 = bytesToBase64(arr instanceof Uint8Array ? arr : new Uint8Array(arr));
                const r = await invoke("hash-buffer", { bufferB64: b64, algo });
                if (!r?.success) throw new Error(r?.error || "hash failed");
                return r.hash;
            },
            /** @param {string} archivePath @param {string} destDir */
            extractTar: (archivePath, destDir) => invoke("extract-tar", { archivePath, destDir })
        },
        path: pathShim,
        fs: {
            promises: {
                /** @param {string} p @param {string} [enc] */
                readFile: async (p, enc) => {
                    if (typeof p === "string") {
                        const norm = p.replace(/\\/g, "/").replace(/^\.\//, "").replace(/^\/+/, "");
                        if (norm.startsWith("src/locales/") && !norm.includes("..")) {
                            const resp = await fetch("./" + norm);
                            if (resp.ok) return await resp.text();
                        }
                    }
                    return fsCall("fs:readFile", p, enc);
                },
                /** @param {string} p @param {number} [maxBytes] */
                readTail: (p, maxBytes) => fsCall("fs:readTail", p, maxBytes),
                /** @param {string} p */
                readdir: (p) => fsCall("fs:readdir", p),
                /** @param {string} p */
                stat: async (p) => {
                    const s = await fsCall("fs:stat", p);
                    return {
                        isDirectory: Boolean(s.isDirectory),
                        isFile: Boolean(s.isFile),
                        size: Number(s.size || 0),
                        mtime: new Date(s.mtimeMs || s.mtime || 0),
                        mtimeMs: Number(s.mtimeMs || s.mtime || 0),
                        birthtime: new Date(s.birthtime || s.mtimeMs || 0)
                    };
                },
                /** @param {string} p @param {any} d @param {string} [enc] */
                writeFile: (p, d, enc) => fsCall("fs:writeFile", p, d, enc),
                /** @param {string} p @param {any} [opts] */
                rm: (p, opts) => fsCall("fs:rm", p, opts),
                /** @param {string} s @param {string} d @param {any} [o] */
                cp: (s, d, o) => fsCall("fs:cp", s, d, o),
                /** @param {string} p */
                unlink: (p) => fsCall("fs:unlink", p),
                /** @param {string} p @param {any} mode */
                chmod: (p, mode) => fsCall("fs:chmod", p, mode),
                /** @param {string} p @param {any} [opts] */
                mkdir: (p, opts) => fsCall("fs:mkdir", p, opts),
                /** @param {string} oldP @param {string} newP */
                rename: (oldP, newP) => fsCall("fs:rename", oldP, newP),
                /** @param {string} p @param {any} d @param {string} [enc] */
                appendFile: (p, d, enc) => fsCall("fs:appendFile", p, d, enc),
                /** @param {string} p @param {number} [mode] */
                access: (p, mode) => fsCall("fs:access", p, mode),
                /** @param {string} src @param {string} dest */
                copyFile: (src, dest) => fsCall("fs:copyFile", src, dest),
                /** @param {string} p */
                exists: async (p) => {
                    try {
                        return Boolean((await invoke("fs:exists", p))?.data);
                    } catch {
                        return false;
                    }
                }
            }
        },
        os: {
            totalmem: () => boot.totalmem,
            freemem: () => {
                const now = Date.now();
                if (now - _lastFreememRefresh > 2000) {
                    _lastFreememRefresh = now;
                    invoke("system:get-mem-info")
                        .then((info) => {
                            if (info && typeof info.freemem === "number") _cachedFreemem = info.freemem;
                        })
                        .catch(() => {});
                }
                return _cachedFreemem;
            },
            getMemInfo: () => invoke("system:get-mem-info"),
            cpus: () => Array.from({ length: Math.max(1, Number(boot.cpuCount) || 1) }, () => ({ model: "CPU", speed: 0 })),
            hostname: () => boot.hostname,
            userInfo: () => ({ username: boot.username, homedir: boot.homedir })
        },
        shell: {
            /** @param {string} url */
            openExternal: (url) => invoke("system:open-external", url),
            /** @param {string} p */
            openPath: (p) => invoke("system:open-path", p),
            /** @param {string} p */
            showItemInFolder: (p) => invoke("system:show-item-in-folder", p)
        },
        clipboard: {
            /** @param {string} text */
            writeText: (text) => invoke("system:clipboard-write-text", text)
        },
        dialog: {
            /** @param {{ title?: string; filters?: { name: string; extensions: string[] }[] }} [opts] */
            openFile: async (opts) => {
                const filters = opts?.filters;
                const selected = await tauriInvoke("cmd_open_file_dialog", {
                    title: opts?.title ?? null,
                    filters: Array.isArray(filters) ? filters : null
                });
                return typeof selected === "string" ? selected : null;
            }
        },
        appData: boot.appData,
        platform: boot.platform,
        arch: boot.arch,
        version: boot.version,
        isAutoLaunch: Boolean(boot.isAutoLaunch),
        isAppImage: Boolean(boot.isAppImage),
        /** @param {File & { path?: string }} file */
        getFilePath: (file) => {
            if (!file) return "";
            if (typeof file.path === "string" && file.path.length > 0) return file.path;
            if (_uploadedFiles.size >= MAX_CACHED_UPLOAD_FILES) {
                const oldestKey = _uploadedFiles.keys().next().value;
                if (oldestKey !== undefined) _uploadedFiles.delete(oldestKey);
            }
            const token = `__tauri_file__:${++_uploadSeq}:${file.name || "file"}`;
            _uploadedFiles.set(token, file);
            return token;
        },
        /** @param {string} srcPath @param {string} [destName] @param {string} [subDir] */
        copyImageToSandbox: (srcPath, destName, subDir) => _copyMaybeUploaded("copy-image-to-sandbox", srcPath, destName, subDir),
        /** @param {string} srcPath @param {string} [destName] @param {string} [subDir] */
        copyFileToSandbox: (srcPath, destName, subDir) => _copyMaybeUploaded("copy-file-to-sandbox", srcPath, destName, subDir)
    };
})();
