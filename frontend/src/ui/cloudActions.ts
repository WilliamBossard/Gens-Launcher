import { renderProgressiveList } from "./components/VirtualList";
import { store } from "../store";
import { getBootInfo, horizonApi, instanceApi, ipcOn, pathUtils } from "../tauri/client";
import type { HorizonCloudRichItem, HorizonQuotaData, HorizonQuotaInstance, HorizonStatusMessage } from "../types/models";
import { appendLogLine, escapeHTML, hideLoading, pathToFileUrl, safeDir, safeWriteJSONAsync, sameFolderSlug, showCustomConfirm, showLoading, showToast, t } from "../utils";
import { renderUI, selectInstance, updateIconCache } from "./InstancesUI";
import { closeGlobalSettings } from "./SettingsUI";
import { mergeInstanceConfigFromDisk, writeInstanceMetaForCloud } from "../launch/launchUI";

let _ctxSyncCloud: () => Promise<void> = async () => {};
export function ctxSyncCloud(): Promise<void> {
    return _ctxSyncCloud();
}
let _ctxUploadCloud: () => Promise<void> = async () => {};
export function ctxUploadCloud(): Promise<void> {
    return _ctxUploadCloud();
}
let _openCloudContextMenu: (e: MouseEvent, instName: string, isLocal: boolean, cloudSlug?: string | null) => void = () => {};
export function openCloudContextMenu(e: MouseEvent, instName: string, isLocal: boolean, cloudSlug: string | null = null): void {
    _openCloudContextMenu(e, instName, isLocal, cloudSlug);
}
let _ctxRestoreCloud: () => Promise<void> = async () => {};
export function ctxRestoreCloud(): Promise<void> {
    return _ctxRestoreCloud();
}
let _ctxDeleteCloudOnly: () => Promise<void> = async () => {};
export function ctxDeleteCloudOnly(): Promise<void> {
    return _ctxDeleteCloudOnly();
}
let _ctxSyncCloudFromMenu: () => Promise<void> = async () => {};
export function ctxSyncCloudFromMenu(): Promise<void> {
    return _ctxSyncCloudFromMenu();
}
let _ctxUploadCloudFromMenu: () => Promise<void> = async () => {};
export function ctxUploadCloudFromMenu(): Promise<void> {
    return _ctxUploadCloudFromMenu();
}
let _clearHorizonUpdateBadges: () => void = () => {};
export function clearHorizonUpdateBadges(): void {
    _clearHorizonUpdateBadges();
}
let _horizonOpFailed: (result: unknown) => boolean = () => true;
export function horizonOpFailed(result: unknown): boolean {
    return _horizonOpFailed(result);
}
let _horizonScheduleCloudRefresh: (opts?: { refreshQuota?: boolean }) => Promise<void> = async () => {};
export function horizonScheduleCloudRefresh(opts: { refreshQuota?: boolean } = {}): Promise<void> {
    return _horizonScheduleCloudRefresh(opts);
}
let _refreshHorizonQuota: () => Promise<void> = async () => {};
export function refreshHorizonQuota(): Promise<void> {
    return _refreshHorizonQuota();
}
let _refreshHorizonQuotaSilent: () => Promise<void> = async () => {};
export function refreshHorizonQuotaSilent(): Promise<void> {
    return _refreshHorizonQuotaSilent();
}


const $ = <T extends HTMLElement = any>(id: string): T | null => document.getElementById(id) as T | null;

_ctxSyncCloud = async () => {
    if (store.selectedInstanceIdx === null) return;
    const inst = store.allInstances[store.selectedInstanceIdx];
    if (inst) {
        const ctxMenu = $("custom-context-menu");
        if (ctxMenu) ctxMenu.style.display = "none";
        store._isManualHorizon = true;
        try {
            const slug = safeDir(inst.name);
            await horizonApi.call(["--sync", slug]);
            await mergeInstanceConfigFromDisk(slug);
            inst._iconCacheBuster = Date.now();
            renderUI();
            await horizonScheduleCloudRefresh({ refreshQuota: true });
        } finally {
            store._isManualHorizon = false;
        }
    }
};

_ctxUploadCloud = async () => {
    if (store.selectedInstanceIdx === null) return;
    const inst = store.allInstances[store.selectedInstanceIdx];
    if (inst) {
        const ctxMenu = $("custom-context-menu");
        if (ctxMenu) ctxMenu.style.display = "none";
        store._isManualHorizon = true;
        try {
            await writeInstanceMetaForCloud(inst);
            await horizonApi.call(["--upload", safeDir(inst.name)]);
            await horizonScheduleCloudRefresh({ refreshQuota: true });
        } finally {
            store._isManualHorizon = false;
        }
    }
};

const _realNameCache = new Map<string, string>();
let _lastHorizonProgressStep = "";
let _pendingHorizonProgress: { val: number; step: string; instName: string; realName: string } | null = null;
let _lastHorizonProgressTs = 0;
let _horizonProgressTimer: ReturnType<typeof setTimeout> | null = null;

const getRealName = async (safeName: string): Promise<string> => {
    if (!safeName) return "";
    const localInst = store.allInstances.find((i) => safeDir(i.name) === safeName || i.name === safeName);
    if (localInst) {
        _realNameCache.set(safeName, localInst.name);
        return localInst.name;
    }
    if (_realNameCache.has(safeName)) return _realNameCache.get(safeName) || safeName;
    try {
        const res = await horizonApi.readJson("metadata", `meta_${safeName}.json`) as any;
        if (res?.exists && typeof res.data?.realName === "string" && res.data.realName) {
            _realNameCache.set(safeName, res.data.realName);
            return res.data.realName;
        }
    } catch (_) {}
    _realNameCache.set(safeName, safeName);
    return safeName;
};

