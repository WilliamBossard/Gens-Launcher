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
const tauriDir = path.join(frontendDir, "src/tauri");
const clientSrc = ["core.ts", "path.ts", "fs.ts", "system.ts", "security.ts", "api.ts", "client.ts"]
    .map((f) => fs.readFileSync(path.join(tauriDir, f), "utf8"))
    .join("\n");
const clientJs = stripTypeScriptTypes(
    clientSrc
        .replace(/^import\s+type\s+.*?;?\r?\n/gm, "")
        .replace(/^import\s+[\s\S]*?from\s+["'][^"']+["'];?\r?\n/gm, "")
        .replace(/^export\s+\{[^}]*\}\s+from\s+["'][^"']+["'];?\r?\n/gm, "")
).replace(/^export\s+/gm, "")
    + "\n;Object.assign(globalThis, { ipcOn, appApi, archiveApi, authApi, gameApi, horizonApi, instanceApi, javaApi, modApi, updaterApi, fsUtils, pathUtils, osUtils, writeSecureJson, readSecureJson, toolsUtils, nbtUtils, clipboardUtils, shellUtils, dialogUtils, getBootInfo, getFilePath, copyImageToSandbox, copyFileToSandbox, initPathToFileUrl });";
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

    const htmlSources = [indexHtml];
    const partialsDir = path.join(frontendDir, "partials");
    if (fs.existsSync(partialsDir)) {
        const collectHtml = (dir) => {
            for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
                const full = path.join(dir, entry.name);
                if (entry.isDirectory()) collectHtml(full);
                else if (entry.name.endsWith(".html")) htmlSources.push(fs.readFileSync(full, "utf8"));
            }
        };
        collectHtml(partialsDir);
    }

    for (const src of htmlSources) {
        for (const m of src.matchAll(/data-i18n="([^"]+)"/g)) {
            const key = m[1];
            assert.ok(enKeys.has(key), `data-i18n="${key}" in HTML is missing from en.json`);
            assert.ok(frKeys.has(key), `data-i18n="${key}" in HTML is missing from fr.json`);
        }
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

test("E2E Frontend: tauri/client.ts exposes 100% of expected helpers and namespaces", () => {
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
        invoke: async () => null,
        convertFileSrc: (p) => `asset://localhost/${encodeURIComponent(p)}`,
        listen: async () => () => {}
    };
    sandbox.window = sandbox;
    sandbox.exports = {};
    vm.runInNewContext(clientJs, sandbox, { filename: "client.ts" });

    const requiredHelpers = [
        "ipcOn", "appApi", "archiveApi", "authApi", "gameApi", "horizonApi",
        "instanceApi", "javaApi", "modApi", "updaterApi", "fsUtils", "pathUtils", "osUtils",
        "writeSecureJson", "readSecureJson", "toolsUtils", "nbtUtils",
        "clipboardUtils", "shellUtils", "dialogUtils", "getBootInfo",
        "getFilePath", "copyImageToSandbox", "copyFileToSandbox", "initPathToFileUrl"
    ];
    for (const key of requiredHelpers) {
        assert.ok(sandbox[key] !== undefined, `client.ts helper ${key} is missing`);
    }

    const requiredFs = [
        "readFile", "readTail", "writeFile", "readdir", "stat",
        "mkdir", "rm", "unlink", "rename", "cp", "copyFile", "exists"
    ];
    for (const fn of requiredFs) {
        assert.equal(typeof sandbox.fsUtils[fn], "function", `fsUtils.${fn} must be a function`);
    }

    const requiredPath = ["join", "dirname", "basename", "extname", "resolve"];
    for (const fn of requiredPath) {
        assert.equal(typeof sandbox.pathUtils[fn], "function", `pathUtils.${fn} must be a function`);
    }

    assert.equal(typeof sandbox.writeSecureJson, "function");
    assert.equal(typeof sandbox.readSecureJson, "function");
    assert.equal(typeof sandbox.clipboardUtils.writeText, "function");
    assert.equal(typeof sandbox.shellUtils.openExternal, "function");
    assert.equal(typeof sandbox.shellUtils.openPath, "function");
    assert.equal(typeof sandbox.shellUtils.showItemInFolder, "function");
    assert.equal(typeof sandbox.dialogUtils.openFile, "function");
});
