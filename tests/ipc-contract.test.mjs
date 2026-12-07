import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

import { stripTypeScriptTypes } from "node:module";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");

const clientSrc = fs.readFileSync(path.join(rootDir, "frontend/src/tauri/client.ts"), "utf8");
const clientJs = stripTypeScriptTypes(
    clientSrc
        .replace(/^import\s+type\s+.*?;?\r?\n/gm, "")
        .replace(/^import\s+\{[^}]+\}\s+from\s+"@tauri-apps\/api\/[^"]+";?\r?\n/gm, "")
).replace(/^export\s+/gm, "")
    + "\n;Object.assign(globalThis, { ipcSend, ipcInvoke, ipcOn, writeSecureJson });";
const mainRsSrc = fs.readFileSync(path.join(rootDir, "src-tauri/src/main.rs"), "utf8");
const commandsDir = path.join(rootDir, "src-tauri/src/commands");
const commandsRsSrc = fs.readdirSync(commandsDir)
    .filter((f) => f.endsWith(".rs"))
    .map((f) => fs.readFileSync(path.join(commandsDir, f), "utf8"))
    .join("\n");

function extractSetStrings(source, constName) {
    const re = new RegExp(`const\\s+${constName}\\s*=\\s*new\\s+Set(?:<[^>]+>)?\\(\\[([\\s\\S]*?)\\]\\)`);
    const match = source.match(re);
    assert.ok(match, `Could not find ${constName} in tauri/client.ts`);
    return [...match[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

test("Contract: every VALID_SEND_CHANNELS maps to a registered typed Rust command", () => {
    const sendChannels = extractSetStrings(clientSrc, "VALID_SEND_CHANNELS");
    assert.ok(sendChannels.length > 0);
    const typedSendBlockMatch = clientSrc.match(/const\s+TYPED_SEND_COMMANDS[\s\S]*?=\s*\{([\s\S]*?)\};/);
    assert.ok(typedSendBlockMatch, "Could not find TYPED_SEND_COMMANDS in tauri/client.ts");
    const typedSendBlock = typedSendBlockMatch[1];

    for (const ch of sendChannels) {
        const entryMatch = typedSendBlock.match(
            new RegExp(`"${ch}"\\s*:\\s*\\([^)]*\\)\\s*=>\\s*tauriInvoke\\("([a-zA-Z0-9_]+)"`)
        );
        assert.ok(entryMatch, `Send channel "${ch}" in VALID_SEND_CHANNELS is missing from TYPED_SEND_COMMANDS`);
        const cmd = entryMatch[1];
        assert.ok(
            mainRsSrc.includes(`commands::${cmd}`),
            `Tauri command "${cmd}" for send channel "${ch}" is not registered in main.rs generate_handler!`
        );
        assert.ok(
            commandsRsSrc.includes(`pub async fn ${cmd}`) || commandsRsSrc.includes(`pub fn ${cmd}`),
            `Tauri command "${cmd}" for send channel "${ch}" is not defined in commands/`
        );
    }
});

test("Contract: every VALID_INVOKE_CHANNELS maps to a registered typed Rust command", () => {
    const invokeChannels = extractSetStrings(clientSrc, "VALID_INVOKE_CHANNELS");
    for (const ch of invokeChannels) {
        assert.ok(
            clientSrc.includes(`"${ch}":`),
            `Invoke channel "${ch}" in VALID_INVOKE_CHANNELS is missing from TYPED_COMMANDS / TYPED_FS_COMMANDS`
        );
    }

    const invokedCmds = [...new Set([...clientSrc.matchAll(/tauriInvoke\("([a-zA-Z0-9_]+)"/g)].map((m) => m[1]))];
    assert.ok(invokedCmds.length > 0);
    for (const cmd of invokedCmds) {
        assert.ok(
            mainRsSrc.includes(`commands::${cmd}`),
            `Tauri command "${cmd}" invoked in tauri/client.ts is not registered in main.rs generate_handler!`
        );
        assert.ok(
            commandsRsSrc.includes(`pub async fn ${cmd}`) || commandsRsSrc.includes(`pub fn ${cmd}`),
            `Tauri command "${cmd}" is not defined in commands/`
        );
    }
});

test("Contract: every VALID_RECEIVE_CHANNELS is emitted by Rust backend", () => {
    const receiveChannels = extractSetStrings(clientSrc, "VALID_RECEIVE_CHANNELS");
    const rustFiles = [];
    const walk = (dir) => {
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
            const full = path.join(dir, entry.name);
            if (entry.isDirectory()) walk(full);
            else if (entry.name.endsWith(".rs")) rustFiles.push(fs.readFileSync(full, "utf8"));
        }
    };
    walk(path.join(rootDir, "src-tauri/src"));
    const allRust = rustFiles.join("\n");

    for (const ch of receiveChannels) {
        assert.ok(
            allRust.includes(`"${ch}"`),
            `Receive channel "${ch}" in tauri/client.ts is never emitted in src-tauri/src/`
        );
    }
});

test("Bridge sandbox & allowlist enforcement in mocked Tauri WebView", async () => {
    const calls = [];
    const listeners = new Map();
    const sandbox = {
        navigator: { userAgent: "Windows", hardwareConcurrency: 8 },
        TextEncoder,
        TextDecoder,
        Uint8Array,
        ArrayBuffer,
        DataView,
        BigInt,
        Map,
        Set,
        Promise,
        Error,
        TypeError,
        RangeError,
        Math,
        Number,
        String,
        Object,
        Array,
        btoa: (s) => Buffer.from(s, "binary").toString("base64"),
        atob: (s) => Buffer.from(s, "base64").toString("binary"),
        window: null
    };
    sandbox.window = sandbox;
    sandbox.__GENS_BOOT__ = {
        appData: "C:\\Users\\Test\\AppData\\Roaming",
        platform: "win32",
        arch: "x64",
        version: "2.0.0",
        homedir: "C:\\Users\\Test",
        username: "Test",
        hostname: "PC",
        tempdir: "C:\\Temp",
        totalmem: 16 * 1024 ** 3,
        freemem: 8 * 1024 ** 3,
        cpuCount: 8,
        isAutoLaunch: false,
        isAppImage: false
    };
    sandbox.invoke = async (cmd, args) => {
        calls.push({ cmd, args });
        return { ok: true, data: null };
    };
    sandbox.convertFileSrc = (p) => `asset://localhost/${encodeURIComponent(p)}`;
    sandbox.listen = async (ev, cb) => {
        listeners.set(ev, cb);
        return () => listeners.delete(ev);
    };

    sandbox.exports = {};
    vm.runInNewContext(clientJs, sandbox);

    // 1. Disallowed send/invoke/on channels must be blocked (silently ignored for send/on, rejected for invoke)
    sandbox.ipcSend("evil-channel", {});
    assert.equal(calls.length, 0, "Disallowed send channel must not invoke Tauri");
    await assert.rejects(() => sandbox.ipcInvoke("evil-invoke", {}), /non autorisé|Canal/i);
    sandbox.ipcOn("evil-event", () => {});
    assert.equal(listeners.size, 0, "Disallowed receive channel must not register listener");

    // 2. writeSecureJson must reject arbitrary files outside allowlist
    await assert.rejects(
        () => sandbox.writeSecureJson("C:\\Users\\Test\\AppData\\Roaming\\GensLauncher\\settings.json", {}),
        /Accès refusé/
    );

    // 3. Valid send & invoke forward cleanly to typed Tauri commands
    sandbox.ipcSend("hide-window");
    assert.equal(calls[0].cmd, "cmd_hide_window");

    await sandbox.ipcInvoke("check-internet");
    assert.equal(calls[1].cmd, "cmd_check_internet");
});