async function renderHorizonQuotaPanel(el: HTMLElement, data: HorizonQuotaData, persistCache = true): Promise<void> {
    function fmtBytes(b: number): string {
        if (!b || b === 0) return "0 Mo";
        if (b >= 1073741824) return (b / 1073741824).toFixed(2) + " Go";
        return (b / 1048576).toFixed(1) + " Mo";
    }
    const totalBytes = Number(data.totalBytes ?? 0) || 0;
    const usedBytes = Number(data.usedBytes ?? 0) || 0;
    const horizonBytes = Number(data.horizonBytes ?? data.horizonUsed ?? 0) || 0;
    const usedPct = totalBytes > 0 ? Math.min(100, Math.round((usedBytes / totalBytes) * 100)) : 0;
    const horizPct = totalBytes > 0 ? Math.min(100, Math.round((horizonBytes / totalBytes) * 100)) : 0;
    const barLevelClass = usedPct >= 90 ? "quota-lvl-crit" : usedPct >= 70 ? "quota-lvl-warn" : "quota-lvl-ok";
    const totalText = totalBytes > 0 ? fmtBytes(totalBytes) : t("horizon_quota_unlimited", "Illimité");
    const rawProvider = String(data.provider || "google");
    const providerLabel = rawProvider.charAt(0).toUpperCase() + rawProvider.slice(1);
    const instances = (data.instances || []).slice().sort((a: HorizonQuotaInstance, b: HorizonQuotaInstance) => b.bytes - a.bytes);
    let instRows = "";
    for (const inst of instances.slice(0, 8)) {
        const rowDisplayName = await getRealName(inst.name);
        const pct = horizonBytes > 0 ? Math.round((inst.bytes / horizonBytes) * 100) : 0;
        const safeInstDeltaCount = Number(inst.deltaCount) || 0;
        const deltaInfo = safeInstDeltaCount > 0 ? ` · ${safeInstDeltaCount} delta(s)` : "";
        instRows += `
            <div class="horizon-quota-inst-row">
                <span class="horizon-quota-inst-name" title="${escapeHTML(rowDisplayName)}">${escapeHTML(rowDisplayName)}</span>
                <span class="horizon-quota-inst-meta">${fmtBytes(inst.bytes)}${deltaInfo}</span>
                <div class="horizon-quota-inst-track">
                    <div class="horizon-quota-inst-fill" data-pct="${pct}"></div>
                </div>
            </div>`;
    }
    if (instances.length > 8) {
        instRows += `<div class="horizon-quota-more">+ ${instances.length - 8} ${t("horizon_quota_more", "autre(s)")}...</div>`;
    }
    el.innerHTML = `
        <div class="horizon-quota-title">
            ${t("horizon_quota_title", "Espace Cloud")}
            <span class="horizon-quota-provider">${escapeHTML(providerLabel)}</span>
        </div>
        ${
            totalBytes > 0
                ? `
        <div class="horizon-quota-summary">
            <span>${t("horizon_quota_used", "Utilisé")} : <strong class="${barLevelClass}">${fmtBytes(usedBytes)}</strong></span>
            <span>${t("horizon_quota_total", "Total")} : ${totalText}</span>
        </div>
        <div class="horizon-quota-bar-track">
            <div class="horizon-quota-bar-fill ${barLevelClass}" data-pct="${usedPct}"></div>
        </div>
        <div class="horizon-quota-share">${t("horizon_quota_horizon_share", "Dont Horizon")} : ${fmtBytes(horizonBytes)} (${horizPct}%)</div>
        `
                : `
        <div class="horizon-quota-unlimited">
            ${t("horizon_quota_unlimited", "Espace illimité")} · ${t("horizon_quota_used_by_horizon", "Horizon utilise")} <strong class="text-accent">${fmtBytes(horizonBytes)}</strong>
        </div>`
        }
        ${
            instances.length > 0
                ? `
        <div class="horizon-quota-subtitle">${t("horizon_quota_per_instance", "Détail par instance")}</div>
        ${instRows}
        `
                : `<div class="horizon-quota-empty">${t("horizon_cloud_empty", "Aucune sauvegarde sur le Cloud.")}</div>`
        }
        <button id="btn-refresh-quota" class="btn-secondary horizon-quota-refresh-btn">
            <svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="svg-shrink-0">
                <path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"></path>
                <path d="M3 3v5h5"></path>
                <path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"></path>
                <path d="M16 16h5v5"></path>
            </svg>
            <span>${t("horizon_quota_refresh", "Actualiser")}</span>
        </button>`;
    store._lastQuotaHtml = el.innerHTML;
    el.querySelectorAll("[data-pct]").forEach((bar) => {
        const htmlBar = bar as HTMLElement;
        htmlBar.style.width = `${htmlBar.dataset.pct || 0}%`;
    });
    el.querySelector("#btn-refresh-quota")?.addEventListener("click", () => refreshHorizonQuota());
    if (persistCache) {
        try {
            await horizonApi.writeJson("cache", "horizon_quota_cache.json", data);
        } catch (_) {}
    }
}

let _lastHorizonAuthExpiredToastTs = 0;

