import { store } from "../store.js";
import { escapeHTML, existsSafe, hideLoading, safeDir, showCustomConfirm, showLoading, showToast, t, yieldUI } from "../utils";
import { renderProgressiveList } from "../ui/components/VirtualList";
import { closeManagedModal, openManagedModal } from "../ui/ModalManager";
import { archiveApi, fsUtils, getBootInfo, nbtUtils, osUtils, pathUtils } from "../tauri/client";
import { deleteWorldDatapack, listWorldDatapacks, toggleWorldDatapack } from "./datapacks";

let _backupSingleWorld: (...args: any[]) => any = () => {};
export function backupSingleWorld(...args: any[]): any {
    return _backupSingleWorld(...args);
}
let _closeWorldsModal: (...args: any[]) => any = () => {};
export function closeWorldsModal(...args: any[]): any {
    return _closeWorldsModal(...args);
}
let _copySingleWorld: (...args: any[]) => any = () => {};
export function copySingleWorld(...args: any[]): any {
    return _copySingleWorld(...args);
}
let _deleteSingleWorld: (...args: any[]) => any = () => {};
export function deleteSingleWorld(...args: any[]): any {
    return _deleteSingleWorld(...args);
}
let _importOfficialWorld: (...args: any[]) => any = () => {};
export function importOfficialWorld(...args: any[]): any {
    return _importOfficialWorld(...args);
}
let _openImportMCWorldsModal: (...args: any[]) => any = () => {};
export function openImportMCWorldsModal(...args: any[]): any {
    return _openImportMCWorldsModal(...args);
}
let _openRestoreModal: (...args: any[]) => any = () => {};
export function openRestoreModal(...args: any[]): any {
    return _openRestoreModal(...args);
}
let _openWorldsModal: (...args: any[]) => any = () => {};
export function openWorldsModal(...args: any[]): any {
    return _openWorldsModal(...args);
}
let _restoreWorldBackup: (...args: any[]) => any = () => {};
export function restoreWorldBackup(...args: any[]): any {
    return _restoreWorldBackup(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

export function setup(): void {
    function getMinecraftSavesDir(): string {
        const platform = getBootInfo().platform;
        const os = osUtils;
        if (platform === "win32") {
            return path.join(getBootInfo().appData, ".minecraft", "saves");
        }
        if (platform === "darwin") {
            return path.join(
                os.userInfo().homedir || getBootInfo().appData.replace(/\/Library.*/, ""),
                "Library",
                "Application Support",
                "minecraft",
                "saves",
            );
        }
        return path.join(os.userInfo().homedir || path.join(getBootInfo().appData, ".."), ".minecraft", "saves");
    }

    _openImportMCWorldsModal = async () => {
        const mcDir = getMinecraftSavesDir();
        const listDiv = document.getElementById("mc-worlds-list");
        if (!listDiv) return;
        listDiv.innerHTML = "";
        const modal = document.getElementById("modal-import-mc");
        if (modal) modal.style.display = "flex";
        if (!(await existsSafe(mcDir))) {
            listDiv.innerHTML = `<div class="u-s230">${t("msg_no_mc_worlds", "Aucun monde trouvé dans .minecraft")}</div>`;
            return;
        }
        const files = await fs.promises.readdir(mcDir);
        const folders: string[] = [];
        for (const f of files) {
            const stat = await fs.promises.stat(path.join(mcDir, f));
            const isDir = typeof stat.isDirectory === "function" ? stat.isDirectory() : Boolean(stat.isDirectory);
            if (isDir) folders.push(f);
        }
        if (folders.length === 0) {
            listDiv.innerHTML = `<div class="u-s230">${t("msg_no_mc_worlds", "Aucun monde trouvé dans .minecraft")}</div>`;
            return;
        }
        let html = "";
        folders.forEach((f) => {
            const safeF = escapeHTML(f);
            html += `
            <div class="u-s231">
                <div class="u-s090">${safeF}</div>
                <button class="btn-primary btn-import-world u-s232" data-folder="${safeF}">${t("toolbar_import", "Importer")}</button>
            </div>`;
        });
        listDiv.innerHTML = html;
        listDiv.querySelectorAll(".btn-import-world").forEach((btn) => {
            const htmlBtn = btn as HTMLElement;
            htmlBtn.addEventListener("click", () => {
                if (htmlBtn.dataset.folder) importOfficialWorld(htmlBtn.dataset.folder);
            });
        });
    };

    const safeSegment = (name: string): string => {
        if (typeof name !== "string") return "";
        const base = path.basename(name);
        if (!base || base === "." || base === ".." || base !== name) return "";
        return base;
    };

    _importOfficialWorld = async (folderName: string) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const safeFolder = safeSegment(folderName);
        if (!safeFolder) return;
        const mcDir = path.join(getMinecraftSavesDir(), safeFolder);
        const targetDir = path.join(store.instancesRoot, safeDir(inst.name), "saves", safeFolder);
        showLoading(t("msg_copy", "Copie en cours..."));
        await yieldUI();
        try {
            if (!(await existsSafe(path.dirname(targetDir)))) {
                await fs.promises.mkdir(path.dirname(targetDir), { recursive: true });
            }
            await fs.promises.cp(mcDir, targetDir, { recursive: true });
            showToast(t("msg_world_imported", "Monde importé avec succès !"), "success");
            const modal = document.getElementById("modal-import-mc");
            if (modal) modal.style.display = "none";
            openWorldsModal();
        } catch (e: any) {
            showToast(t("msg_err_sys", "Erreur système : ") + e.message, "error");
        }
        hideLoading();
    };

    _openWorldsModal = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const savesDir = path.join(store.instancesRoot, safeDir(inst.name), "saves");
        const listDiv = document.getElementById("worlds-list");
        if (!listDiv) return;
        listDiv.innerHTML = `<div class="u-s233">${t("msg_loading", "Chargement...")}</div>`;
        openManagedModal("modal-worlds");
        if (!(await existsSafe(savesDir))) {
            listDiv.innerHTML = `<div class="u-s233">${t("msg_no_worlds", "Aucun monde trouvé.")}</div>`;
            return;
        }
        const files = await fs.promises.readdir(savesDir);
        const WORLD_IO_CONCURRENCY = 8;
        const folders: Array<{ f: string; stats: any }> = [];
        for (let i = 0; i < files.length; i += WORLD_IO_CONCURRENCY) {
            const batch = files.slice(i, i + WORLD_IO_CONCURRENCY);
            const stated = await Promise.all(
                batch.map(async (f: string) => {
                    try {
                        const stats = await fs.promises.stat(path.join(savesDir, f));
                        const isDir = typeof stats.isDirectory === "function" ? stats.isDirectory() : Boolean(stats.isDirectory);
                        return isDir ? { f, stats } : null;
                    } catch (_) {
                        return null;
                    }
                }),
            );
            for (const entry of stated) {
                if (entry) folders.push(entry);
            }
        }
        if (folders.length === 0) {
            listDiv.innerHTML = `<div class="u-s233">${t("msg_no_worlds", "Aucun monde trouvé.")}</div>`;
            return;
        }
        const worldCards: string[] = new Array(folders.length);
        for (let i = 0; i < folders.length; i += WORLD_IO_CONCURRENCY) {
            const batch = folders.slice(i, i + WORLD_IO_CONCURRENCY);
            const cards = await Promise.all(
                batch.map(async ({ f, stats }) => {
                    const folderPath = path.join(savesDir, f);
                    let worldName = f;
                    try {
                        const levelDat = path.join(folderPath, "level.dat");
                        if (await existsSafe(levelDat)) {
                            const buffer = await fs.promises.readFile(levelDat);
                            const { parsed } = await nbtUtils.parse(buffer);
                            if (parsed?.value?.Data?.value?.LevelName) {
                                worldName = parsed.value.Data.value.LevelName.value;
                            }
                        }
                    } catch (err: any) {
                        if (err?.code !== "ENOENT") console.error("[GensLauncher] Erreur interceptée: " + err.message);
                    }
                    const created =
                        stats.birthtime.toLocaleDateString() +
                        " " +
                        stats.birthtime.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
                    const modified =
                        stats.mtime.toLocaleDateString() +
                        " " +
                        stats.mtime.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
                    const safeWorldName = escapeHTML(worldName);
                    const safeF = escapeHTML(f);
                    return `
            <div class="u-s234">
                <div class="u-s235">
                    <span class="u-s236">${safeWorldName}</span>
                    <span class="u-s036">${t("lbl_folder", "Dossier : ")}${safeF}</span>
                    <span class="u-s237">${t("lbl_created", "Créé le : ")}${created} | ${t("lbl_played", "Joué le : ")}${modified}</span>
                </div>
                <div class="u-s238">
                    <button class="btn-secondary btn-world-datapacks u-s121" data-folder="${safeF}">${t("btn_datapacks", "Datapacks")}</button>
                    <button class="btn-secondary btn-restore-world u-s239" data-folder="${safeF}">${t("btn_restore", "Restaurer")}</button>
                    <button class="btn-secondary btn-backup-world u-s121" data-folder="${safeF}">${t("btn_world_backup", "Sauvegarder")}</button>
                    <button class="btn-secondary btn-copy-world u-s121" data-folder="${safeF}">${t("btn_world_copy", "Copier")}</button>
                    <button class="btn-secondary btn-delete-world u-s240" data-folder="${safeF}">${t("btn_delete", "Supprimer")}</button>
                </div>
                <div class="world-datapacks-panel is-hidden" data-dp-world="${safeF}"></div>
            </div>`;
                }),
            );
            for (let j = 0; j < cards.length; j++) {
                worldCards[i + j] = cards[j];
            }
        }
        if (!listDiv.dataset.worldsEventsBound) {
            listDiv.dataset.worldsEventsBound = "1";
            listDiv.addEventListener("click", (e) => {
                const target = e.target as HTMLElement | null;
                const btn = target?.closest("button[data-folder]") as HTMLElement | null;
                const folder = btn?.dataset.folder;
                if (!btn || !folder) return;
                if (btn.classList.contains("btn-world-datapacks")) {
                    const card = btn.closest(".u-s234");
                    const panel = card?.querySelector(".world-datapacks-panel") as HTMLElement | null;
                    if (!panel) return;
                    if (!panel.classList.contains("is-hidden")) {
                        panel.classList.add("is-hidden");
                        return;
                    }
                    const renderDpPanel = async () => {
                        const dps: string[] = await listWorldDatapacks(folder);
                        panel.classList.remove("is-hidden");
                        if (dps.length === 0) {
                            panel.innerHTML = `<div class="u-s233">${escapeHTML(t("msg_no_datapacks", "Aucun datapack dans ce monde."))}</div>`;
                            return;
                        }
                        panel.innerHTML = dps
                            .map((dp) => {
                                const enabled = !dp.endsWith(".disabled");
                                const safeDp = escapeHTML(dp);
                                return `<div class="mod-item" data-dp-file="${safeDp}">
                                    <span class="item-name-col ${enabled ? "item-enabled" : "item-disabled"}">${escapeHTML(dp.replace(".disabled", ""))}</span>
                                    <div class="mod-item-actions">
                                        <input type="checkbox" ${enabled ? "checked" : ""} class="dp-toggle-cb">
                                        <button class="btn-secondary item-delete-btn dp-del-btn">X</button>
                                    </div>
                                </div>`;
                            })
                            .join("");
                        panel.querySelectorAll(".dp-toggle-cb").forEach((cb) => {
                            cb.addEventListener("change", async (ev) => {
                                const input = ev.target as HTMLInputElement;
                                const file = (input.closest("[data-dp-file]") as HTMLElement | null)?.dataset.dpFile;
                                if (!file) return;
                                await toggleWorldDatapack(folder, file, input.checked);
                                await renderDpPanel();
                            });
                        });
                        panel.querySelectorAll(".dp-del-btn").forEach((delBtn) => {
                            delBtn.addEventListener("click", async () => {
                                const file = (delBtn.closest("[data-dp-file]") as HTMLElement | null)?.dataset.dpFile;
                                if (!file) return;
                                if (await showCustomConfirm(`${t("msg_delete_confirm", "Supprimer ce datapack ?")} (${file})`, true)) {
                                    await deleteWorldDatapack(folder, file);
                                    await renderDpPanel();
                                }
                            });
                        });
                    };
                    renderDpPanel();
                } else if (btn.classList.contains("btn-restore-world")) openRestoreModal(folder);
                else if (btn.classList.contains("btn-backup-world")) backupSingleWorld(folder);
                else if (btn.classList.contains("btn-copy-world")) copySingleWorld(folder);
                else if (btn.classList.contains("btn-delete-world")) deleteSingleWorld(folder);
            });
        }
        renderProgressiveList(
            listDiv,
            worldCards,
            (html: string) => {
                const tpl = document.createElement("div");
                tpl.innerHTML = html.trim();
                return (tpl.firstElementChild as HTMLElement) || tpl;
            },
            { batchSize: 25 },
        );
    };

    _closeWorldsModal = () => {
        closeManagedModal("modal-worlds");
    };

    _copySingleWorld = async (folderName: string) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const safeFolder = safeSegment(folderName);
        if (!safeFolder) return;
        const savesDir = path.join(store.instancesRoot, safeDir(inst.name), "saves");
        const src = path.join(savesDir, safeFolder);
        let destName = safeFolder + t("lbl_copy_suffix", " - Copie");
        let counter = 2;
        while (await existsSafe(path.join(savesDir, destName))) {
            destName = `${safeFolder}${t("lbl_copy_suffix", " - Copie")} (${counter})`;
            counter++;
        }
        const dest = path.join(savesDir, destName);
        showLoading(t("msg_copy_world_loading", "Copie du monde en cours..."));
        await yieldUI();
        try {
            await fs.promises.cp(src, dest, { recursive: true });
            showToast(t("msg_world_copied", "Monde copié avec succès !"), "success");
        } catch (e: any) {
            showToast(t("msg_err_sys", "Erreur système : ") + e.message, "error");
        }
        hideLoading();
        openWorldsModal();
    };

    _deleteSingleWorld = async (folderName: string) => {
        if (store.selectedInstanceIdx === null) return;
        const instCheck = store.allInstances[store.selectedInstanceIdx];
        if (!instCheck) return;
        if (store.activeInstances.has(instCheck.name)) {
            showToast(t("msg_err_world_running", "Impossible de modifier les mondes pendant que l'instance est en cours d'exécution."), "error");
            return;
        }
        if (await showCustomConfirm(t("msg_delete_world_confirm", "Voulez-vous vraiment supprimer ce monde définitivement ?"), true)) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const safeFolder = safeSegment(folderName);
            if (!safeFolder) return;
            const savesDir = path.join(store.instancesRoot, safeDir(inst.name), "saves");
            const src = path.join(savesDir, safeFolder);
            showLoading(t("msg_deleting", "Suppression en cours..."));
            await yieldUI();
            try {
                await fs.promises.rm(src, { recursive: true, force: true });
                showToast(t("msg_world_deleted", "Monde supprimé !"), "success");
            } catch (e: any) {
                showToast(t("msg_err_sys", "Erreur système : ") + e.message, "error");
            }
            hideLoading();
            openWorldsModal();
        }
    };

    _backupSingleWorld = async (folderName: string) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        if (store.activeInstances.has(inst.name)) {
            showToast(t("msg_err_world_running", "Impossible de sauvegarder un monde pendant que l'instance est en cours d'exécution."), "error");
            return;
        }
        const instDir = path.join(store.instancesRoot, safeDir(inst.name));
        const safeFolder = safeSegment(folderName);
        if (!safeFolder) return;
        const savesDir = path.join(instDir, "saves");
        const backupDir = path.join(instDir, "backups");
        const src = path.join(savesDir, safeFolder);
        if (!(await existsSafe(backupDir))) await fs.promises.mkdir(backupDir, { recursive: true });
        const zipPath = path.join(backupDir, `${safeFolder}_backup_${new Date().toISOString().replace(/[:.]/g, "-")}.zip`);
        showLoading(t("msg_backup", "Création de la sauvegarde..."));
        await yieldUI();
        try {
            const res = await archiveApi.compressFolder(src, zipPath);
            if (res && !res.success) throw new Error(res.error || "Erreur de compression inconnue");
            showToast(t("msg_world_backedup", "Sauvegarde créée dans le dossier 'backups' !"), "success");
        } catch (e: any) {
            showToast(t("msg_err_sys", "Erreur système : ") + e.message, "error");
        }
        hideLoading();
    };

    _openRestoreModal = async (folderName: string) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const backupDir = path.join(store.instancesRoot, safeDir(inst.name), "backups");
        const listDiv = document.getElementById("restore-list");
        const titleEl = document.getElementById("restore-world-name");
        if (titleEl) titleEl.textContent = folderName;
        if (!listDiv) return;
        listDiv.innerHTML = "";
        const modal = document.getElementById("modal-restore");
        if (!(await existsSafe(backupDir))) {
            listDiv.innerHTML = `<div class="u-s233">${t("msg_no_backups", "Aucune sauvegarde trouvée.")}</div>`;
            if (modal) modal.style.display = "flex";
            return;
        }
        const backupFiles = (await fs.promises.readdir(backupDir)).filter(
            (f: string) => f.startsWith(`${folderName}_backup_`) && f.endsWith(".zip"),
        );
        const backupsObj = (
            await Promise.all(
                backupFiles.map(async (f: string) => {
                    try {
                        const s = await fs.promises.stat(path.join(backupDir, f));
                        return { name: f, mtime: s.mtime.getTime(), size: s.size, mtimeDate: s.mtime };
                    } catch {
                        return null;
                    }
                }),
            )
        ).filter((b): b is { name: string; mtime: number; size: number; mtimeDate: Date } => b !== null);
        backupsObj.sort((a, b) => b.mtime - a.mtime);
        if (backupsObj.length === 0) {
            listDiv.innerHTML = `<div class="u-s233">${t("msg_no_backups", "Aucune sauvegarde trouvée pour ce monde.")}</div>`;
        } else {
            let backupsHtml = "";
            for (const b of backupsObj) {
                const dateStr =
                    b.mtimeDate.toLocaleDateString() +
                    " " +
                    b.mtimeDate.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
                const sizeMB = (b.size / (1024 * 1024)).toFixed(1);
                const safeB = escapeHTML(b.name);
                backupsHtml += `
                <div class="u-s241">
                    <div>
                        <div class="u-s242">${safeB}</div>
                        <div class="u-s036">${dateStr} &nbsp;|&nbsp; ${sizeMB} ${t("lbl_mb", "Mo")}</div>
                    </div>
                    <button class="btn-primary btn-restore-backup u-s232" data-zip="${safeB}" data-folder="${escapeHTML(folderName)}">${t("btn_restore", "Restaurer")}</button>
                </div>`;
            }
            listDiv.innerHTML = backupsHtml;
        }
        if (modal) modal.style.display = "flex";
        listDiv.querySelectorAll(".btn-restore-backup").forEach((btn) => {
            const htmlBtn = btn as HTMLElement;
            htmlBtn.addEventListener("click", () => {
                if (htmlBtn.dataset.zip && htmlBtn.dataset.folder) {
                    restoreWorldBackup(htmlBtn.dataset.zip, htmlBtn.dataset.folder);
                }
            });
        });
    };

    _restoreWorldBackup = async (zipName: string, folderName: string) => {
        if (store.selectedInstanceIdx === null) return;
        const instCheck = store.allInstances[store.selectedInstanceIdx];
        if (!instCheck) return;
        if (store.activeInstances.has(instCheck.name)) {
            showToast(t("msg_err_world_running", "Impossible de restaurer un monde pendant que l'instance est en cours d'exécution."), "error");
            return;
        }
        const confirmMsg = t(
            "msg_restore_confirm",
            'Voulez-vous vraiment restaurer "{name}" ?\n\n⚠️ Le monde actuel sera supprimé et remplacé !',
        ).replace("{name}", zipName);
        if (await showCustomConfirm(confirmMsg, true)) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const safeFolder = safeSegment(folderName);
            const safeZip = safeSegment(zipName);
            if (!safeFolder || !safeZip) return;
            const instDir = path.join(store.instancesRoot, safeDir(inst.name));
            const savesDir = path.join(instDir, "saves");
            const backupDir = path.join(instDir, "backups");
            const targetWorldDir = path.join(savesDir, safeFolder);
            const zipPath = path.join(backupDir, safeZip);
            showLoading(t("msg_restore_loading", "Restauration de la sauvegarde..."));
            await yieldUI();
            const stamp = Date.now();
            const tmpExtractDir = path.join(savesDir, "_restore_tmp_" + stamp);
            const oldBackupDir = path.join(savesDir, "_restore_old_" + stamp);
            try {
                const exRes = await archiveApi.extractZip(zipPath, tmpExtractDir);
                if (exRes && !exRes.success) throw new Error(exRes.error || "Erreur d'extraction ZIP");
                let extractedWorld = path.join(tmpExtractDir, folderName);
                let isDirect = false;

                if (await existsSafe(path.join(tmpExtractDir, "level.dat"))) {
                    extractedWorld = tmpExtractDir;
                    isDirect = true;
                } else if (!(await existsSafe(extractedWorld))) {
                    const items = await fs.promises.readdir(tmpExtractDir);
                    let foundFolder: string | null = null;
                    for (const item of items) {
                        const itemPath = path.join(tmpExtractDir, item);
                        const stat = await fs.promises.stat(itemPath);
                        const isDir = typeof stat.isDirectory === "function" ? stat.isDirectory() : Boolean(stat.isDirectory);
                        if (isDir && (await existsSafe(path.join(itemPath, "level.dat")))) {
                            foundFolder = itemPath;
                            break;
                        }
                    }
                    if (foundFolder) {
                        extractedWorld = foundFolder;
                    } else {
                        throw new Error(t("msg_err_invalid_backup", "L'archive ne contient pas le monde attendu."));
                    }
                }
                const hadTarget = await existsSafe(targetWorldDir);
                if (hadTarget) {
                    await fs.promises.rename(targetWorldDir, oldBackupDir);
                }
                try {
                    await fs.promises.rename(extractedWorld, targetWorldDir);
                } catch (swapErr) {
                    if (hadTarget && (await existsSafe(oldBackupDir)) && !(await existsSafe(targetWorldDir))) {
                        try {
                            await fs.promises.rename(oldBackupDir, targetWorldDir);
                        } catch (_) {}
                    }
                    throw swapErr;
                }
                if (hadTarget && (await existsSafe(oldBackupDir))) {
                    try {
                        await fs.promises.rm(oldBackupDir, { recursive: true, force: true });
                    } catch (_) {}
                }
                if (!isDirect && (await existsSafe(tmpExtractDir))) {
                    await fs.promises.rm(tmpExtractDir, { recursive: true, force: true });
                }
                showToast(t("msg_restore_success", "Monde restauré avec succès !"), "success");
                const modal = document.getElementById("modal-restore");
                if (modal) modal.style.display = "none";
                openWorldsModal();
            } catch (e: any) {
                if (await existsSafe(tmpExtractDir)) {
                    try {
                        await fs.promises.rm(tmpExtractDir, { recursive: true, force: true });
                    } catch (_) {}
                }
                showToast(t("msg_restore_err", "Erreur lors de la restauration : ") + e.message, "error");
            }
            hideLoading();
        }
    };
}
