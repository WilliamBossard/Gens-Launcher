import { base64ToBytes, bytesToBase64, tauriInvoke } from "./core";

interface FsOpResult<T = unknown> {
    ok: boolean;
    data?: T;
    error?: { message?: string; code?: string };
}

function encodeFsPayload(data: unknown): unknown {
    if (data instanceof Uint8Array) return { __bytes_b64: bytesToBase64(data) };
    if (data instanceof ArrayBuffer) return { __bytes_b64: bytesToBase64(new Uint8Array(data)) };
    return data ?? null;
}

async function fsInvoke<T = unknown>(cmd: string, args: Record<string, unknown>): Promise<T> {
    const res = (await tauriInvoke<FsOpResult<T>>(cmd, args)) as FsOpResult<T>;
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
        return fsInvoke("cmd_fs_read_file", { path: String(filePath || ""), encoding: encoding ?? null });
    },
    readTail: (filePath: string, maxBytes?: number): Promise<string> =>
        fsInvoke<string>("cmd_fs_read_tail", {
            path: String(filePath || ""),
            maxBytes: typeof maxBytes === "number" ? maxBytes : null,
        }),
    readdir: (dirPath: string): Promise<string[]> =>
        fsInvoke<string[]>("cmd_fs_readdir", { path: String(dirPath || "") }),
    async stat(filePath: string): Promise<{
        isDirectory: boolean | (() => boolean);
        isFile: boolean | (() => boolean);
        size: number;
        mtime: Date;
        mtimeMs: number;
        birthtime: Date;
    }> {
        const s = await fsInvoke<any>("cmd_fs_stat", { path: String(filePath || "") });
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
        fsInvoke<void>("cmd_fs_write_file", {
            path: String(filePath || ""),
            data: encodeFsPayload(data),
            encoding: encoding ?? null,
        }),
    rm: (targetPath: string, opts?: { recursive?: boolean; force?: boolean }): Promise<void> =>
        fsInvoke<void>("cmd_fs_rm", {
            path: String(targetPath || ""),
            recursive: typeof opts?.recursive === "boolean" ? opts.recursive : null,
            force: typeof opts?.force === "boolean" ? opts.force : null,
        }),
    cp: (
        src: string,
        dest: string,
        _opts?: { recursive?: boolean; filter?: (src: string, dest: string) => boolean; [key: string]: unknown },
    ): Promise<void> => fsInvoke<void>("cmd_fs_cp", { src: String(src || ""), dest: String(dest || "") }),
    unlink: (filePath: string): Promise<void> =>
        fsInvoke<void>("cmd_fs_unlink", { path: String(filePath || "") }),
    chmod: (filePath: string, mode: number): Promise<void> =>
        fsInvoke<void>("cmd_fs_chmod", { path: String(filePath || ""), mode: mode ?? null }),
    mkdir: (dirPath: string, opts: { recursive?: boolean } = { recursive: true }): Promise<void> =>
        fsInvoke<void>("cmd_fs_mkdir", {
            path: String(dirPath || ""),
            recursive: typeof opts?.recursive === "boolean" ? opts.recursive : null,
        }),
    rename: (oldPath: string, newPath: string): Promise<void> =>
        fsInvoke<void>("cmd_fs_rename", { oldPath: String(oldPath || ""), newPath: String(newPath || "") }),
    appendFile: (filePath: string, data: string, encoding?: string): Promise<void> =>
        fsInvoke<void>("cmd_fs_append_file", {
            path: String(filePath || ""),
            data: encodeFsPayload(data),
            encoding: encoding ?? null,
        }),
    access: (targetPath: string, _mode?: number): Promise<void> =>
        fsInvoke<void>("cmd_fs_access", { path: String(targetPath || "") }),
    copyFile: (src: string, dest: string): Promise<void> =>
        fsInvoke<void>("cmd_fs_copy_file", { src: String(src || ""), dest: String(dest || "") }),
    async exists(targetPath: string): Promise<boolean> {
        try {
            return Boolean(await fsInvoke<boolean>("cmd_fs_exists", { path: String(targetPath || "") }));
        } catch {
            return false;
        }
    },
};

export function fsReadText(filePath: string): Promise<string> {
    return fsInvoke<string>("cmd_fs_read_file", { path: String(filePath || ""), encoding: "utf8" });
}

export function fsWriteText(filePath: string, data: string): Promise<void> {
    return fsInvoke<void>("cmd_fs_write_file", {
        path: String(filePath || ""),
        data: encodeFsPayload(data),
        encoding: "utf8",
    });
}

export function fsReaddir(dirPath: string): Promise<string[]> {
    return fsInvoke<string[]>("cmd_fs_readdir", { path: String(dirPath || "") });
}

export function fsMkdir(dirPath: string, opts: { recursive?: boolean } = { recursive: true }): Promise<void> {
    return fsInvoke<void>("cmd_fs_mkdir", {
        path: String(dirPath || ""),
        recursive: typeof opts?.recursive === "boolean" ? opts.recursive : null,
    });
}