ipcOn("horizon-status", async (rawData: unknown) => {
    const data = rawData as HorizonStatusMessage & Record<string, any>;
    if (data.type === "CHECK_RESULT") {
        if (data.status === "UPDATE_AVAILABLE") {
            showToast(t("horizon_cloud_check", "Des sauvegardes plus récentes sont disponibles sur le Cloud !"), "info");
        }
        return;
    }
    if (data.type === "CLOUD_LIST") {
        _realNameCache.clear();
        store._cloudInstances = data.data || [];
        store._cloudRichData = data.richData || [];
        const grid = $("horizon-cloud-grid");
        if (!grid) return;
        if (!data.data || data.data.length === 0) {
            grid.innerHTML = `<div class="u-s208">${t("horizon_cloud_empty", "Aucune sauvegarde sur le Cloud.")}</div>`;
            return;
        }
        const richIndex: Record<string, HorizonCloudRichItem> = {};
        (data.richData || []).forEach((r: HorizonCloudRichItem) => {
            richIndex[r.name] = r;
        });
        const buildCardHtml = async (instName: string): Promise<string> => {
            const localInst = store.allInstances.find((i) => safeDir(i.name) === instName || i.name === instName);
            const isLocal = !!localInst;
            const rich = richIndex[instName];
            const displayName = isLocal ? localInst.name : rich?.realName || instName;
            const statusClass = isLocal ? "cloud-status-local" : "cloud-status-remote";
            const statusText = isLocal ? t("horizon_cloud_local", "Sur le PC") : t("horizon_cloud_only", "Cloud Uniquement");
            let metaLine = "";
            if (rich) {
                const sizeMB = rich.sizeBytes && rich.sizeBytes > 0 ? (rich.sizeBytes / (1024 * 1024)).toFixed(1) + " Mo" : "";
                const safeRichDeltaCount = Number(rich.deltaCount) || 0;
                const deltas = safeRichDeltaCount > 0 ? `${safeRichDeltaCount} delta(s)` : t("horizon_no_deltas", "Backup complet");
                const dateStr = rich.lastBackup ? new Date(rich.lastBackup).toLocaleDateString() : "";
                const deltaClass = safeRichDeltaCount >= 8 ? "cloud-delta-warn" : "cloud-delta-muted";
                metaLine = `<div class="cloud-meta-line ${deltaClass}">${deltas}${sizeMB ? " · " + sizeMB : ""}${dateStr ? " · " + dateStr : ""}</div>`;
            }
            let iconSrc = store.defaultIcons.vanilla;
            if (isLocal) {
                const instFolder = pathUtils.join(store.instancesRoot, safeDir(localInst.name));
                const customIcon = localInst.icon || "";

                if (customIcon && !customIcon.startsWith("file://") && /^(https?:\/\/asset\.localhost\/|asset:\/\/|data:image\/(png|jpeg|jpg|webp|gif);base64,)/i.test(customIcon)) {
                    iconSrc = customIcon;
                } else {
                    const foundIcon = await instanceApi.findIcon(instFolder).catch(() => null);
                    if (foundIcon?.path) {
                        const baseUrl = pathToFileUrl(foundIcon.path.replace(/\\/g, "/"));
                        iconSrc = localInst._iconCacheBuster ? `${baseUrl}?t=${localInst._iconCacheBuster}` : baseUrl;
                    } else if (customIcon) {
                        iconSrc = localInst._iconCacheBuster ? `${customIcon}?t=${localInst._iconCacheBuster}` : customIcon;
                    } else {
                        iconSrc = store.defaultIcons[localInst.loader] || store.defaultIcons.vanilla;
                    }
                }
            } else if (rich) {
                const isSafeDataImage =
                    typeof rich.iconData === "string" &&
                    /^data:image\/(png|jpeg|jpg|webp|gif);base64,[A-Za-z0-9+/=]+$/i.test(rich.iconData.trim());
                iconSrc = isSafeDataImage && rich.iconData ? rich.iconData.trim() : store.defaultIcons[rich.loader || "vanilla"] || store.defaultIcons.vanilla;
            } else {
                iconSrc = store.defaultIcons.vanilla;
            }
            const safeIconSrc = escapeHTML(iconSrc);
            const fallbackSafeIcon = escapeHTML(store.defaultIcons.vanilla);
            return `<div class="instance-card cloud-instance-card" data-is-local="${isLocal}" data-name="${escapeHTML(displayName)}" data-slug="${escapeHTML(instName)}">
                <img class="instance-icon" src="${safeIconSrc}" data-fallback-icon="${fallbackSafeIcon}">
                <div class="instance-name">${escapeHTML(displayName)}</div>
                <div class="instance-version cloud-card-status ${statusClass}">${statusText}</div>
                ${metaLine}
            </div>`;
        };
        const CONCURRENCY = 8;
        const cardParts: string[] = new Array(data.data.length);
        for (let i = 0; i < data.data.length; i += CONCURRENCY) {
            const batch = data.data.slice(i, i + CONCURRENCY);
            const rendered = await Promise.all(batch.map((instName: string) => buildCardHtml(instName)));
            for (let j = 0; j < rendered.length; j++) {
                cardParts[i + j] = rendered[j];
            }
        }
        const html = cardParts.join("");
        store._lastCloudGridHtml = html;
        renderProgressiveList(
            grid,
            cardParts,
            (cardHtml) => {
                const tpl = document.createElement("template");
                tpl.innerHTML = cardHtml.trim();
                const card = tpl.content.firstElementChild as HTMLElement | null;
                if (!card) return null;
                const name = card.dataset.name || "";
                const isLoc = card.dataset.isLocal === "true";
                const slug = card.dataset.slug || safeDir(name);
                card.addEventListener("contextmenu", (e) => openCloudContextMenu(e, name, isLoc, slug));
                const img = card.querySelector(".instance-icon") as HTMLImageElement | null;
                if (img) {
                    img.addEventListener("error", () => {
                        if (img.dataset.fallbackApplied === "1") return;
                        img.dataset.fallbackApplied = "1";
                        img.src = img.dataset.fallbackIcon || store.defaultIcons.vanilla;
                    });
                }
                return card;
            },
            { batchSize: 24 },
        );
        try {
            await horizonApi.writeJson("cache", "horizon_cloud_cache.json", data);
        } catch (_) {}
        return;
    }
    if (data.type === "LOG") {
        if ($("log-output")) {
            const logClass = data.level === "ERROR" ? "log-error" : "log-muted";
            appendLogLine(`[HORIZON] ${data.message}`, logClass);
        }
        return;
    }
    if (data.type === "QUOTA") {
        const el = $("horizon-quota-zone");
        if (el) await renderHorizonQuotaPanel(el, data, true);
        return;
    }
    if (data.type === "ROLLBACK_LIST") {
        const el = $("horizon-rollback-list");
        if (!el) return;
        if (!data.data || data.data.length === 0) {
            el.innerHTML = `<span class="u-s209">${t("horizon_no_rollback", "Aucun rollback disponible.")}</span>`;
            return;
        }
        el.innerHTML = data.data
            .map(
                (r: any) =>
                    `<div class="u-s210">
                <strong>${escapeHTML(r.instance)}</strong>
                <span class="u-s211">${r.timestamp ? new Date(r.timestamp).toLocaleString() : "?"}</span>
                <button class="btn-secondary btn-restore-rollback" data-rollback-inst="${escapeHTML(r.instance)}">${t("btn_restore", "Restaurer")}</button>
            </div>`,
            )
            .join("");
        el.querySelectorAll(".btn-restore-rollback").forEach((btn: Element) => {
            btn.addEventListener("click", async () => {
                const targetInst = (btn as HTMLElement).dataset.rollbackInst;
                if (!targetInst) return;
                if (await showCustomConfirm(`${t("horizon_confirm_rollback", "Restaurer le snapshot rollback pour")} "${targetInst}" ?`, true)) {
                    horizonApi.call(["--rollback", targetInst]).catch(() => {});
                }
            });
        });
        return;
    }
    const instName = "instance" in data && data.instance ? String(data.instance).trim() : "";
    const instSlug = instName ? safeDir(instName) : "";
    const findTargetCards = (): HTMLElement[] => {
        if (!instName) return [];
        const matched: HTMLElement[] = [];
        document.querySelectorAll(".instance-card").forEach((c) => {
            const el = c as HTMLElement;
            const cardSlug = el.dataset.slug || "";
            if (cardSlug && (cardSlug === instName || cardSlug === instSlug)) {
                matched.push(el);
                return;
            }
            const nameEl = el.querySelector(".instance-name");
            const nameText = (nameEl?.textContent || "").trim();
            if (nameText && (nameText === instName || safeDir(nameText) === instName || safeDir(nameText) === instSlug)) {
                matched.push(el);
            }
        });
        return matched;
    };
    if (data.type === "PROGRESS") {
        const realName = await getRealName(instName);
        if (data.step === "EXTRACTING" && data.value === 0) {
            showToast(`${t("msg_extract", "Extraction...")} ${realName}`, "info");
        } else if (data.step === "APPLYING_DELTA" && data.value === 0) {
            showToast(`${t("msg_applying_delta", "Mise à jour des fichiers...")} ${realName}`, "info");
        } else if (data.step === "COMPRESSING" && data.value === 0) {
            showToast(`${t("msg_compress", "Compression...")} ${realName}`, "info");
        } else if (data.step === "UPLOADING" && data.value === 0) {
            showToast(`${t("msg_cloud_up", "Sauvegarde sur le Cloud...")} ${realName}`, "info");
        }
        const val = Math.round(data.value);
        const now = Date.now();
        const isTerminalTick = val === 0 || val >= 100 || data.step !== _lastHorizonProgressStep;
        _pendingHorizonProgress = { val, step: data.step, instName, realName };
        const flushHorizonProgress = (): void => {
            const p = _pendingHorizonProgress;
            if (!p) return;
            _pendingHorizonProgress = null;
            _lastHorizonProgressTs = Date.now();
            _lastHorizonProgressStep = p.step;
            const targetCards = findTargetCards();
            targetCards.forEach((targetCard) => {
                const circleContainer = targetCard.querySelector(".progress-circle-container") as HTMLElement | null;
                const textInfo = targetCard.querySelector(".progress-text") as HTMLElement | null;
                if (circleContainer && textInfo) {
                    circleContainer.style.display = "flex";
                    if (p.step === "CHECKING") {
                        textInfo.textContent = "...";
                        textInfo.style.fontSize = "0.7rem";
                    } else {
                        textInfo.textContent = p.val + "%";
                        textInfo.style.fontSize = "0.65rem";
                    }
                }
            });
            if (store._isAutoLaunch) {
                const autoBar = $("auto-progress-bar");
                if (autoBar instanceof HTMLProgressElement) autoBar.value = p.val;
                else if (autoBar) autoBar.style.width = p.val + "%";
                const autoStatus = $("auto-status-text");
                if (autoStatus) {
                    let stepText = t("msg_loading", "Traitement...");
                    if (p.step === "COMPRESSING") stepText = t("msg_compress", "Compression...");
                    else if (p.step === "EXTRACTING") stepText = t("msg_extract", "Extraction...");
                    else if (p.step === "DOWNLOADING") stepText = t("msg_dl", "Téléchargement...");
                    else if (p.step === "UPLOADING") stepText = "Upload...";
                    autoStatus.textContent = `${stepText} (${p.val}%)`;
                }
            }
            const globalBar = $("horizon-bar");
            const globalStep = $("horizon-step");
            const globalPerc = $("horizon-perc");
            if (globalBar) globalBar.style.width = p.val + "%";
            if (globalPerc) globalPerc.textContent = p.val + "%";
            if (globalStep) {
                if (p.step === "COMPRESSING") globalStep.textContent = `${t("msg_compress", "Compression")} ${p.realName}...`;
                else if (p.step === "EXTRACTING") globalStep.textContent = `${t("msg_extract", "Extraction")} ${p.realName}...`;
                else if (p.step === "DOWNLOADING") globalStep.textContent = `${t("msg_dl", "Téléchargement")} ${p.realName}...`;
                else if (p.step === "UPLOADING") globalStep.textContent = `Upload ${p.realName}...`;
                else globalStep.textContent = `${t("msg_loading", "Traitement...")}...`;
            }
        };
        if (isTerminalTick || !_lastHorizonProgressTs || now - _lastHorizonProgressTs >= 100) {
            if (_horizonProgressTimer) {
                clearTimeout(_horizonProgressTimer);
                _horizonProgressTimer = null;
            }
            flushHorizonProgress();
        } else if (!_horizonProgressTimer) {
            _horizonProgressTimer = setTimeout(() => {
                _horizonProgressTimer = null;
                flushHorizonProgress();
            }, 100 - (now - _lastHorizonProgressTs));
        }
    } else if (data.type === "SUCCESS" || data.type === "ERROR" || data.type === "INFO") {
        if (_horizonProgressTimer) {
            clearTimeout(_horizonProgressTimer);
            _horizonProgressTimer = null;
        }
        _pendingHorizonProgress = null;
        const targetCards = findTargetCards();
        if (data.type === "ERROR" && data.hasRollback) {
            setTimeout(async () => {
                const msg = t(
                    "horizon_rollback_prompt",
                    "La mise à jour a échoué.\n\nVoulez-vous restaurer instantanément la version précédente de cette instance ?\n\n⚠️ Cette action remplacera les fichiers actuels par la sauvegarde automatique.",
                );
                const wantsRollback = await showCustomConfirm(msg, true);
                if (wantsRollback) {
                    showLoading(t("msg_restore_loading", "Restauration de la sauvegarde..."), 0);
                    if (data.instance) await horizonApi.call(["--rollback", safeDir(data.instance)]);
                    hideLoading();
                    renderUI();
                }
            }, 500);
        }
        targetCards.forEach((targetCard) => {
            const circleContainer = targetCard.querySelector(".progress-circle-container") as HTMLElement | null;
            if (circleContainer) circleContainer.style.display = "none";
        });
        let finalMsg = data.message || "";
        const errCode = "errorCode" in data ? data.errorCode : undefined;
        let isHorizonAuthExpired = false;
        if (errCode === "ERR_ALREADY_RUNNING" || finalMsg === "ERR_ALREADY_RUNNING") {
            if (!store._isManualHorizon) return;
            finalMsg = t("horizon_already_running", "Une opération Horizon est déjà en cours. Réessayez dans quelques instants.");
        } else if (errCode === "HORIZON_KEYRING_UNAVAILABLE") {
            finalMsg =
                getBootInfo().platform === "linux"
                    ? t(
                          "horizon_keyring_unavailable_linux",
                          "Trousseau système (Secret Service) indisponible. Installez ou déverrouillez gnome-keyring / kwallet pour utiliser Horizon.",
                      )
                    : t(
                          "horizon_keyring_unavailable",
                          "Trousseau système indisponible et GitHub inaccessible pour vérifier l'intégrité d'Horizon.",
                      );
        } else if (errCode === "HORIZON_VERIFY_OFFLINE") {
            finalMsg = t("horizon_verify_offline", "Impossible de vérifier l'intégrité d'Horizon hors-ligne (aucune empreinte vérifiée en cache).");
        } else if (errCode === "AUTH_EXPIRED" || finalMsg.includes("Session expirée") || finalMsg.toLowerCase().includes("session expired")) {
            isHorizonAuthExpired = true;
            finalMsg = t("msg_session_expired_cloud", "Session Cloud expirée.");
            const grid = $("horizon-cloud-grid");
            if (grid) {
                grid.innerHTML = `<div class="u-s340">${escapeHTML(finalMsg)}</div>`;
            }
            const quotaZone = $("horizon-quota-zone");
            if (quotaZone && !store._lastQuotaHtml) {
                quotaZone.innerHTML = `<div class="u-s335">${escapeHTML(finalMsg)}</div>`;
            }
        } else if (
            errCode === "NOT_ON_CLOUD" ||
            errCode === "NOT_FOUND" ||
            finalMsg.includes("n'existe pas sur le Cloud") ||
            finalMsg.toLowerCase().includes("not on cloud") ||
            finalMsg.toLowerCase().includes("not found")
        ) {
            if (!store._isManualHorizon) return;
            finalMsg = t("msg_not_on_cloud", "Cette instance n'existe pas sur le Cloud.");
        } else if (finalMsg.includes("introuvable localement") || finalMsg.toLowerCase().includes("not found locally")) {
            if (!store._isManualHorizon) return;
            finalMsg = t("msg_err_local_not_found", "Instance introuvable localement.");
        } else if (
            errCode === "UP_TO_DATE_CLOUD" ||
            finalMsg.includes("déjà à jour sur le Cloud") ||
            finalMsg.toLowerCase().includes("already up to date on cloud")
        ) {
            finalMsg = t("horizon_instance_cloud_up_to_date", "Instance déjà à jour sur le Cloud.");
        } else if (errCode === "UP_TO_DATE" || finalMsg.includes("déjà à jour") || finalMsg.toLowerCase().includes("already up to date")) {
            finalMsg = t("horizon_instance_up_to_date", "Instance déjà à jour.");
        } else if (
            errCode === "ROLLBACK_SUCCESS" ||
            finalMsg.includes("Rollback effectué avec succès") ||
            finalMsg.toLowerCase().includes("rollback completed")
        ) {
            finalMsg = t("horizon_rollback_success", "Rollback effectué avec succès.");
        } else if (
            errCode === "NO_ROLLBACK" ||
            finalMsg.includes("Aucune sauvegarde rollback") ||
            finalMsg.toLowerCase().includes("no rollback available")
        ) {
            finalMsg = t("horizon_no_rollback", "Aucun rollback disponible.");
        } else if (errCode === "CONFLICT_DETECTED" || finalMsg.toLowerCase().includes("conflict")) {
            finalMsg = t("horizon_conflict_detected", "Une version plus récente existe sur le Cloud.");
            setTimeout(async () => {
                const promptMsg = t(
                    "horizon_conflict_prompt",
                    "Une version plus récente de cette instance existe sur le Cloud (sauvegardée depuis un autre appareil).\n\nVoulez-vous forcer l'envoi et remplacer la sauvegarde distante ?",
                );
                const wantsForce = await showCustomConfirm(promptMsg, true);
                if (data.instance) {
                    const slug = safeDir(data.instance);
                    if (wantsForce) {
                        showToast(t("horizon_uploading", "Envoi de") + " " + data.instance + "...", "info");
                        store._isManualHorizon = true;
                        try {
                            await horizonApi.call(["--upload", slug, "--force"]);
                            await horizonScheduleCloudRefresh({ refreshQuota: true });
                        } finally {
                            store._isManualHorizon = false;
                        }
                    } else {
                        const wantsPull = await showCustomConfirm(
                            t(
                                "horizon_conflict_pull_prompt",
                                "Voulez-vous télécharger la version plus récente depuis le Cloud à la place ?",
                            ),
                            false,
                        );
                        if (wantsPull) {
                            showToast(t("horizon_syncing", "Synchronisation de") + " " + data.instance + "...", "info");
                            store._isManualHorizon = true;
                            try {
                                await horizonApi.call(["--sync", slug]);
                                await horizonScheduleCloudRefresh({ refreshQuota: true });
                            } finally {
                                store._isManualHorizon = false;
                            }
                        } else {
                            showToast(
                                t("horizon_conflict_kept", "Conflit conservé : aucune modification envoyée ou téléchargée."),
                                "info",
                            );
                        }
                    }
                }
            }, 300);
        } else if (errCode === "PORT_IN_USE" || finalMsg.includes("EADDRINUSE") || (finalMsg.toLowerCase().includes("port") && data.type === "ERROR")) {
            const portMatch = finalMsg.match(/\d{4,5}/);
            finalMsg = t("horizon_login_error_port", "Port déjà utilisé").replace("{port}", portMatch ? portMatch[0] : "");
        } else if (finalMsg.includes("Serveur Horizon prêt") || finalMsg.toLowerCase().includes("server ready")) {
            const portMatch = finalMsg.match(/\d{4,5}/);
            finalMsg = t("horizon_login_ready", "Prêt...").replace("{port}", portMatch ? portMatch[0] : "");
        } else if (
            errCode === "AUTH_SUCCESS" ||
            finalMsg.includes("Jeton sauvegardé") ||
            finalMsg.includes("Connexion réussie") ||
            finalMsg.toLowerCase().includes("token saved") ||
            finalMsg.toLowerCase().includes("authentication successful")
        ) {
            finalMsg = t("horizon_login_success", "Connexion réussie !");
        } else if (finalMsg.includes("session d'upload") || finalMsg.toLowerCase().includes("upload session")) {
            finalMsg = t("msg_err_cloud_session", "Erreur de session Cloud.");
        } else if (finalMsg.includes("401")) {
            finalMsg = t("msg_session_expired_cloud", "Session Cloud expirée.");
        } else if (finalMsg.includes("delta(s) appliqué(s)") || finalMsg.includes("Base +") || finalMsg.toLowerCase().includes("delta(s) applied")) {
            finalMsg = t("horizon_done_success", "récupérée et importée avec succès !");
        } else if (errCode === "DELETED_CLOUD" || finalMsg.includes("Supprimé du cloud") || finalMsg.toLowerCase().includes("deleted from cloud")) {
            finalMsg = t("horizon_deleted_cloud", "supprimée du Cloud avec succès.");
        }
        if (data.type === "SUCCESS" && !data.message) {
            if (data.mode === "FULL" || data.mode === "SMART") {
                finalMsg = t("horizon_upload_success", "sauvegardée sur le Cloud avec succès !");
            }
        }
        if (data.type !== "INFO" || finalMsg.includes(t("horizon_login_ready", "Prêt").split("(")[0])) {
            const nowTs = Date.now();
            const shouldSkipAuthToast = isHorizonAuthExpired && nowTs - _lastHorizonAuthExpiredToastTs < 5000;
            if (!shouldSkipAuthToast) {
                if (isHorizonAuthExpired) _lastHorizonAuthExpiredToastTs = nowTs;
                const realName = await getRealName(data.instance || "");
                const prefixName = realName ? `${realName} : ` : "";
                showToast(`${prefixName}${finalMsg}`, data.type.toLowerCase());
            }
        }
        if (data.type === "SUCCESS" && !store._isManualHorizon && !finalMsg.includes("Jeton") && !finalMsg.includes("Connexion")) {
            const refreshQuota =
                data.mode === "FULL" || data.mode === "SMART" || data.mode === "REPACK" || data.base !== undefined || data.deltas !== undefined;
            const safeSlug = safeDir(data.instance || "");
            const localInst = store.allInstances.find((i) => safeDir(i.name) === safeSlug);
            if (localInst) {
                try {
                    if (mergeInstanceConfigFromDisk) {
                        await mergeInstanceConfigFromDisk(safeSlug);
                    }
                } catch (e) {
                    console.error("Erreur màj instance.json après sync:", e);
                }

                localInst._iconCacheBuster = Date.now();
                await updateIconCache(localInst);
                renderUI();
                if (selectInstance && store.selectedInstanceIdx !== null && store.allInstances[store.selectedInstanceIdx] === localInst) {
                    selectInstance(store.selectedInstanceIdx);
                }
            }
            horizonScheduleCloudRefresh({ refreshQuota });
        }
    }
});

