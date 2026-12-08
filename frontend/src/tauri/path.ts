import { convertFileSrc } from "@tauri-apps/api/core";
import { getBootInfo } from "./core";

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
