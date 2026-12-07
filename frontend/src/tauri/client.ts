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

interface TauriGlobal {
    core: {
        invoke: <T = unknown>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
    };
    event: {
        listen: <T = unknown>(event: string, handler: (ev: { payload: T }) => void) => Promise<() => void>;
    };
}

function getTauri(): TauriGlobal | null {
    const tauri = (window as unknown as { __TAURI__?: TauriGlobal }).__TAURI__;
    return tauri?.core?.invoke ? tauri : null;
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
    const tauri = getTauri();
    if (!tauri) {
        throw new Error(`Tauri runtime unavailable while invoking "${cmd}"`);
    }
    return tauri.core.invoke<T>(cmd, args);
}

export function tauriListen<T = unknown>(event: string, handler: (payload: T) => void): () => void {
    const tauri = getTauri();
    if (!tauri?.event?.listen) return () => {};
    let unlisten: (() => void) | null = null;
    let cancelled = false;
    tauri.event
        .listen<T>(event, (ev) => handler(ev.payload))
        .then((fn) => {
            if (cancelled) {
                try {
                    fn();
                } catch (_) {}
            } else {
                unlisten = fn;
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

export function ipcSend(channel: string, payload?: unknown): void {
    tauriInvoke("ipc_send", { channel, data: payload ?? null }).catch((err) => {
        console.warn(`[tauri/client] ipcSend("${channel}") failed:`, err);
    });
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
            return "\\\\" + parts.join("\\");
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
};

interface FsOpResult<T = unknown> {
    ok: boolean;
    data?: T;
    error?: { message?: string; code?: string };
}

export async function fsCall<T = unknown>(channel: string, ...args: unknown[]): Promise<T> {
    const res = await tauriInvoke<FsOpResult<T>>("cmd_fs_op", { channel, args });
    if (!res || !res.ok) {
        const err = new Error(res?.error?.message || "Erreur FS") as Error & { code?: string };
        if (res?.error?.code) err.code = res.error.code;
        throw err;
    }
    return res.data as T;
}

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

export async function writeSecureJson(filePath: string, data: unknown): Promise<void> {
    await tauriInvoke("cmd_write_secure_json", {
        filePath: pathUtils.resolve(filePath),
        data,
    });
}

export function readSecureJson<T = any>(filePath: string): Promise<T | null> {
    return tauriInvoke<T | null>("cmd_read_secure_json", {
        filePath: pathUtils.resolve(filePath),
    });
}