_openCloudContextMenu = (e: MouseEvent, instName: string, isLocal: boolean, cloudSlug: string | null = null) => {
    e.preventDefault();
    e.stopPropagation();
    store.cloudTarget = instName;
    store.cloudTargetSlug =
        cloudSlug || store._cloudRichData?.find((r: any) => r.name === instName || r.realName === instName)?.name || safeDir(instName);
    const menu = $("cloud-only-context-menu");
    if (!menu) return;
    const restoreItem = $("ctx-cloud-restore-item");
    const syncItem = $("ctx-cloud-sync-item");
    const uploadItem = $("ctx-cloud-upload-item");
    if (isLocal) {
        if (restoreItem) restoreItem.style.display = "none";
        if (syncItem) syncItem.style.display = "flex";
        if (uploadItem) uploadItem.style.display = "flex";
    } else {
        if (restoreItem) restoreItem.style.display = "flex";
        if (syncItem) syncItem.style.display = "none";
        if (uploadItem) uploadItem.style.display = "none";
    }
    menu.style.display = "flex";
    let x = e.clientX;
    let y = e.clientY;
    if (x + menu.offsetWidth > window.innerWidth) x = window.innerWidth - menu.offsetWidth - 5;
    if (y + menu.offsetHeight > window.innerHeight) y = window.innerHeight - menu.offsetHeight - 5;
    menu.style.left = x + "px";
    menu.style.top = y + "px";
};

