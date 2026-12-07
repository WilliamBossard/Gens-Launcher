import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");
const horizonModRs = fs.readFileSync(path.join(rootDir, "src-tauri/src/horizon/mod.rs"), "utf8");
const cloudActionsTs = fs.readFileSync(path.join(rootDir, "frontend/src/ui/cloudActions.ts"), "utf8");
const cloudUiTs = fs.readFileSync(path.join(rootDir, "frontend/src/ui/CloudUI.ts"), "utf8");
const frontendCloudSrc = cloudActionsTs + "\n" + cloudUiTs;

const siblingHorizonDir = process.env.GENS_HORIZON_DIR
    ? path.resolve(process.env.GENS_HORIZON_DIR)
    : path.resolve(rootDir, "../Gens-Horizon");
const hasSiblingHorizon = fs.existsSync(path.join(siblingHorizonDir, "main.go"));

function extractRustArray(source, constName) {
    const re = new RegExp(`const\\s+${constName}[^=]*=\\s*&\\[([\\s\\S]*?)\\];`);
    const match = source.match(re);
    assert.ok(match, `Could not find ${constName} in src-tauri/src/horizon/mod.rs`);
    return [...match[1].matchAll(/"([^"]+)"/g)].map((m) => m[1]);
}

test("Horizon Contract: Rust CLI whitelist commands are valid and supported by Go engine", () => {
    const publicCmds = extractRustArray(horizonModRs, "ALLOWED_PUBLIC_COMMANDS");
    const internalCmds = extractRustArray(horizonModRs, "ALLOWED_INTERNAL_COMMANDS");
    assert.ok(publicCmds.length >= 10, "ALLOWED_PUBLIC_COMMANDS should list core Horizon commands");
    assert.ok(internalCmds.includes("--set-e2e-key"));
    assert.ok(internalCmds.includes("--get-e2e-key"));

    if (!hasSiblingHorizon) return;

    const goMain = fs.readFileSync(path.join(siblingHorizonDir, "main.go"), "utf8");
    const goLogin = fs.readFileSync(path.join(siblingHorizonDir, "operations/login.go"), "utf8");
    const goCombined = goMain + "\n" + goLogin;

    for (const cmd of [...publicCmds, ...internalCmds]) {
        if (cmd === "--logout") continue; // Handled directly by Rust disconnect_horizon / optional flag
        assert.ok(
            goCombined.includes(`"${cmd}"`),
            `Rust whitelisted Horizon command "${cmd}" is not handled in Gens-Horizon/main.go`
        );
    }
});

test("Horizon Contract: Frontend handles core Horizon JSON message types", () => {
    const requiredFrontendTypes = [
        "PROGRESS",
        "SUCCESS",
        "ERROR",
        "INFO",
        "CHECK_RESULT",
        "CLOUD_LIST",
        "ROLLBACK_LIST",
        "QUOTA",
    ];

    for (const msgType of requiredFrontendTypes) {
        assert.ok(
            frontendCloudSrc.includes(`"${msgType}"`),
            `Frontend CloudUI/cloudActions must handle Horizon message type "${msgType}"`
        );
    }

    if (!hasSiblingHorizon) return;

    const goFiles = [];
    const walkGo = (dir) => {
        for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
            const full = path.join(dir, entry.name);
            if (entry.isDirectory()) walkGo(full);
            else if (entry.name.endsWith(".go") && !entry.name.endsWith("_test.go")) {
                goFiles.push(fs.readFileSync(full, "utf8"));
            }
        }
    };
    walkGo(siblingHorizonDir);
    const allGo = goFiles.join("\n");

    for (const msgType of requiredFrontendTypes) {
        assert.ok(
            allGo.includes(`"${msgType}"`),
            `Horizon Go engine does not emit expected message type "${msgType}"`
        );
    }
});
