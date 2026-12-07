import { store } from "../store.js";
import { escapeHTML, existsSafe, safeDir, safeWriteJSONAsync, showCustomConfirm, showToast, t, yieldUI } from "../utils";
import { fsUtils, ipcInvoke, pathUtils } from "../tauri/client";

let _deleteMod: (...args: any[]) => any = () => {};
export function deleteMod(...args: any[]): any {
    return _deleteMod(...args);
}
let _filterLocalMods: (...args: any[]) => any = () => {};
export function filterLocalMods(...args: any[]): any {
    return _filterLocalMods(...args);
}
let _renderModsManager: (...args: any[]) => any = () => {};
export function renderModsManager(...args: any[]): any {
    return _renderModsManager(...args);
}
let _toggleMod: (...args: any[]) => any = () => {};
export function toggleMod(...args: any[]): any {
    return _toggleMod(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

interface ModCacheEntry {
    key: string;
    provided?: string[];
    reqs?: string[];
}

export function setup(): void {
    let modCacheObj: Record<string, ModCacheEntry> | null = null;
    let cacheChanged = false;

    async function loadModCache(): Promise<void> {
        if (modCacheObj) return;
        try {
            const cacheFile = path.join(store.dataDir, "mods_cache.json");
            if (await existsSafe(cacheFile)) {
                const txt = await fs.promises.readFile(cacheFile, "utf8");
                modCacheObj = JSON.parse(txt);
            } else {
                modCacheObj = {};
            }
        } catch (_) {
            modCacheObj = {};
        }
    }

    async function saveModCache(): Promise<void> {
        if (!cacheChanged || !modCacheObj) return;
        try {
            const cacheFile = path.join(store.dataDir, "mods_cache.json");
            await safeWriteJSONAsync(cacheFile, modCacheObj);
            cacheChanged = false;
        } catch (_) {}
    }

    async function getModWarnings(inst: any): Promise<Record<string, string[]>> {
        await loadModCache();
        const modsPath = path.join(store.instancesRoot, safeDir(inst.name), "mods");
        const provided = new Set<string>(["minecraft", "java", "fabricloader", "forge", "quilt", "quilt_loader", "fabric"]);
        const reqs: Record<string, string[]> = {};
        if (!(await existsSafe(modsPath))) return {};
        const allFiles = await fs.promises.readdir(modsPath);
        const files = allFiles.filter((f: string) => f.endsWith(".jar") || f.endsWith(".jar.disabled"));

        if (modCacheObj) {
            const activeFileSet = new Set(files);
            for (const key of Object.keys(modCacheObj)) {
                if (path.dirname(key) === modsPath && !activeFileSet.has(path.basename(key))) {
                    delete modCacheObj[key];
                    cacheChanged = true;
                }
            }
        }

        const pendingZipReads: Array<{ f: string; fullPath: string; fileKey: string }> = [];
        const STAT_BATCH_SIZE = 16;
        for (let i = 0; i < files.length; i += STAT_BATCH_SIZE) {
            const statChunk = files.slice(i, i + STAT_BATCH_SIZE);
            await Promise.all(
                statChunk.map(async (f: string) => {
                    try {
                        const fullPath = path.join(modsPath, f);
                        const stat = await fsUtils.stat(fullPath);
                        const isDir = typeof stat.isDirectory === "function" ? stat.isDirectory() : Boolean(stat.isDirectory);
                        if (isDir) return;

                        const time = stat.mtimeMs || (stat.mtime ? new Date(stat.mtime).getTime() : 0);
                        const fileKey = "v2_" + f + "_" + stat.size + "_" + time;

                        if (modCacheObj?.[fullPath] && modCacheObj[fullPath].key === fileKey) {
                            const cached = modCacheObj[fullPath];
                            if (cached.provided) {
                                cached.provided.forEach((p) => provided.add(String(p).toLowerCase()));
                            }
                            if (cached.reqs) reqs[f] = cached.reqs;
                            return;
                        }
                        pendingZipReads.push({ f, fullPath, fileKey });
                    } catch (_) {}
                }),
            );
        }

        const BATCH_SIZE = 32;
        for (let i = 0; i < pendingZipReads.length; i += BATCH_SIZE) {
            const batch = pendingZipReads.slice(i, i + BATCH_SIZE);
            try {
                const batchRes = await ipcInvoke("read-zip-text-batch", {
                    items: batch.map((b) => b.fullPath),
                    entryNames: ["fabric.mod.json", "quilt.mod.json", "META-INF/mods.toml"],
                });
                const resultsMap = batchRes?.success && batchRes.results ? batchRes.results : {};
                for (const { f, fullPath, fileKey } of batch) {
                    try {
                        const res = resultsMap[fullPath];
                        const fileProvided: string[] = [];
                        let fileReqs: string[] = [];
                        if (res?.success && res.text) {
                            if (res.file.endsWith(".json")) {
                                const json = JSON.parse(res.text);
                                if (json.id) fileProvided.push(json.id);
                                if (Array.isArray(json.provides)) json.provides.forEach((p: string) => fileProvided.push(p));
                                if (json.depends) fileReqs = Object.keys(json.depends);
                            } else if (res.file.endsWith(".toml")) {
                                const idMatch = res.text.match(/modId\s*=\s*"([^"]+)"/);
                                if (idMatch) fileProvided.push(idMatch[1]);
                                let inDepBlock = false;
                                for (const rawLine of res.text.split(/\r?\n/)) {
                                    const line = rawLine.trim();
                                    if (line.startsWith("[")) {
                                        inDepBlock = /^\[\[dependencies\.[^\]]+\]\]/.test(line);
                                        continue;
                                    }
                                    if (inDepBlock) {
                                        const depMatch = line.match(/^modId\s*=\s*"([^"]+)"/);
                                        if (depMatch) {
                                            fileReqs.push(depMatch[1]);
                                            inDepBlock = false;
                                        }
                                    }
                                }
                            }
                        }

                        if (modCacheObj) {
                            modCacheObj[fullPath] = { key: fileKey, provided: fileProvided, reqs: fileReqs };
                        }
                        cacheChanged = true;

                        fileProvided.forEach((p) => provided.add(String(p).toLowerCase()));
                        if (fileReqs.length > 0) reqs[f] = fileReqs;
                    } catch (_) {}
                }
            } catch (_) {}
            await yieldUI();
        }

        await saveModCache();

        const BUILTIN_DEPS = new Set([
            "minecraft",
            "java",
            "fabricloader",
            "fabric",
            "quilt_loader",
            "quiltloader",
            "forge",
            "neoforge",
            "javafml",
        ]);
        const warnings: Record<string, string[]> = {};
        for (const f in reqs) {
            reqs[f].forEach((reqId) => {
                const cleanId = reqId.toLowerCase();
                if (
                    !provided.has(cleanId) &&
                    !BUILTIN_DEPS.has(cleanId) &&
                    !cleanId.startsWith("fabric-") &&
                    !cleanId.startsWith("quilt_") &&
                    !cleanId.startsWith("forge:") &&
                    !["commonnetworking", "architectury", "midnightlib"].includes(cleanId)
                ) {
                    if (!warnings[f]) warnings[f] = [];
                    warnings[f].push(reqId);
                }
            });
        }
        return warnings;
    }

    _renderModsManager = async () => {
        const modsListDiv = document.getElementById("mods-list");
        if (!modsListDiv) return;
        const savedScroll = modsListDiv.scrollTop;
        const instIdx = store.selectedInstanceIdx;
        if (instIdx === null) return;
        const inst = store.allInstances[instIdx];
        if (!inst) return;
        const modsPath = path.join(store.instancesRoot, safeDir(inst.name), "mods");
        if (!(await existsSafe(modsPath))) await fs.promises.mkdir(modsPath, { recursive: true });
        const allFiles = await fs.promises.readdir(modsPath);
        const files = allFiles.filter((f: string) => f.endsWith(".jar") || f.endsWith(".jar.disabled"));

        const hasMods = files.length > 0;

        function renderUI(warnings: Record<string, string[]> = {}): void {
            let htmlBuilder = "";
            files.forEach((f: string) => {
                const isEnabled = !f.endsWith(".disabled");
                const displayName = escapeHTML(f.replace(".disabled", ""));
                const stateClass = isEnabled ? "item-enabled" : "item-disabled";
                let warningHtml = "";
                if (warnings[f] && isEnabled) {
                    warningHtml = `<div class="mod-dep-warning">⚠ ${t("msg_warn_deps", "Dépendance manquante potentielle : ")} ${escapeHTML(warnings[f].join(", "))}</div>`;
                }
                htmlBuilder += `
                <div class="mod-item mod-item-col" data-mod-file="${escapeHTML(f)}" data-search-text="${escapeHTML(f.toLowerCase())}">
                    <div class="mod-item-row">
                        <span class="item-name-col ${stateClass}">${displayName}</span>
                        <div class="mod-item-actions">
                            <input type="checkbox" ${isEnabled ? "checked" : ""} title="${t("lbl_toggle_enable", "Activer/Désactiver")}">
                            <button class="btn-secondary mod-delete-btn item-delete-btn" title="${t("lbl_delete_permanent", "Supprimer définitivement")}">X</button>
                        </div>
                    </div>
                    ${warningHtml}
                </div>`;
            });
            if (hasMods) {
                if (modsListDiv) {
                    modsListDiv.innerHTML = htmlBuilder;
                    modsListDiv.querySelectorAll(".mod-item[data-mod-file]").forEach((item) => {
                        const htmlItem = item as HTMLElement;
                        const filename = htmlItem.dataset.modFile;
                        if (!filename) return;
                        htmlItem.querySelector('input[type="checkbox"]')?.addEventListener("change", (e) => {
                            const target = e.target as HTMLInputElement;
                            toggleMod(filename, target.checked);
                        });
                        htmlItem.querySelector(".mod-delete-btn")?.addEventListener("click", () => deleteMod(filename));
                    });
                }
                filterLocalMods();
            } else if (modsListDiv) {
                modsListDiv.innerHTML = `<div class="u-s224">${t("msg_no_mods", "Aucun mod local installé.")}</div>`;
            }
            if (modsListDiv) modsListDiv.scrollTop = savedScroll;
        }

        renderUI();

        if (hasMods) {
            getModWarnings(inst).then((warnings) => {
                const tabMods = document.getElementById("tab-mods");
                if (store.selectedInstanceIdx === instIdx && tabMods && tabMods.classList.contains("active")) {
                    renderUI(warnings);
                }
            });
        }
    };

    _filterLocalMods = () => {
        const input = document.getElementById("local-mod-search") as HTMLInputElement | null;
        const filter = input ? input.value.toLowerCase() : "";
        const items = document.querySelectorAll("#mods-list .mod-item");
        items.forEach((item) => {
            const htmlItem = item as HTMLElement;
            const text = htmlItem.dataset.searchText ?? (htmlItem.textContent || "").toLowerCase();
            htmlItem.style.display = text.includes(filter) ? "flex" : "none";
        });
    };

    _toggleMod = async (filename: string, isEnabled: boolean) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const modsPath = path.join(store.instancesRoot, safeDir(inst.name), "mods");
        const resolvedModsRoot = path.resolve(modsPath);
        const safeName = path.basename(String(filename || ""));
        const srcPath = path.resolve(modsPath, safeName);
        const destName = isEnabled ? safeName.replace(".disabled", "") : safeName + ".disabled";
        const destPath = path.resolve(modsPath, destName);
        if (path.dirname(srcPath) !== resolvedModsRoot || path.dirname(destPath) !== resolvedModsRoot) return;
        await fs.promises.rename(srcPath, destPath);
        renderModsManager();
    };

    _deleteMod = async (filename: string) => {
        if (
            await showCustomConfirm(
                t("msg_delete_confirm", "Voulez-vous vraiment supprimer ce fichier ?") + "\n(" + filename + ")",
                true,
            )
        ) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const modsPath = path.join(store.instancesRoot, safeDir(inst.name), "mods");
            const resolvedModsRoot = path.resolve(modsPath);
            try {
                const filePath = path.resolve(modsPath, path.basename(String(filename || "")));
                if (path.dirname(filePath) !== resolvedModsRoot) return;
                if (await existsSafe(filePath)) {
                    await fs.promises.unlink(filePath);
                    showToast(t("msg_mod_deleted", "Mod supprimé !"), "success");
                    renderModsManager();
                }
            } catch (_) {
                showToast(t("msg_err_delete", "Erreur lors de la suppression."), "error");
            }
        }
    };
}