const _cloudSyncLocks = new Set<string>();

_ctxRestoreCloud = async () => {
    const cloudMenu = $("cloud-only-context-menu");
    if (cloudMenu) cloudMenu.style.display = "none";
    closeGlobalSettings();
    const targetName = store.cloudTarget;
    if (!targetName) return;
    let iconData = "";
    let loader = "vanilla";
    let phantomGroup = "";
    if (store._cloudRichData) {
        const rich = store._cloudRichData.find((r: any) => r.name === targetName || safeDir(r.name) === safeDir(targetName));
        if (rich) {
            iconData = rich.iconData || "";
            loader = rich.loader || "vanilla";
            phantomGroup = (rich as any).group || "";
        }
    }
    const targetSlug =
        store.cloudTargetSlug ||
        store._cloudRichData?.find((r: any) => r.name === targetName || r.realName === targetName)?.name ||
        safeDir(targetName);
    if (_cloudSyncLocks.has(targetSlug)) {
        showToast(t("msg_sync_already_running", "Synchronisation déjà en cours pour cette instance."), "info");
        return;
    }
    _cloudSyncLocks.add(targetSlug);
    try {
        const existingIdx = store.allInstances.findIndex((i) => i.name === targetName || sameFolderSlug(safeDir(i.name), targetSlug));
        if (existingIdx === -1) {
            const phantom: any = {
                name: targetName,
                version: "...",
                loader,
                icon: iconData,
                ram: store.globalSettings.defaultRam.toString(),
                group: phantomGroup || t("lbl_group_general", "Général"),
            };
            store.allInstances.push(phantom);
            await updateIconCache(phantom);
            renderUI();
        }
        store._isManualHorizon = true;
        let syncResult: any;
        try {
            syncResult = await horizonApi.call(["--sync", targetSlug, "--force"]);
        } finally {
            store._isManualHorizon = false;
        }
        if (horizonOpFailed(syncResult)) {
            const idx = store.allInstances.findIndex((i) => i.name === targetName && i.version === "...");
            if (idx !== -1) store.allInstances.splice(idx, 1);
            renderUI();
            const errMsg =
                (syncResult?.lastJson && "message" in syncResult.lastJson && syncResult.lastJson.message) || "Erreur lors de la restauration du Cloud.";
            showToast(errMsg, "error");
            return;
        }
        const idx = store.allInstances.findIndex((i) => i.name === targetName || sameFolderSlug(safeDir(i.name), targetSlug));
        if (idx === -1) return;
        await horizonScheduleCloudRefresh({ refreshQuota: true });
        const instFolder = pathUtils.join(store.instancesRoot, safeDir(targetName));
        const jsonPath = pathUtils.join(instFolder, "instance.json");
        let inspected: any = null;
        try {
            inspected = await instanceApi.inspectFolder(instFolder);
        } catch (_) {}
        const realInst = inspected?.foundJson ? inspected.instanceJson : null;
        if (realInst) {
            const phantomInst = store.allInstances[idx];
            const safeIcon =
                phantomInst?.icon && (!realInst.icon || String(realInst.icon).startsWith("file://"))
                    ? phantomInst.icon
                    : typeof realInst.icon === "string"
                      ? realInst.icon
                      : iconData;
            store.allInstances[idx] = {
                name: targetName,
                version: String(realInst.version || "1.20.4"),
                loader: String(realInst.loader || loader || "vanilla"),
                loaderVersion: String(realInst.loaderVersion || ""),
                ram: String(realInst.ram || store.globalSettings.defaultRam),
                javaPath: "",
                jvmArgs: "",
                jvmProfile: typeof realInst.jvmProfile === "string" ? realInst.jvmProfile : "none",
                notes: typeof realInst.notes === "string" ? realInst.notes : "",
                icon: safeIcon,
                resW: String(realInst.resW || ""),
                resH: String(realInst.resH || ""),
                playTime: typeof realInst.playTime === "number" ? realInst.playTime : 0,
                lastPlayed: typeof realInst.lastPlayed === "number" ? realInst.lastPlayed : 0,
                sessionHistory: Array.isArray(realInst.sessionHistory) ? realInst.sessionHistory : [],
                group: typeof realInst.group === "string" ? realInst.group : t("lbl_group_general", "Général"),
                servers: Array.isArray(realInst.servers) ? realInst.servers : [],
                backupMode: ["none", "on_launch", "on_close"].includes(realInst.backupMode) ? realInst.backupMode : "none",
                backupLimit: Number(realInst.backupLimit) || 5,
                _iconCacheBuster: Date.now(),
            };
            if (mergeInstanceConfigFromDisk) {
                await mergeInstanceConfigFromDisk(targetSlug);
            }
        } else {
            const dVer = inspected?.detectedVersion || "1.20.4";
            const dLoader = inspected?.detectedLoader || "vanilla";
            const dLoaderVer = "";
            store.allInstances[idx] = {
                name: targetName,
                version: dVer,
                loader: loader !== "vanilla" ? loader : dLoader,
                loaderVersion: dLoaderVer,
                ram: store.globalSettings.defaultRam.toString(),
                javaPath: "",
                jvmArgs: "",
                jvmProfile: "none",
                notes: t("msg_old_cloud_backup", "Ancienne sauvegarde Cloud auto-détectée."),
                icon: iconData,
                resW: "",
                resH: "",
                playTime: 0,
                lastPlayed: 0,
                sessionHistory: [],
                group: t("lbl_group_general", "Général"),
                servers: [],
                backupMode: "none",
                backupLimit: 5,
            };
            try {
                safeWriteJSONAsync(jsonPath, store.allInstances[idx]);
            } catch (_) {}
            showToast(
                t("msg_old_cloud_detect", "Ancienne sauvegarde : Version auto-détectée en {v} ({l}).").replace("{v}", dVer).replace("{l}", dLoader),
                "info",
            );
        }
        await updateIconCache(store.allInstances[idx]);
        await safeWriteJSONAsync(store.instanceFile, store.allInstances);
        renderUI();
    } finally {
        _cloudSyncLocks.delete(targetSlug);
    }
};

