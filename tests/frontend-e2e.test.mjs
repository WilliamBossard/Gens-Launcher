import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

import { stripTypeScriptTypes } from "node:module";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");
const frontendDir = path.join(rootDir, "frontend");

const indexHtml = fs.readFileSync(path.join(frontendDir, "index.html"), "utf8");
const bridgeSrc = fs.readFileSync(path.join(frontendDir, "src/tauri/bridge.ts"), "utf8");
const bridgeJs = stripTypeScriptTypes(bridgeSrc.replace(/^import\s+type\s+.*?;?\r?\n/gm, ""));
const enLocale = JSON.parse(fs.readFileSync(path.join(frontendDir, "src/locales/en.json"), "utf8"));
const frLocale = JSON.parse(fs.readFileSync(path.join(frontendDir, "src/locales/fr.json"), "utf8"));

test("E2E Frontend: index.html has strict CSP and valid local assets", () => {
    assert.match(indexHtml, /<title>Gens Launcher<\/title>/);

    const cspMatch = indexHtml.match(/http-equiv="Content-Security-Policy"\s+content="([^"]+)"/i);
    assert.ok(cspMatch, "CSP meta tag missing from index.html");
    const csp = cspMatch[1];
    assert.ok(csp.includes("default-src 'self'"), "CSP must enforce default-src 'self'");
    assert.ok(csp.includes("script-src 'self'"), "CSP must enforce script-src 'self'");
    assert.ok(csp.includes("object-src 'none'"), "CSP must enforce object-src 'none'");
    assert.ok(!csp.includes("unsafe-inline"), "CSP must not allow unsafe-inline");
    assert.ok(!csp.includes("unsafe-eval"), "CSP must not allow unsafe-eval");

    for (const m of indexHtml.matchAll(/<(?:script[^>]+src|link[^>]+href)="([^"]+)"/gi)) {
        const ref = m[1];
        if (/^(https?:|data:|#)/i.test(ref)) continue;
        const resolved = path.resolve(frontendDir, ref);
        assert.ok(
            fs.existsSync(resolved),
            `Local asset "${ref}" referenced in index.html does not exist at ${resolved}`
        );
    }
});

test("E2E Frontend: locale files (en.json & fr.json) have 100% key parity and cover index.html", () => {
    const enKeys = new Set(Object.keys(enLocale));
    const frKeys = new Set(Object.keys(frLocale));

    const missingInFr = [...enKeys].filter((k) => !frKeys.has(k));
    const missingInEn = [...frKeys].filter((k) => !enKeys.has(k));
    assert.deepEqual(missingInFr, [], `Keys in en.json missing from fr.json: ${missingInFr.join(", ")}`);
    assert.deepEqual(missingInEn, [], `Keys in fr.json missing from en.json: ${missingInEn.join(", ")}`);

    for (const m of indexHtml.matchAll(/data-i18n="([^"]+)"/g)) {
        const key = m[1];
        assert.ok(enKeys.has(key), `data-i18n="${key}" in index.html is missing from en.json`);
        assert.ok(frKeys.has(key), `data-i18n="${key}" in index.html is missing from fr.json`);
    }
});

test("E2E Frontend: zero Electron or Node.js runtime leftovers in frontend/", () => {
    const forbidden = [/\brequire\s*\(/, /\bprocess\.env\b/, /\b__dirname\b/, /from\s+["']electron["']/];
    const walk = (dir) => {
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
            const full = path.join(dir, entry.name);
            if (entry.isDirectory()) {
                if (entry.name === "node_modules" || entry.name === "dist") continue;
                walk(full);
                continue;
            }
            if (!/\.(js|ts|html)$/.test(entry.name) || entry.name.endsWith(".min.js")) continue;
            const content = fs.readFileSync(full, "utf8");
            for (const pattern of forbidden) {
                assert.equal(
                    pattern.test(content),
                    false,
                    `Forbidden Node/Electron pattern ${pattern} found in ${path.relative(rootDir, full)}`
                );
            }
        }
    };
    walk(frontendDir);
});

test("E2E Frontend: window.api exposes 100% of expected namespaces and methods", () => {
    const sandbox = {
        navigator: { userAgent: "Windows", hardwareConcurrency: 8 },
        TextEncoder,
        TextDecoder,
        Uint8Array,
        ArrayBuffer,
        Buffer,
        __GENS_BOOT__: {
            appData: "C:\\Users\\test\\AppData\\Roaming",
            platform: "win32",
            arch: "x64",
            version: "2.0.0",
            homedir: "C:\\Users\\test",
            username: "test",
            hostname: "localhost",
            tempdir: "C:\\Temp",
            totalmem: 16 * 1024 * 1024 * 1024,
            freemem: 8 * 1024 * 1024 * 1024,
            cpuCount: 8,
            isAutoLaunch: false,
            isAppImage: false
        },
        __TAURI__: {
            core: {
                invoke: async () => null,
                convertFileSrc: (p) => `asset://localhost/${encodeURIComponent(p)}`
            },
            event: {
                listen: async () => () => {}
            }
        }
    };
    sandbox.window = sandbox;
    sandbox.exports = {};
    vm.runInNewContext(bridgeJs, sandbox, { filename: "bridge.ts" });

    const api = sandbox.window.api;
    assert.ok(api, "window.api should be initialized");

    const requiredTopLevel = [
        "send", "invoke", "on", "fs", "path", "os", "security",
        "tools", "nbt", "clipboard", "shell", "dialog",
        "getFilePath", "copyImageToSandbox", "copyFileToSandbox",
        "appData", "platform", "arch", "version"
    ];
    for (const key of requiredTopLevel) {
        assert.ok(key in api && api[key] !== undefined, `window.api.${key} is missing`);
    }

    const requiredFsPromises = [
        "readFile", "readTail", "writeFile", "readdir", "stat",
        "mkdir", "rm", "unlink", "rename", "cp", "copyFile", "exists"
    ];
    for (const fn of requiredFsPromises) {
        assert.equal(typeof api.fs.promises[fn], "function", `window.api.fs.promises.${fn} must be a function`);
    }

    const requiredPath = ["join", "dirname", "basename", "extname", "resolve"];
    for (const fn of requiredPath) {
        assert.equal(typeof api.path[fn], "function", `window.api.path.${fn} must be a function`);
    }

    assert.equal(typeof api.security.writeJSON, "function");
    assert.equal(typeof api.security.readJSON, "function");
    assert.equal(typeof api.clipboard.writeText, "function");
    assert.equal(typeof api.shell.openExternal, "function");
    assert.equal(typeof api.shell.openPath, "function");
    assert.equal(typeof api.shell.showItemInFolder, "function");
    assert.equal(typeof api.dialog.openFile, "function");
});
