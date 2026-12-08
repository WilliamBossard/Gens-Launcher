import { bytesToBase64, getBootInfo, tauriInvoke } from "./core";
import { pathUtils } from "./path";

const _uploadedFiles = new Map<string, File>();
const MAX_CACHED_UPLOAD_FILES = 64;
let _uploadSeq = 0;

async function copyMaybeUploaded(
    cmd: "cmd_copy_image_to_sandbox" | "cmd_copy_file_to_sandbox",
    srcPath: string,
    destName?: string,
    subDir?: string,
): Promise<any> {
    if (typeof srcPath === "string" && _uploadedFiles.has(srcPath)) {
        const file = _uploadedFiles.get(srcPath);
        _uploadedFiles.delete(srcPath);
        if (!file) {
            return tauriInvoke(cmd, { srcPath, bytesB64: null, destName: destName ?? null, subDir: subDir ?? null });
        }
        const buf = new Uint8Array(await file.arrayBuffer());
        return tauriInvoke(cmd, {
            srcPath: null,
            bytesB64: bytesToBase64(buf),
            destName: destName || file.name,
            subDir: subDir || "",
        });
    }
    return tauriInvoke(cmd, { srcPath: srcPath ?? null, bytesB64: null, destName: destName ?? null, subDir: subDir ?? null });
}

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
    return copyMaybeUploaded("cmd_copy_image_to_sandbox", srcPath, destName, subDir);
}

export function copyFileToSandbox(srcPath: string, destName?: string, subDir?: string): Promise<any> {
    return copyMaybeUploaded("cmd_copy_file_to_sandbox", srcPath, destName, subDir);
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