_ctxDeleteCloudOnly = async () => {
    const cloudMenu = $("cloud-only-context-menu");
    if (cloudMenu) cloudMenu.style.display = "none";
    const baseMsg = t("msg_also_delete_cloud", 'Voulez-vous supprimer définitivement "{name}" du Cloud ?');
    const finalMsg = baseMsg.replace("{name}", store.cloudTarget || "");
    if (await showCustomConfirm(finalMsg, true)) {
        showToast(t("horizon_cloud_deleting", "Suppression du Cloud en cours..."), "info");
        const slug =
            store.cloudTargetSlug ||
            store._cloudRichData?.find((r: any) => r.name === store.cloudTarget || r.realName === store.cloudTarget)?.name ||
            safeDir(store.cloudTarget || "");
        await horizonApi.call(["--sync", "--delete", slug]);
        await horizonScheduleCloudRefresh({ refreshQuota: true });
    }
};

_ctxSyncCloudFromMenu = async () => {
    const cloudMenu = $("cloud-only-context-menu");
    if (cloudMenu) cloudMenu.style.display = "none";
    const targetName = store.cloudTarget;
    if (!targetName) return;
    const slug =
        store.cloudTargetSlug ||
        store._cloudRichData?.find((r: any) => r.name === targetName || r.realName === targetName)?.name ||
        safeDir(targetName);
    if (_cloudSyncLocks.has(slug)) {
        showToast(t("msg_sync_already_running", "Synchronisation déjà en cours pour cette instance."), "info");
        return;
    }
    _cloudSyncLocks.add(slug);
    showToast(t("horizon_downloading", "Téléchargement de") + " " + targetName + "...", "info");
    store._isManualHorizon = true;
    try {
        await horizonApi.call(["--sync", slug]);
        await mergeInstanceConfigFromDisk(slug);
        const inst = store.allInstances.find((i) => safeDir(i.name) === slug);
        if (inst) {
            inst._iconCacheBuster = Date.now();
            renderUI();
        }
        await horizonScheduleCloudRefresh({ refreshQuota: true });
    } finally {
        store._isManualHorizon = false;
        _cloudSyncLocks.delete(slug);
    }
};

