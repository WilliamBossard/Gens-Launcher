import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Unsubscribe } from "../types/ipc";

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

export function bytesToBase64(u8: Uint8Array): string {
    const CHUNK = 0x8000;
    const parts: string[] = [];
    for (let i = 0; i < u8.length; i += CHUNK) {
        parts.push(String.fromCharCode.apply(null, u8.subarray(i, i + CHUNK) as unknown as number[]));
    }
    return btoa(parts.join(""));
}

export function base64ToBytes(b64: string): Uint8Array {
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
    return out;
}
