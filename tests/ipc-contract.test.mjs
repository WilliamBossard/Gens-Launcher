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
const clientJs = stripTypeScriptTypes(clientSrc.replace(/^import\s+type\s+.*?;?\r?\n/gm, "")).replace(/^export\s+/gm, "")
    + "\n;Object.assign(globalThis, { ipcSend, ipcInvoke, ipcOn, writeSecureJson });";
const mainRsSrc = fs.readFileSync(path.join(rootDir, "src-tauri/src/main.rs"), "utf8");
const commandsRsSrc = fs.readFileSync(path.join(rootDir, "src-tauri/src/commands.rs"), "utf8");

function extractSetStrings(source, constName) {
    const re = new RegExp(`const\\s+${constName}\\s*=\\s*new\\s+Set(?:<[^>]+>)?\\(\\[([\\s\\S]*?)\\]\\)`);
    const match = source.match(re);
    assert.ok(match, `Could not find ${constName} in tauri/client.ts`);
    return [...match[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

test("Contract: every VALID_SEND_CHANNELS is handled in main.rs ipc_send", () => {
    const sendChannels = extractSetStrings(clientSrc, "VALID_SEND_CHANNELS");
    assert.ok(sendChannels.length > 0);
    for (const ch of sendChannels) {
        assert.ok(
            mainRsSrc.includes(`"${ch}"`),
            `Send channel "${ch}" in tauri-bridge.js is missing from main.rs ipc_send`
        );
    }
});

test("Contract: every non-fs VALID_INVOKE_CHANNELS maps to a registered Rust command", () => {
    const invokeChannels = extractSetStrings(clientSrc, "VALID_INVOKE_CHANNELS");
    const nonFs = invokeChannels.filter((c) => !c.startsWith("fs:"));
    for (const ch of nonFs) {
        assert.ok(
            clientSrc.includes(`"${ch}":`),
            `Invoke channel "${ch}" in VALID_INVOKE_CHANNELS is missing from TYPED_COMMANDS`
        );
    }

    const invokedCmds = [...new Set([...clientSrc.matchAll(/tauriInvoke\("([a-zA-Z0-9_]+)"/g)].map((m) => m[1]))];
    assert.ok(invokedCmds.length > 0);
    for (const cmd of invokedCmds) {
        if (cmd === "ipc_send") {
            assert.ok(mainRsSrc.includes("ipc_send"), "ipc_send missing from main.rs");
            continue;
        }
        assert.ok(
            mainRsSrc.includes(`commands::${cmd}`),
            `Tauri command "${cmd}" invoked in tauri-bridge.js is not registered in main.rs generate_handler!`
        );
        assert.ok(
            commandsRsSrc.includes(`pub async fn ${cmd}`) || commandsRsSrc.includes(`pub fn ${cmd}`),
            `Tauri command "${cmd}" is not defined in commands.rs`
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
            `Receive channel "${ch}" in tauri-bridge.js is never emitted in src-tauri/src/`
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
    sandbox.__TAURI__ = {
        core: {
            invoke: async (cmd, args) => {
                calls.push({ cmd, args });
                return { ok: true, data: null };
            },
            convertFileSrc: (p) => `asset://localhost/${encodeURIComponent(p)}`
        },
        event: {
            listen: async (ev, cb) => {
                listeners.set(ev, cb);
                return () => listeners.delete(ev);
            }
        }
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

    // 3. Valid send & invoke forward cleanly to Tauri
    sandbox.ipcSend("hide-window");
    assert.equal(calls[0].cmd, "ipc_send");
    assert.equal(calls[0].args.channel, "hide-window");

    await sandbox.ipcInvoke("check-internet");
    assert.equal(calls[1].cmd, "cmd_check_internet");
});