_ctxUploadCloudFromMenu = async () => {
    const cloudMenu = $("cloud-only-context-menu");
    if (cloudMenu) cloudMenu.style.display = "none";
    const targetName = store.cloudTarget;
    if (!targetName) return;
    const slug =
        store.cloudTargetSlug ||
        store._cloudRichData?.find((r: any) => r.name === targetName || r.realName === targetName)?.name ||
        safeDir(targetName);
    showToast(t("horizon_uploading", "Envoi de") + " " + targetName + "...", "info");
    store._isManualHorizon = true;
    try {
        const inst = store.allInstances.find((i) => safeDir(i.name) === slug);
        if (inst && writeInstanceMetaForCloud) await writeInstanceMetaForCloud(inst);
        await horizonApi.call(["--upload", slug]);
        await horizonScheduleCloudRefresh({ refreshQuota: true });
    } finally {
        store._isManualHorizon = false;
    }
};

document.addEventListener("click", () => {
    const menuCloud = $("cloud-only-context-menu");
    if (menuCloud) menuCloud.style.display = "none";
});

_clearHorizonUpdateBadges = () => {
    const horizonBadge = $("horizon-update-badge");
    if (horizonBadge) horizonBadge.style.display = "none";
    const tabBadge = $("horizon-tab-badge");
    if (tabBadge) tabBadge.style.display = "none";
};

