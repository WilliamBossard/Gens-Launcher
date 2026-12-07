import { store } from "../store.js";
import { verifyNewModCompatibility } from "../ui/ModsUI";
import { escapeHTML, existsSafe, fetchWithTimeout, hideLoading, safeDir, showLoading, showToast, sysLog, t, updateLoadingPercent, yieldUI } from "../utils";
import { fsUtils, ipcInvoke, pathUtils } from "../tauri/client";
import { renderModsManager } from "./mods";

let _checkModUpdates: (...args: any[]) => any = () => {};
export function checkModUpdates(...args: any[]): any {
    return _checkModUpdates(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

interface PendingModUpdate {
    oldFile: string;
    newFileObj: any;
    projectId?: string;
    loader?: string;
}

export function setup(): void {
    let pendingUpdates: PendingModUpdate[] = [];

    _checkModUpdates = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        if (inst.loader === "vanilla") {
            showToast(t("msg_vanilla_no_mods", "Cette instance est Vanilla (sans mods)."), "info");
            return;
        }
        const modsPath = path.join(store.instancesRoot, safeDir(inst.name), "mods");
        if (!(await existsSafe(modsPath))) {
            showToast(t("msg_no_mods", "Aucun dossier de mods trouvé."), "info");
            return;
        }
        const allFiles = await fs.promises.readdir(modsPath);
        const files = allFiles.filter((f: string) => f.endsWith(".jar"));
        if (files.length === 0) {
            showToast(t("msg_no_mods", "Aucun mod local installé."), "info");
            return;
        }
        showLoading(t("msg_check_updates", "Vérification des mises à jour..."));
        await yieldUI();
        const loaders: string[] = [];
        if (inst.loader === "forge") loaders.push("forge");
        else if (inst.loader === "neoforge") loaders.push("neoforge", "forge");
        else if (inst.loader === "quilt") loaders.push("quilt", "fabric");
        else loaders.push("fabric");

        const channelEl = document.getElementById("mods-update-channel") as HTMLSelectElement | null;
        const channel = channelEl ? channelEl.value : "release";
        const versionTypes =
            channel === "alpha"
                ? ["release", "beta", "alpha"]
                : channel === "beta"
                  ? ["release", "beta"]
                  : ["release"];

        try {
            const res = await ipcInvoke("check-mod-updates", {
                modsDir: modsPath,
                loaders,
                gameVersion: inst.version,
                versionTypes,
            });
            if (!res?.success) {
                hideLoading();
                if (res?.errorCode === "ERR_NO_HASHES") {
                    showToast(t("msg_err_hash", "Impossible de calculer les empreintes des mods."), "error");
                } else if (res?.status === 404) {
                    showToast(t("msg_no_updates", "Tous vos mods sont à jour !"), "success");
                } else {
                    showToast(t("msg_err_dl", "Erreur lors de la vérification."), "error");
                }
                return;
            }
            const hashes: Record<string, string> = res.hashes || {};
            const currentVersions: Record<string, any> = res.currentVersions || {};
            const data: Record<string, any> = res.updates || {};
            pendingUpdates = [];
            const targetInstanceName = inst.name;
            let listHTML = "";
            if (typeof data === "object" && !Array.isArray(data)) {
                for (const oldHash in data) {
                    if (data[oldHash] && Array.isArray(data[oldHash].files)) {
                        const curVer = currentVersions?.[oldHash];
                        if (curVer?.date_published && data[oldHash].date_published) {
                            const curTs = new Date(curVer.date_published).getTime();
                            const newTs = new Date(data[oldHash].date_published).getTime();
                            if (Number.isFinite(curTs) && Number.isFinite(newTs) && newTs <= curTs) {
                                continue;
                            }
                        }
                        const newFileObj = data[oldHash].files.find((f: any) => f.primary) || data[oldHash].files[0];
                        if (newFileObj && newFileObj.filename !== hashes[oldHash]) {
                            pendingUpdates.push({
                                oldFile: hashes[oldHash],
                                newFileObj,
                                projectId: String(data[oldHash].project_id || ""),
                                loader: loaders[0] || "fabric",
                            });
                            listHTML += `<div class="u-s138">- <span class="u-s222">${escapeHTML(hashes[oldHash])}</span> -> <span class="u-s223">${escapeHTML(newFileObj.filename)}</span></div>`;
                        }
                    }
                }
            }
            hideLoading();
            if (pendingUpdates.length > 0) {
                const listEl = document.getElementById("updates-list");
                if (listEl) listEl.innerHTML = listHTML;
                const modalUpdates = document.getElementById("modal-updates");
                if (modalUpdates) modalUpdates.style.display = "flex";
                const btnConfirm = document.getElementById("btn-confirm-updates");
                if (btnConfirm) {
                    const snapshotUpdates = pendingUpdates.slice();
                    btnConfirm.onclick = async () => {
                        if (modalUpdates) modalUpdates.style.display = "none";
                        await executeModUpdates(targetInstanceName, snapshotUpdates);
                    };
                }
            } else {
                showToast(t("msg_no_updates", "Tous vos mods sont à jour !"), "success");
            }
        } catch (e: any) {
            hideLoading();
            if (e?.name === "AbortError") {
                showToast(t("msg_err_timeout", "Délai dépassé. Vérifiez votre connexion."), "error");
            } else {
                sysLog("Erreur vérification MAJ mods : " + (e?.message || e), true);
                showToast(t("msg_err_dl", "Erreur lors de la vérification des mises à jour."), "error");
            }
        }
    };

    let _modUpdatesRunning = false;

    async function executeModUpdates(targetInstanceName: string, updatesList: PendingModUpdate[]): Promise<void> {
        if (_modUpdatesRunning) return;
        const inst = store.allInstances.find((i: any) => i.name === targetInstanceName);
        if (!inst) return;
        if (store.activeInstances.has(inst.name)) {
            showToast(t("msg_err_inst_running", "Impossible de mettre à jour les mods d'une instance en cours d'exécution."), "error");
            return;
        }
        _modUpdatesRunning = true;
        const modsPath = path.join(store.instancesRoot, safeDir(inst.name), "mods");
        let updatedCount = 0;
        const total = updatesList.length;
        showLoading(`${t("msg_updating", "Mise à jour...")}`, 0);
        try {
            for (const update of updatesList) {
                updateLoadingPercent(
                    Math.round((updatedCount / total) * 100),
                    `${t("msg_updating", "Mise à jour :")} ${update.newFileObj.filename}...`,
                );
                await yieldUI();
                try {
                    const dlUrl = update.newFileObj?.url;
                    if (!dlUrl || !/^https:\/\//i.test(dlUrl)) {
                        throw new Error("URL de mise à jour non HTTPS ou manquante.");
                    }
                    const hashAlgo = update.newFileObj?.hashes?.sha512
                        ? "sha512"
                        : update.newFileObj?.hashes?.sha1
                          ? "sha1"
                          : null;
                    const expectedHash = hashAlgo ? String(update.newFileObj.hashes[hashAlgo]).toLowerCase() : null;
                    if (!hashAlgo || !expectedHash) {
                        throw new Error(`Empreinte SHA manquante pour ${update.newFileObj?.filename || update.oldFile}`);
                    }
                    const rawModName = path.basename(String(update.newFileObj?.filename || ""));
                    const safeModName = rawModName.replace(/[^a-zA-Z0-9._\-+() ]/g, "_");
                    if (!safeModName || safeModName === "." || safeModName === ".." || !/\.(jar|jar\.disabled)$/i.test(safeModName)) {
                        throw new Error(`Nom de fichier de mise à jour invalide ou interdit : "${rawModName}"`);
                    }
                    const newPath = path.resolve(modsPath, safeModName);
                    const resolvedModsRoot = path.resolve(modsPath);
                    if (path.dirname(newPath) !== resolvedModsRoot) {
                        throw new Error("Tentative d'écriture de mod hors du dossier mods bloquée.");
                    }
                    const oldPath = path.join(modsPath, path.basename(String(update.oldFile || "")));
                    const dlRes = await ipcInvoke("download-file-stream", {
                        url: dlUrl,
                        destPath: newPath,
                        expectedHash,
                        hashAlgo,
                    });
                    if (!dlRes?.success) {
                        sysLog(`SÉCURITÉ / DL échec MAJ mod ${update.newFileObj.filename} : ${dlRes?.error || "erreur inconnue"}`, true);
                        showToast(t("msg_err_hash", "Fichier corrompu ou modifié !") + ` : ${update.newFileObj.filename}`, "error");
                        continue;
                    }
                    if (newPath.toLowerCase().endsWith(".jar")) {
                        const compatRes = await verifyNewModCompatibility(
                            modsPath,
                            newPath,
                            [path.basename(oldPath)],
                            [],
                            { gameVersion: inst.version, loader: update.loader || "fabric", projectId: update.projectId || "" },
                        );
                        if (!compatRes.ok) {
                            if (compatRes.adjustToVersionId) {
                                try {
                                    const vRes = await fetchWithTimeout(
                                        `https://api.modrinth.com/v2/version/${encodeURIComponent(compatRes.adjustToVersionId)}`,
                                    );
                                    if (vRes.ok) {
                                        const vData = await vRes.json();
                                        const altFile = vData?.files?.find((f: any) => f.primary) || vData?.files?.[0];
                                        const altAlgo = altFile?.hashes?.sha512 ? "sha512" : altFile?.hashes?.sha1 ? "sha1" : null;
                                        const altHash = altAlgo ? String(altFile.hashes[altAlgo]).toLowerCase() : null;
                                        const altName = path.basename(String(altFile?.filename || "")).replace(/[^a-zA-Z0-9._\-+() ]/g, "_");
                                        if (altFile?.url && /^https:\/\//i.test(altFile.url) && altAlgo && altHash && altName.endsWith(".jar")) {
                                            const altPath = path.resolve(modsPath, altName);
                                            const altDl = await ipcInvoke("download-file-stream", {
                                                url: altFile.url,
                                                destPath: altPath,
                                                expectedHash: altHash,
                                                hashAlgo: altAlgo,
                                            });
                                            if (altDl?.success) {
                                                if (oldPath !== altPath && (await existsSafe(oldPath))) {
                                                    await fs.promises.unlink(oldPath);
                                                }
                                                updatedCount++;
                                                if (newPath !== altPath && newPath !== oldPath && (await existsSafe(newPath))) {
                                                    await fs.promises.unlink(newPath).catch(() => {});
                                                }
                                                continue;
                                            }
                                        }
                                    }
                                } catch (_) {}
                            }
                            if (newPath !== oldPath && (await existsSafe(newPath))) {
                                await fs.promises.unlink(newPath).catch(() => {});
                            }
                            continue;
                        }
                    }
                    if (oldPath !== newPath && (await existsSafe(oldPath))) {
                        await fs.promises.unlink(oldPath);
                    }
                    updatedCount++;
                    updateLoadingPercent(
                        Math.round((updatedCount / total) * 100),
                        `${t("msg_updating", "Mise à jour :")} ${update.newFileObj.filename}...`,
                    );
                } catch (e: any) {
                    sysLog("Erreur mise à jour mod " + update.oldFile + " : " + e.message, true);
                }
            }
            showToast(`${updatedCount} ${t("msg_mods_updated", "mod(s) mis à jour !")}`, "success");
            renderModsManager();
        } finally {
            _modUpdatesRunning = false;
            hideLoading();
        }
    }
}
