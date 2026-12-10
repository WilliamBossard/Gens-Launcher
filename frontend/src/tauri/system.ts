import { base64ToBytes, bytesToBase64, getBootInfo, tauriInvoke } from "./core";

export function openExternalUrl(url: string): Promise<unknown> {
    return tauriInvoke("cmd_open_external", { url: String(url || "") });
}

export function openLocalPath(targetPath: string): Promise<unknown> {
    return tauriInvoke("cmd_open_path", { path: String(targetPath || "") });
}

const ALLOWED_HASH_ALGOS = new Set(["sha1", "sha256", "sha512", "md5"]);
const MAX_NBT_BYTES = 5 * 1024 * 1024;

export const nbtUtils = {
    async parse(arr: Uint8Array | ArrayBuffer): Promise<any> {
        const u8 = arr instanceof Uint8Array ? arr : new Uint8Array(arr);
        if (u8.byteLength > MAX_NBT_BYTES) throw new Error("Fichier NBT trop volumineux (> 5Mo).");
        const b64 = bytesToBase64(u8);
        const res = await tauriInvoke<any>("cmd_nbt_parse", { dataB64: b64, data: null });
        if (!res?.success) throw new Error(res?.error || "NBT parse error");
        return res.data;
    },
    async write(data: any, gzip = false): Promise<Uint8Array> {
        const res = await tauriInvoke<any>("cmd_nbt_write", { root: data ?? null, gzip });
        if (!res?.success || typeof res.dataB64 !== "string") {
            throw new Error(res?.error || "NBT write error");
        }
        return base64ToBytes(res.dataB64);
    },
};

export const toolsUtils = {
    async hashFile(filePath: string, algo: string): Promise<string> {
        if (!ALLOWED_HASH_ALGOS.has(algo)) throw new Error(`Algorithme de hash non autorisé : ${algo}`);
        const r = await tauriInvoke<any>("cmd_hash_file", { filePath: String(filePath || ""), algo });
        if (!r?.success) throw new Error(r?.error || "hash failed");
        return r.hash;
    },
    async hashBuffer(arr: Uint8Array | ArrayBuffer, algo: string): Promise<string> {
        if (!ALLOWED_HASH_ALGOS.has(algo)) throw new Error(`Algorithme de hash non autorisé : ${algo}`);
        const b64 = bytesToBase64(arr instanceof Uint8Array ? arr : new Uint8Array(arr));
        const r = await tauriInvoke<any>("cmd_hash_buffer", { algo, bufferB64: b64, buffer: null });
        if (!r?.success) throw new Error(r?.error || "hash failed");
        return r.hash;
    },
    extractTar: (archivePath: string, destDir: string): Promise<any> =>
        tauriInvoke("cmd_extract_tar", { archivePath: String(archivePath || ""), destDir: String(destDir || "") }),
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
            tauriInvoke<{ freemem?: number }>("cmd_get_mem_info")
                .then((info) => {
                    if (info && typeof info.freemem === "number") _cachedFreemem = info.freemem;
                })
                .catch(() => {});
        }
        return _cachedFreemem;
    },
    getMemInfo: (): Promise<{ totalmem: number; freemem: number }> =>
        tauriInvoke<{ totalmem: number; freemem: number }>("cmd_get_mem_info"),
    cpus: () => Array.from({ length: Math.max(1, Number(getBootInfo().cpuCount) || 1) }, () => ({ model: "CPU", speed: 0 })),
    hostname: (): string => getBootInfo().hostname,
    userInfo: () => {
        const boot = getBootInfo();
        return { username: boot.username, homedir: boot.homedir };
    },
};

export const shellUtils = {
    openExternal: (url: string): Promise<any> => tauriInvoke("cmd_open_external", { url: String(url || "") }),
    openPath: (targetPath: string): Promise<any> => tauriInvoke("cmd_open_path", { path: String(targetPath || "") }),
    showItemInFolder: (targetPath: string): Promise<any> =>
        tauriInvoke("cmd_show_item_in_folder", { path: String(targetPath || "") }),
};

export const clipboardUtils = {
    writeText: (text: string): Promise<any> => tauriInvoke("cmd_write_clipboard", { text: String(text || "") }),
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