_horizonOpFailed = (result: unknown) => {
    if (result == null) return true;
    if (typeof result === "number") return result !== 0;
    const r = result as { exitCode?: number; lastJson?: { type?: string } };
    if (r.exitCode !== 0) return true;
    if (r.lastJson?.type === "ERROR") return true;
    return false;
};

_horizonScheduleCloudRefresh = async (opts: any = {}) => {
    const { refreshQuota = false } = opts;
    try {
        const listRes = await horizonApi.call(["--sync", "--list"]) as any;
        const lastJson = listRes?.lastJson as any;
        const lastErrCode = lastJson && "errorCode" in lastJson ? lastJson.errorCode : undefined;
        const lastMsg = lastJson && "message" in lastJson && lastJson.message ? String(lastJson.message) : "";
        const authExpired =
            lastErrCode === "AUTH_EXPIRED" || lastMsg.includes("Session expirée") || lastMsg.toLowerCase().includes("session expired");
        if (refreshQuota && !authExpired) await refreshHorizonQuotaSilent();
    } catch (e) {
        console.error("[Horizon] Rafraîchissement cloud:", e);
    }
};

_refreshHorizonQuota = async () => {
    const el = $("horizon-quota-zone");
    if (!el) return;
    if (!store._lastQuotaHtml) {
        try {
            const res = await horizonApi.readJson("cache", "horizon_quota_cache.json") as any;
            if (res?.exists && res.data && res.data.type === "QUOTA") {
                await renderHorizonQuotaPanel(el, res.data, false);
            }
        } catch (e: any) {
            if (e && e.code !== "ENOENT") console.error("[renderer.ts] Erreur silencieuse interceptée:", e.message || e);
        }
    }
    if (!store._lastQuotaHtml) {
        el.innerHTML = `<div class="u-s212">
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" class="u-s213">
                <path d="M21 12a9 9 0 0 0-9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"></path>
                <path d="M3 3v5h5"></path>
                <path d="M3 12a9 9 0 0 0 9 9 9.75 9.75 0 0 0 6.74-2.74L21 16"></path>
                <path d="M16 16h5v5"></path>
            </svg>
            <span>${escapeHTML(store.currentLangObj?.msg_loading || "Chargement...")}</span>
        </div>`;
    } else {
        el.innerHTML = store._lastQuotaHtml;
        el.querySelectorAll("[data-pct]").forEach((bar: Element) => {
            const htmlBar = bar as HTMLElement;
            htmlBar.style.width = `${htmlBar.dataset.pct || 0}%`;
        });
        el.querySelector("#btn-refresh-quota")?.addEventListener("click", () => {
            refreshHorizonQuota();
        });
    }
    await horizonApi.call(["--quota"]);
};

_refreshHorizonQuotaSilent = async () => {
    await horizonApi.call(["--quota"]);
};
export function setupCloudActions(): void {}
