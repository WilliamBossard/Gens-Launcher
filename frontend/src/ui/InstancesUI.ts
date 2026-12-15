import { updateRPC } from "../discord";
import { writeInstanceMetaForCloud } from "../launch/launchCore";
import { clearConsoleLogBuffer, resetLogLineCount, updateLaunchButton } from "../launch/launchUI";
import { appEvents } from "../events";
import { renderProgressiveList } from "./components/VirtualList";
import { store } from "../store";
import { escapeHTML, existsSafe, fetchWithTimeout, hideLoading, instanceNameTaken, isPathInsideDir, isSafeIconDataUri, pathToFileUrl, resolveHorizonFilePath, safeDir, safeWriteJSONAsync, sameFolderSlug, sameFsPath, showCustomConfirm, showLoading, showToast, sysLog, t, yieldUI } from "../utils";
import { getCachedScreenshot as _getCachedScreenshotImpl, invalidateScreenshotCache, sortSemverDesc } from "./instances/InstanceHelpers";
import { appApi, copyFileToSandbox, copyImageToSandbox, fsUtils, gameApi, getFilePath, horizonApi, instanceApi, ipcOn, pathUtils, shellUtils } from "../tauri/client";
import { checkAchievement } from "../achievements";
import { applyTheme } from "./theme";
import { closeModal, handleInstanceDoubleClick, toggleCategory } from "../uiCore";
import { closeManagedModal, openManagedModal } from "./ModalManager";
import { horizonOpFailed, horizonScheduleCloudRefresh } from "./cloudActions";
import { checkModpackUpdate } from "./ModsUI";
import { scanJavaVersions } from "./SettingsUI";
import { handleImport } from "../archives";
import { renderModsManager } from "../local/mods";
import { renderResourcePacksManager } from "../local/resourcepacks";
import { renderServersManager } from "../local/servers";
import { renderShadersManager } from "../local/shaders";

let _abortAutoLaunch: (...args: any[]) => any = () => {};
export function abortAutoLaunch(...args: any[]): any {
    return _abortAutoLaunch(...args);
}
let _closeEditModal: (...args: any[]) => any = () => {};
export function closeEditModal(...args: any[]): any {
    return _closeEditModal(...args);
}
let _closeInstanceModal: (...args: any[]) => any = () => {};
export function closeInstanceModal(...args: any[]): any {
    return _closeInstanceModal(...args);
}
let _copyInstance: (...args: any[]) => any = () => {};
export function copyInstance(...args: any[]): any {
    return _copyInstance(...args);
}
let _ctxDelete: (...args: any[]) => any = () => {};
export function ctxDelete(...args: any[]): any {
    return _ctxDelete(...args);
}
let _ctxDeleteShortcut: (...args: any[]) => any = () => {};
export function ctxDeleteShortcut(...args: any[]): any {
    return _ctxDeleteShortcut(...args);
}
let _ctxEdit: (...args: any[]) => any = () => {};
export function ctxEdit(...args: any[]): any {
    return _ctxEdit(...args);
}
let _ctxFolder: (...args: any[]) => any = () => {};
export function ctxFolder(...args: any[]): any {
    return _ctxFolder(...args);
}
let _ctxLaunch: (...args: any[]) => any = () => {};
export function ctxLaunch(...args: any[]): any {
    return _ctxLaunch(...args);
}
let _ctxShortcut: (...args: any[]) => any = () => {};
export function ctxShortcut(...args: any[]): any {
    return _ctxShortcut(...args);
}
let _deleteInstance: (...args: any[]) => any = () => {};
export function deleteInstance(...args: any[]): any {
    return _deleteInstance(...args);
}
let _dragInstanceStart: (...args: any[]) => any = () => {};
export function dragInstanceStart(...args: any[]): any {
    return _dragInstanceStart(...args);
}
let _dropInstanceOnGroup: (...args: any[]) => any = () => {};
export function dropInstanceOnGroup(...args: any[]): any {
    return _dropInstanceOnGroup(...args);
}
let _fetchLoaderVersions: (...args: any[]) => any = () => {};
export function fetchLoaderVersions(...args: any[]): any {
    return _fetchLoaderVersions(...args);
}
let _forceInjectOptions: (...args: any[]) => any = () => {};
export function forceInjectOptions(...args: any[]): any {
    return _forceInjectOptions(...args);
}
let _openContextMenu: (...args: any[]) => any = () => {};
export function openContextMenu(...args: any[]): any {
    return _openContextMenu(...args);
}
let _openDir: (...args: any[]) => any = () => {};
export function openDir(...args: any[]): any {
    return _openDir(...args);
}
let _openEditModal: (...args: any[]) => any = () => {};
export function openEditModal(...args: any[]): any {
    return _openEditModal(...args);
}
let _openIconGallery: (...args: any[]) => any = () => {};
export function openIconGallery(...args: any[]): any {
    return _openIconGallery(...args);
}
let _openInstanceModal: (...args: any[]) => any = () => {};
export function openInstanceModal(...args: any[]): any {
    return _openInstanceModal(...args);
}
let _previewInstanceIcon: (...args: any[]) => any = () => {};
export function previewInstanceIcon(...args: any[]): any {
    return _previewInstanceIcon(...args);
}
let _processAutoLaunch: (...args: any[]) => any = () => {};
export function processAutoLaunch(...args: any[]): any {
    return _processAutoLaunch(...args);
}
let _renderUI: (...args: any[]) => any = () => {};
export function renderUI(...args: any[]): any {
    return _renderUI(...args);
}
let _repairInstance: (...args: any[]) => any = () => {};
export function repairInstance(...args: any[]): any {
    return _repairInstance(...args);
}
let _saveEdit: (...args: any[]) => any = () => {};
export function saveEdit(...args: any[]): any {
    return _saveEdit(...args);
}
let _saveInstance: (...args: any[]) => any = () => {};
export function saveInstance(...args: any[]): any {
    return _saveInstance(...args);
}
let _scheduleSearch: (...args: any[]) => any = () => {};
export function scheduleSearch(...args: any[]): any {
    return _scheduleSearch(...args);
}
let _selectGalleryIcon: (...args: any[]) => any = () => {};
export function selectGalleryIcon(...args: any[]): any {
    return _selectGalleryIcon(...args);
}
let _selectInstance: (...args: any[]) => any = () => {};
export function selectInstance(...args: any[]): any {
    return _selectInstance(...args);
}
let _switchTab: (...args: any[]) => any = () => {};
export function switchTab(...args: any[]): any {
    return _switchTab(...args);
}
let _toggleEditSnapshots: (...args: any[]) => any = () => {};
export function toggleEditSnapshots(...args: any[]): any {
    return _toggleEditSnapshots(...args);
}
let _updateEditLoaderVersions: (...args: any[]) => any = () => {};
export function updateEditLoaderVersions(...args: any[]): any {
    return _updateEditLoaderVersions(...args);
}
let _updateIconCache: (...args: any[]) => any = () => {};
export function updateIconCache(...args: any[]): any {
    return _updateIconCache(...args);
}
let _updateJvmDesc: (...args: any[]) => any = () => {};
export function updateJvmDesc(...args: any[]): any {
    return _updateJvmDesc(...args);
}
let _updateLoaderVersions: (...args: any[]) => any = () => {};
export function updateLoaderVersions(...args: any[]): any {
    return _updateLoaderVersions(...args);
}
let _updateVersionList: (...args: any[]) => any = () => {};
export function updateVersionList(...args: any[]): any {
    return _updateVersionList(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;
const shell = shellUtils;

const getCachedScreenshot = (inst: any) => _getCachedScreenshotImpl(inst, store.instancesRoot);

export { invalidateScreenshotCache };

export function setupInstances(): void {
    appEvents.on("ui:render", () => _renderUI());
    appEvents.on("launch:abort-auto", () => _abortAutoLaunch());
    const $ = (id: string): any => document.getElementById(id);
    const _loaderVersionsCache = new Map<string, { versions: string[]; expiresAt: number }>();
    const LOADER_CACHE_TTL_MS = 5 * 60 * 1000;

    async function fetchLoaderVersions(loader: string, mcVer: string): Promise<string[]> {
        const cacheKey = `${loader}:${mcVer}`;
        const cached = _loaderVersionsCache.get(cacheKey);
        if (cached && cached.expiresAt > Date.now()) {
            return cached.versions;
        }
        const fetchFn = (u: string, opts: any = undefined): Promise<any> =>
            typeof window !== "undefined" && typeof fetchWithTimeout === "function"
                ? fetchWithTimeout(u, { timeout: 10000, ...(opts || {}) })
                : fetch(u, opts);

        const cacheAndReturn = (list: string[]): string[] => {
            _loaderVersionsCache.set(cacheKey, { versions: list, expiresAt: Date.now() + LOADER_CACHE_TTL_MS });
            return list;
        };

        if (loader === "fabric") {
            const res = await fetchFn(`https://meta.fabricmc.net/v2/versions/loader/${mcVer}`);
            if (!res.ok) throw new Error(`Fabric API HTTP ${res.status}`);
            return cacheAndReturn((await res.json()).map((d: any) => d.loader.version));
        }
        if (loader === "quilt") {
            const res = await fetchFn(`https://meta.quiltmc.org/v3/versions/loader/${mcVer}`);
            if (!res.ok) throw new Error(`Quilt API HTTP ${res.status}`);
            const data = await res.json();
            const versions = data.map((d: any) => d.loader.version);
            return cacheAndReturn(versions.sort(sortSemverDesc));
        }
        if (loader === "forge") {
            const res = await gameApi.fetchForgeVersions(mcVer);
            if (res?.success && Array.isArray(res.versions) && res.versions.length > 0) {
                return cacheAndReturn([...res.versions].sort(sortSemverDesc));
            }
            throw new Error(res?.error || `Forge API introuvable pour MC ${mcVer}`);
        }
        if (loader === "neoforge") {
            const parts = mcVer.split(".");
            let prefix = "";
            if (parts[0] === "1") {
                const p1 = parts[1] || "0";
                const p2 = parts[2] || "0";
                prefix = `${p1}.${p2}.`;
            } else {
                prefix = `${parts[0]}.${parts[1] || "0"}.`;
            }
            const neoRes = await fetchFn("https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml");
            if (!neoRes.ok) throw new Error(`NeoForge API HTTP ${neoRes.status}`);
            const neoDoc = new DOMParser().parseFromString(await neoRes.text(), "text/xml");
            const allVers = Array.from(neoDoc.querySelectorAll("version")).map((v) => v.textContent || "");
            return cacheAndReturn(allVers.filter((v) => v.startsWith(prefix)).sort(sortSemverDesc));
        }
        return [];
    }
    _fetchLoaderVersions = fetchLoaderVersions;

    _updateVersionList = (showSnapshots: boolean) => {
        const select1 = $("new-version") as HTMLSelectElement | null;
        const select2 = $("catalog-version") as HTMLSelectElement | null;
        const frag1 = document.createDocumentFragment();
        const frag2 = document.createDocumentFragment();
        store.rawVersions.forEach((v: any) => {
            if (showSnapshots || v.type === "release") {
                const opt1 = document.createElement("option");
                opt1.value = v.id;
                opt1.textContent = v.id;
                frag1.appendChild(opt1);
                const opt2 = document.createElement("option");
                opt2.value = v.id;
                opt2.textContent = v.id;
                frag2.appendChild(opt2);
            }
        });
        if (select1) {
            select1.innerHTML = "";
            select1.appendChild(frag1);
        }
        if (select2) {
            select2.innerHTML = "";
            select2.appendChild(frag2);
        }
        updateLoaderVersions();
    };

    _updateLoaderVersions = async () => {
        const mcVer = $("new-version")?.value || "";
        const loader = $("new-loader")?.value || "vanilla";
        const container = $("loader-version-container");
        const select = $("new-loader-version");
        if (!select) return;
        select.innerHTML = "";
        const loadingOpt = document.createElement("option");
        loadingOpt.textContent = t("msg_loading", "Chargement...");
        select.appendChild(loadingOpt);
        if (loader === "vanilla") {
            if (container) container.style.display = "none";
            return;
        }
        if (container) container.style.display = "block";
        try {
            const versions = await fetchLoaderVersions(loader, mcVer);
            select.innerHTML = "";
            if (versions.length === 0) {
                const emptyOpt = document.createElement("option");
                emptyOpt.value = "";
                emptyOpt.textContent = t("msg_loader_incompat_ver", `${loader} — Incompatible avec MC ${mcVer}`).replace("{ver}", mcVer);
                select.appendChild(emptyOpt);
            } else {
                const frag = document.createDocumentFragment();
                versions.forEach((v) => {
                    const opt = document.createElement("option");
                    opt.value = v;
                    opt.textContent = v;
                    frag.appendChild(opt);
                });
                select.appendChild(frag);
            }
        } catch (_) {
            select.innerHTML = "";
            const errOpt = document.createElement("option");
            errOpt.value = "";
            errOpt.textContent = t("msg_loader_incompat_ver", `${loader} — Incompatible avec MC ${mcVer}`).replace("{ver}", mcVer);
            select.appendChild(errOpt);
        }
    };

    _selectInstance = async (i: number) => {
        const isNewInstance = store.selectedInstanceIdx !== i;
        store.selectedInstanceIdx = i;
        const inst = store.allInstances[i];
        $("action-panel").style.opacity = "1";
        $("action-panel").style.pointerEvents = "auto";
        $("panel-title").textContent = inst.name;
        $("btn-mods").style.display = inst.loader === "vanilla" ? "none" : "block";
        $("panel-stats").style.display = "block";
        const updateBtn = $("btn-update-modpack");
        if (updateBtn) {
            updateBtn.style.display = "none";
            if (inst.modrinthId && isNewInstance && checkModpackUpdate) {
                checkModpackUpdate(inst);
            }
        }
        const h = Math.floor((inst.playTime || 0) / 3600000);
        const m = Math.floor(((inst.playTime || 0) % 3600000) / 60000);
        $("stat-time").textContent = `${h}h ${m}m`;
        $("stat-last").textContent = inst.lastPlayed ? new Date(inst.lastPlayed).toLocaleDateString() : t("lbl_never", "Jamais");
        const appBg = $("app-background");
        const root = document.documentElement;
        const imgPath = await getCachedScreenshot(inst);
        if (store.selectedInstanceIdx !== i || store.allInstances[i] !== inst) return;
        if (imgPath) {
            const th = store.globalSettings.theme || { dim: 0.5, blur: 5, panelOpacity: 0.6 };
            const disableTransp = store.globalSettings.disableTransparency;
            const op = disableTransp ? 1 : th.panelOpacity !== undefined ? th.panelOpacity : 0.6;
            appBg.style.backgroundImage = `url("${pathToFileUrl(imgPath.replace(/\\/g, "/"))}")`;
            appBg.style.filter = disableTransp ? "none" : `blur(${th.blur}px) brightness(${1 - th.dim})`;
            root.style.setProperty("--bg-main", `rgba(30, 30, 30, ${Math.max(0, op - 0.2)})`);
            root.style.setProperty("--bg-panel", `rgba(45, 45, 48, ${op})`);
            root.style.setProperty("--bg-toolbar", `rgba(51, 51, 55, ${Math.min(1, op + 0.05)})`);
        } else if (applyTheme) {
            applyTheme();
        }
        if (isNewInstance) {
            const logOutput = $("log-output");
            if (logOutput) logOutput.innerHTML = "";
            if (typeof resetLogLineCount === "function") resetLogLineCount();
            if (typeof clearConsoleLogBuffer === "function") clearConsoleLogBuffer();
        }
        document.querySelectorAll(".instance-card").forEach((card) => {
            if (parseInt(card.getAttribute("data-index") || "0", 10) === i) card.classList.add("active");
            else card.classList.remove("active");
        });
        if (!store.isGameRunning) updateRPC();
        updateLaunchButton();
    };

    _openInstanceModal = () => {
        $("new-name").value = "";
        $("new-name").style.borderColor = "var(--border)";
        $("new-loader").value = "vanilla";
        $("new-version").selectedIndex = 0;
        $("new-ram-input").value = store.globalSettings.defaultRam;
        $("new-ram-slider").value = store.globalSettings.defaultRam;
        $("modal-instance").style.display = "flex";
        updateLoaderVersions();
    };

    _closeInstanceModal = () => {
        $("modal-instance").style.display = "none";
    };

    _updateJvmDesc = () => {
        document.querySelectorAll(".jvm-desc").forEach((el) => {
            (el as HTMLElement).style.display = "none";
        });
        const val = $("edit-jvm-profile").value;
        const descEl = $("jvm-desc-" + val);
        if (descEl) descEl.style.display = "block";
    };

    _openEditModal = async (targetTab = "tab-general") => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        let ramMB = inst.ram ? parseInt(String(inst.ram), 10) : store.globalSettings.defaultRam;
        if (ramMB < 128) ramMB = ramMB * 1024;
        const searchBar = $("local-mod-search");
        if (searchBar) searchBar.value = "";
        $("edit-modal-title").textContent = `${t("btn_settings")} : ${inst.name}`;
        $("edit-name").value = inst.name;
        $("edit-group").value = inst.group || "";
        $("edit-ram-input").value = ramMB;
        $("edit-ram-slider").value = ramMB;
        scanJavaVersions("edit-javapath", true, false, inst.javaPath || "");
        $("edit-res-w").value = inst.resW || "";
        $("edit-res-h").value = inst.resH || "";
        $("edit-jvmargs").value = inst.jvmArgs || "";
        $("edit-launchargs").value = inst.launchArgs || "";
        $("edit-prelaunch-cmd").value = inst.preLaunchCmd || "";
        $("edit-jvm-profile").value = inst.jvmProfile || "none";
        updateJvmDesc();
        $("edit-notes").value = inst.notes || "";
        const instFolder = path.join(store.instancesRoot, safeDir(inst.name));
        let resolvedIcon = inst.icon;
        if (!resolvedIcon || resolvedIcon === "") {
            const foundIcon = await instanceApi.findIcon(instFolder).catch(() => null);
            if (foundIcon?.path) {
                resolvedIcon = pathToFileUrl(foundIcon.path.replace(/\\/g, "/"));
            } else {
                resolvedIcon = (store.defaultIcons as any)[inst.loader] || store.defaultIcons.vanilla;
            }
        }
        $("edit-icon-preview").src = resolvedIcon;
        $("edit-backup-mode").value = inst.backupMode || "none";
        $("edit-backup-limit").value = inst.backupLimit || 5;
        if ($("edit-disable-horizon")) {
            $("edit-disable-horizon").checked = !!inst.disableHorizon;
        }
        const selSelect = $("edit-horizon-selective-profile") as HTMLSelectElement | null;
        const selBadge = $("edit-horizon-selective-badge");
        const selNotice = $("edit-horizon-selective-notice");
        if (selSelect) {
            Promise.all([horizonApi.getSettings(), horizonApi.checkStatus()])
                .then(([hSettings, hStatus]) => {
                    const v = String(hStatus?.localVersion || "").replace(/^v/i, "").split(/[-+]/)[0].trim();
                    const [maj = 0, min = 0, pat = 0] = v ? v.split(".").map((n: string) => parseInt(n, 10) || 0) : [0, 0, 0];
                    const is143 = maj > 1 || (maj === 1 && (min > 4 || (min === 4 && pat >= 3)));
                    const globalEnabled = Boolean(hSettings && hSettings.selectiveSync === true);
                    selSelect.value = hSettings?.selectiveProfiles?.[inst.name] || "FULL";
                    selSelect.disabled = !is143;
                    if (!is143) {
                        if (selBadge) selBadge.textContent = `(${t("horizon_requires_143", "Requiert Horizon v1.4.3+")})`;
                        if (selNotice) {
                            selNotice.textContent = t(
                                "horizon_selective_need_v143_notice",
                                "Mettez à jour Horizon vers la v1.4.3+ puis activez « Sauvegarde sélective par instance » dans Paramètres → Horizon.",
                            );
                            selNotice.classList.remove("is-hidden");
                        }
                    } else if (!globalEnabled) {
                        if (selBadge) selBadge.textContent = `(${t("horizon_selective_global_off_badge", "Option globale désactivée")})`;
                        if (selNotice) {
                            selNotice.textContent = t(
                                "horizon_selective_global_off_notice",
                                "Activez d'abord « Sauvegarde sélective par instance » dans Paramètres → Horizon pour que ce profil soit appliqué.",
                            );
                            selNotice.classList.remove("is-hidden");
                        }
                    } else {
                        if (selBadge) selBadge.textContent = "";
                        if (selNotice) {
                            selNotice.textContent = "";
                            selNotice.classList.add("is-hidden");
                        }
                    }
                    selSelect.onchange = () => {
                        if (is143 && !globalEnabled && selSelect.value !== "FULL") {
                            showToast(
                                t(
                                    "horizon_selective_global_off_notice",
                                    "Activez d'abord « Sauvegarde sélective par instance » dans Paramètres → Horizon pour que ce profil soit appliqué.",
                                ),
                                "info",
                            );
                        }
                    };
                })
                .catch(() => {});
        }
        const versionSelect = $("edit-mc-version");
        if (versionSelect) {
            const showBeta = $("edit-show-snapshots")?.checked || false;
            const frag = document.createDocumentFragment();
            let foundVer = false;
            (store.rawVersions || []).forEach((v: any) => {
                if (showBeta || v.type === "release") {
                    const opt = document.createElement("option");
                    opt.value = v.id;
                    opt.textContent = v.id;
                    if (v.id === inst.version) {
                        opt.selected = true;
                        foundVer = true;
                    }
                    frag.appendChild(opt);
                }
            });
            if (!foundVer && inst.version) {
                const opt = document.createElement("option");
                opt.value = inst.version;
                opt.textContent = inst.version;
                opt.selected = true;
                frag.insertBefore(opt, frag.firstChild);
            }
            versionSelect.innerHTML = "";
            versionSelect.appendChild(frag);
        }
        const loaderSelect = $("edit-loader-type");
        if (loaderSelect) {
            loaderSelect.value = inst.loader || "vanilla";
            updateEditLoaderVersions();
        }
        const btnModsTab = $("tab-btn-mods");
        if (inst.loader === "vanilla") {
            btnModsTab.style.display = "none";
            if (targetTab === "tab-mods") targetTab = "tab-general";
        } else {
            btnModsTab.style.display = "block";
        }
        switchTab(targetTab);
        openManagedModal("modal-edit");
        document.querySelectorAll("#modal-edit .settings-content").forEach((el) => {
            el.scrollTop = 0;
        });
    };

    let _editLoaderSeq = 0;
    _updateEditLoaderVersions = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const loaderSelect = $("edit-loader-type");
        const versionSelect = $("edit-mc-version");
        const loaderVerContainer = $("edit-loader-version-container");
        const loaderVerSelect = $("edit-loader-version");
        if (!loaderSelect || !loaderVerSelect) return;
        const loader = loaderSelect.value;
        const mcVer = versionSelect ? versionSelect.value : inst?.version || "";
        const seq = ++_editLoaderSeq;
        if (loader === "vanilla") {
            if (loaderVerContainer) loaderVerContainer.style.display = "none";
            return;
        }
        if (loaderVerContainer) loaderVerContainer.style.display = "block";
        loaderVerSelect.innerHTML = `<option>${t("msg_loading", "Chargement...")}</option>`;
        try {
            const versions = await fetchLoaderVersions(loader, mcVer);
            if (seq !== _editLoaderSeq) return;
            loaderVerSelect.innerHTML = "";
            if (versions.length === 0) {
                loaderVerSelect.innerHTML = `<option value="">${t("msg_no_loader_compat", "Incompatible avec cette version")}</option>`;
            } else {
                const frag = document.createDocumentFragment();
                let foundLoader = false;
                const currentLoaderVer = inst ? inst.loaderVersion || "" : "";
                versions.forEach((v) => {
                    const opt = document.createElement("option");
                    opt.value = v;
                    opt.textContent = v;
                    if (v === currentLoaderVer) {
                        opt.selected = true;
                        foundLoader = true;
                    }
                    frag.appendChild(opt);
                });
                if (!foundLoader && inst) {
                    const opt = document.createElement("option");
                    opt.value = currentLoaderVer;
                    opt.textContent = currentLoaderVer || t("msg_unknown_version", "Inconnue (Local)");
                    opt.selected = true;
                    frag.insertBefore(opt, frag.firstChild);
                }
                loaderVerSelect.appendChild(frag);
            }
        } catch (_) {
            const isOffline = store.globalSettings.offlineMode || !store.isTrulyOnline;
            const currentLoaderVer = inst ? inst.loaderVersion || "" : "";
            const safeLoaderVer = escapeHTML(currentLoaderVer);
            const fallbackText = isOffline ? t("msg_offline_short", "Offline") : t("msg_error_short", "Error");
            loaderVerSelect.innerHTML = `<option value="${safeLoaderVer}">${safeLoaderVer ? safeLoaderVer + " (" + fallbackText + ")" : fallbackText}</option>`;
        }
    };

    _toggleEditSnapshots = () => {
        const versionSelect = $("edit-mc-version");
        const showBeta = $("edit-show-snapshots")?.checked || false;
        if (!versionSelect) return;
        const currentVal = versionSelect.value;
        const frag = document.createDocumentFragment();
        (store.rawVersions || []).forEach((v: any) => {
            if (showBeta || v.type === "release") {
                const opt = document.createElement("option");
                opt.value = v.id;
                opt.textContent = v.id;
                if (v.id === currentVal) opt.selected = true;
                frag.appendChild(opt);
            }
        });
        versionSelect.innerHTML = "";
        versionSelect.appendChild(frag);
    };

    _closeEditModal = () => {
        document.querySelectorAll("#modal-edit .settings-content").forEach((el) => {
            el.scrollTop = 0;
        });
        closeManagedModal("modal-edit");
        store.pendingIconPath = null;
    };

    _saveInstance = async () => {
        const nameInput = $("new-name");
        const name = nameInput.value.trim();
        if (!name) {
            nameInput.style.borderColor = "#f87171";
            showToast(t("msg_err_name_req", "Le nom de l'instance est obligatoire !"), "error");
            return;
        }
        const safeFolderName = safeDir(name);
        if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i.test(safeFolderName)) {
            nameInput.style.borderColor = "#f87171";
            showToast(t("msg_err_reserved_name", "Ce nom est invalide car réservé par le système."), "error");
            return;
        }
        if (instanceNameTaken(name)) {
            nameInput.style.borderColor = "#f87171";
            showToast(t("msg_err_similar_name", "Une instance avec un nom similaire (même dossier) existe déjà !"), "error");
            return;
        }
        const version = $("new-version").value;
        if (!version) {
            showToast(t("msg_err_no_version", "Aucune version disponible. Vérifiez votre connexion internet et réessayez."), "error");
            return;
        }

        const selectedLoader = $("new-loader").value;
        if (selectedLoader !== "vanilla") {
            const loaderVerEl = $("new-loader-version");
            const loaderVerVal = loaderVerEl ? loaderVerEl.value : "";
            const isIncompat = !loaderVerVal || loaderVerEl?.options[0]?.text?.includes("Incompatible");
            if (isIncompat) {
                showToast(
                    t(
                        "msg_loader_incompat_toast",
                        `${selectedLoader.charAt(0).toUpperCase() + selectedLoader.slice(1)} n'est pas encore disponible pour MC ${version}. Choisissez une autre version ou passez en Vanilla.`,
                    )
                        .replace("{loader}", selectedLoader.charAt(0).toUpperCase() + selectedLoader.slice(1))
                        .replace("{ver}", version),
                    "error",
                );
                return;
            }
        }
        const destFolder = path.join(store.instancesRoot, safeFolderName);
        try {
            await fs.promises.mkdir(destFolder, { recursive: true });
        } catch (e: any) {
            sysLog("Erreur création dossier instance: " + e.message, true);
            showToast(t("msg_err_create_folder", "Erreur système : Impossible de créer le dossier."), "error");
            return;
        }
        let rawRam = parseInt($("new-ram-input").value, 10) || 4096;
        if (rawRam < 128) rawRam = rawRam * 1024;
        rawRam = Math.max(1024, rawRam);
        const newInst: any = {
            name,
            version: $("new-version").value,
            loader: $("new-loader").value,
            loaderVersion: $("new-loader").value === "vanilla" ? "" : $("new-loader-version").value,
            ram: String(rawRam),
            javaPath: "",
            jvmArgs: "",
            launchArgs: "",
            preLaunchCmd: "",
            jvmProfile: "none",
            notes: "",
            icon: "",
            resW: "",
            resH: "",
            playTime: 0,
            lastPlayed: 0,
            sessionHistory: [],
            group: "",
            servers: [],
            backupMode: "none",
            backupLimit: 5,
            _localConfigUpdatedAt: Date.now(),
        };
        await updateIconCache(newInst);
        store.allInstances.push(newInst);
        store.globalSettings.totalInstancesCreated = (store.globalSettings.totalInstancesCreated || 0) + 1;
        safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        safeWriteJSONAsync(store.instanceFile, store.allInstances);
        sysLog(`[INSTANCE] Nouvelle instance créée : "${newInst.name}" (${newInst.loader} ${newInst.version})`);
        if (store.allInstances.length >= 5 && checkAchievement) checkAchievement("architect");
        await instanceApi.injectDefaultFiles(destFolder, true, true)
            .catch(() => false);
        try {
            await fs.promises.writeFile(path.join(destFolder, "instance.json"), JSON.stringify(newInst, null, 2));
        } catch (e: any) {
            if (e && e.code !== "ENOENT") console.warn("Ignored error in InstancesUI.ts:", e);
        }
        await writeInstanceMetaForCloud(newInst, { preserveTimestamp: true });
        renderUI();
        closeInstanceModal();
    };

    _forceInjectOptions = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const destFolder = path.join(store.instancesRoot, safeDir(inst.name));
        const success = await instanceApi.injectDefaultFiles(destFolder, true, true)
            .catch(() => false);
        if (success) {
            showToast(t("msg_options_injected", "Profil par défaut injecté avec succès !"), "success");
        } else if (showToast) {
            showToast(t("msg_err_no_default_profile", "Aucun profil par défaut configuré."), "error");
        }
    };

    _saveEdit = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst: any = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const newName = $("edit-name").value.trim();
        const oldInstName = inst.name;
        if (!newName) {
            showToast(t("msg_err_name_req", "Le nom de l'instance est obligatoire !"), "error");
            return;
        }
        const safeOldName = safeDir(inst.name);
        const safeNewName = safeDir(newName);
        const folderChanged = !sameFolderSlug(safeOldName, safeNewName);
        const caseOnlyRename = folderChanged === false && safeOldName !== safeNewName;
        if ((folderChanged || caseOnlyRename) && store.activeInstances.has(inst.name)) {
            showToast(t("msg_err_rename_running", "Impossible de renommer une instance en cours d'exécution."), "error");
            return;
        }
        if (newName !== inst.name || folderChanged || caseOnlyRename) {
            if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?$/i.test(safeNewName)) {
                showToast(t("msg_err_reserved_name", "Ce nom est invalide car réservé par le système."), "error");
                return;
            }
            if (instanceNameTaken(newName, store.selectedInstanceIdx)) {
                showToast(t("msg_err_similar_name", "Une instance avec un nom similaire (même dossier) existe déjà !"), "error");
                return;
            }
            const oldFolder = path.join(store.instancesRoot, safeOldName);
            const newFolder = path.join(store.instancesRoot, safeNewName);
            const needsDiskRename = !sameFsPath(oldFolder, newFolder) || caseOnlyRename;
            if (needsDiskRename && (folderChanged || caseOnlyRename)) {
                const newExists = await existsSafe(newFolder);
                const oldExists = await existsSafe(oldFolder);
                const sameDir = newExists && sameFsPath(oldFolder, newFolder);
                if (newExists && oldExists && !sameDir) {
                    showToast(t("msg_err_folder_exists", "Un dossier portant ce nom existe déjà sur le disque. Renommage annulé."), "error");
                    return;
                }
                try {
                    if (oldExists && (!newExists || sameDir)) {
                        if (sameDir && caseOnlyRename) {
                            const tmpFolder = oldFolder + ".__gens_rename_" + Date.now();
                            await fs.promises.rename(oldFolder, tmpFolder);
                            await fs.promises.rename(tmpFolder, newFolder);
                        } else if (!sameDir) {
                            await fs.promises.rename(oldFolder, newFolder);
                        }
                        if (inst.icon?.includes(safeOldName)) {
                            inst.icon = inst.icon.replace(`/${safeOldName}/`, `/${safeNewName}/`);
                        }
                        inst.name = newName;
                        {
                            let preRam = parseInt($("edit-ram-input").value, 10) || 4096;
                            if (preRam < 128) preRam = preRam * 1024;
                            inst.ram = String(Math.max(1024, preRam));
                            inst.group = $("edit-group").value.trim();
                            inst.javaPath = $("edit-javapath").value;
                            inst.jvmArgs = $("edit-jvmargs").value;
                            inst.launchArgs = $("edit-launchargs").value;
                            inst.preLaunchCmd = $("edit-prelaunch-cmd").value;
                            inst.jvmProfile = $("edit-jvm-profile").value;
                            inst.notes = $("edit-notes").value;
                            inst.backupMode = $("edit-backup-mode").value;
                            inst.backupLimit = parseInt($("edit-backup-limit").value, 10) || 5;
                            if ($("edit-disable-horizon")) inst.disableHorizon = $("edit-disable-horizon").checked;
                        }
                        if (store.horizonActive && !inst.disableHorizon && safeNewName !== safeOldName) {
                            const wasOnCloud =
                                !Array.isArray(store._cloudInstances) ||
                                store._cloudInstances.some((c: any) => sameFolderSlug(safeDir(c.name || ""), safeOldName));
                            if (wasOnCloud) {
                                void (async () => {
                                    try {
                                        await writeInstanceMetaForCloud(inst);
                                        const uploadRes = await horizonApi.call(["--upload", safeNewName]);
                                        if (horizonOpFailed(uploadRes)) {
                                            showToast(
                                                t(
                                                    "msg_err_cloud_rename_upload",
                                                    "Renommage local effectué, mais l'envoi Cloud a échoué : l'ancienne sauvegarde Cloud a été conservée.",
                                                ),
                                                "error",
                                            );
                                        } else {
                                            await horizonApi.call(["--sync", "--delete", safeOldName]);
                                            await horizonApi.renameInstance(safeOldName, safeNewName).catch(() => false);
                                            horizonScheduleCloudRefresh();
                                        }
                                    } catch (_) {}
                                })();
                            }
                        }
                    }
                } catch (err) {
                    console.error("Erreur de renommage:", err);
                    showToast(t("msg_err_rename_folder", "Erreur système : Impossible de renommer le dossier."), "error");
                    return;
                }
            }
            invalidateScreenshotCache(inst.name);
        }
        let rawRam = parseInt($("edit-ram-input").value, 10) || 4096;
        if (rawRam < 128) rawRam = rawRam * 1024;
        inst.ram = String(Math.max(1024, rawRam));
        inst.name = newName;
        inst.group = $("edit-group").value.trim();
        inst.javaPath = $("edit-javapath").value;
        inst.resW = $("edit-res-w").value;
        inst.resH = $("edit-res-h").value;
        if (inst.resW) {
            const w = parseInt(String(inst.resW), 10);
            inst.resW = Number.isNaN(w) ? "" : String(Math.max(320, Math.min(7680, w)));
        }
        if (inst.resH) {
            const h = parseInt(String(inst.resH), 10);
            inst.resH = Number.isNaN(h) ? "" : String(Math.max(240, Math.min(4320, h)));
        }
        inst.jvmArgs = $("edit-jvmargs").value;
        inst.launchArgs = $("edit-launchargs").value;
        inst.preLaunchCmd = $("edit-prelaunch-cmd").value;
        inst.jvmProfile = $("edit-jvm-profile").value;
        inst.notes = $("edit-notes").value;
        inst.backupMode = $("edit-backup-mode").value;
        inst.backupLimit = parseInt($("edit-backup-limit").value, 10) || 5;
        if ($("edit-disable-horizon")) {
            inst.disableHorizon = $("edit-disable-horizon").checked;
        }
        const selSelectSave = $("edit-horizon-selective-profile") as HTMLSelectElement | null;
        if (selSelectSave && !selSelectSave.disabled) {
            try {
                const hSettings = await horizonApi.getSettings();
                const profiles = { ...(hSettings?.selectiveProfiles || {}) };
                if (selSelectSave.value && selSelectSave.value !== "FULL") {
                    profiles[inst.name] = selSelectSave.value;
                    if (!hSettings?.selectiveSync) {
                        showToast(
                            t(
                                "horizon_selective_global_off_notice",
                                "Activez d'abord « Sauvegarde sélective par instance » dans Paramètres → Horizon pour que ce profil soit appliqué.",
                            ),
                            "info",
                        );
                    }
                } else {
                    delete profiles[inst.name];
                }
                await horizonApi.saveSettings({ selectiveProfiles: profiles });
            } catch (_) {}
        }
        const editVersionEl = $("edit-mc-version");
        const editLoaderEl = $("edit-loader-type");
        const editLoaderVerEl = $("edit-loader-version");
        if (editVersionEl && editLoaderEl) {
            const newVersion = editVersionEl.value;
            const newLoader = editLoaderEl.value;
            const newLoaderVer = editLoaderVerEl ? editLoaderVerEl.value : "";
            const isUnknownLocal = editLoaderVerEl?.options[editLoaderVerEl.selectedIndex]?.textContent.includes("Local");
            const loaderVerEmpty = !newLoaderVer && newLoader !== "vanilla" && !isUnknownLocal;
            if (loaderVerEmpty) {
                showToast(
                    t("msg_loader_no_compat", `Le loader ${newLoader} n'est pas encore disponible pour MC ${newVersion}. Passé en Vanilla.`),
                    "error",
                );
                inst.loader = "vanilla";
                inst.loaderVersion = "";
            } else {
                const isLoadingVer = !newLoaderVer || newLoaderVer.includes("Chargement") || newLoaderVer.includes("...") || newLoaderVer.includes("Incompatible");
                if (newLoaderVer.includes("Incompatible")) {
                    showToast(t("msg_loader_no_compat", "Ce loader n'est pas compatible avec cette version."), "error");
                }
                const safeOldVersion = inst.version || "";
                const safeOldLoader = inst.loader || "vanilla";
                const safeOldLoaderVer = inst.loaderVersion || "";
                if (
                    !isLoadingVer &&
                    (newVersion !== safeOldVersion || newLoader !== safeOldLoader || (newLoader !== "vanilla" && newLoaderVer !== safeOldLoaderVer))
                ) {
                    const instFolder = path.join(store.instancesRoot, safeDir(inst.name));
                    for (const dir of ["versions", "libraries"]) {
                        const dirPath = path.join(instFolder, dir);
                        if (await existsSafe(dirPath)) {
                            try {
                                await fs.promises.rm(dirPath, { recursive: true, force: true });
                            } catch (e: any) {
                                if (e && e.code !== "ENOENT") console.warn("Ignored error in InstancesUI.ts:", e);
                            }
                        }
                    }
                    showToast(t("msg_version_changed", "Version changée ! Les fichiers seront retéléchargés au prochain lancement."), "info");
                }
                inst.version = newVersion;
                inst.loader = newLoader;
                inst.loaderVersion = newLoader === "vanilla" ? "" : !isLoadingVer ? newLoaderVer : inst.loaderVersion;
            }
            const btnModsTab = $("tab-btn-mods");
            if (btnModsTab) btnModsTab.style.display = inst.loader === "vanilla" ? "none" : "block";
        }
        const oldIcon = inst.icon || "";
        let newIcon = oldIcon;

        const _cleanOldIconFiles = async (exceptExt = ""): Promise<void> => {
            const instFolder = pathUtils.join(store.instancesRoot, safeDir(inst.name));
            await instanceApi.cleanIcons(instFolder, exceptExt || null)
                .catch(() => 0);
        };

        if (store.pendingIconPath) {
            const newExt = pathUtils.extname(store.pendingIconPath).toLowerCase();
            await _cleanOldIconFiles(newExt);

            const safeInstName = safeDir(inst.name);
            const subDir = path.join("instances", safeInstName);
            const result = await copyImageToSandbox(store.pendingIconPath, "icon", subDir);
            if (result.success) {
                newIcon = pathToFileUrl(result.destPath.replace(/\\/g, "/"));
            } else {
                showToast(t("msg_err_bg_type", "Format d'icône non supporté ou invalide."), "error");
            }
            store.pendingIconPath = null;
        } else {
            newIcon = $("edit-icon-preview").src;
            if (newIcon?.startsWith("data:image/svg+xml")) {
                await _cleanOldIconFiles();
            }
        }
        const iconWasChanged = oldIcon !== newIcon;
        inst.icon = newIcon;
        if (iconWasChanged) {
            inst._iconCacheBuster = Date.now();
            delete inst._iconCache;
            delete inst._iconCacheKey;
        }
        inst._localConfigUpdatedAt = Date.now();
        await updateIconCache(inst);
        await safeWriteJSONAsync(store.instanceFile, store.allInstances);
        await writeInstanceMetaForCloud(inst, { preserveTimestamp: true });
        selectInstance(store.selectedInstanceIdx);
        try {
            await fs.promises.writeFile(path.join(store.instancesRoot, safeDir(inst.name), "instance.json"), JSON.stringify(inst, null, 2));
        } catch (e: any) {
            if (e && e.code !== "ENOENT") console.warn("Ignored error in InstancesUI.ts:", e);
        }
        if (iconWasChanged && inst._hasDesktopShortcut) {
            appApi.createDesktopShortcut(inst.name, inst.icon)
                .then((res: any) => {
                    if (res?.success) showToast(t("msg_shortcut_updated", "Raccourci bureau mis à jour !"), "success");
                })
                .catch((e: any) => {
                    if (typeof sysLog !== "undefined") sysLog("Erreur création raccourci bureau : " + e.message, true);
                });
        }
        if (oldInstName && oldInstName !== inst.name && inst._hasDesktopShortcut) {
            closeEditModal();
            showCustomConfirm(t("msg_rename_shortcut_confirm", "L'instance a été renommée. Mettre à jour le raccourci bureau ?")).then(
                async (confirmed) => {
                    if (confirmed) {
                        await appApi.deleteDesktopShortcut(oldInstName);
                        let iconPathToUse = inst.icon;
                        if (!iconPathToUse || iconPathToUse.startsWith("data:image/svg+xml")) {
                            const instFolder = pathUtils.join(store.instancesRoot, safeDir(inst.name));
                            const pngPath = pathUtils.join(instFolder, "icon.png");
                            if (await fsUtils.access(pngPath).then(() => true).catch(() => false)) {
                                iconPathToUse = "file:///" + encodeURI(pngPath.replace(/\\/g, "/"));
                            }
                        }
                        const res = await appApi.createDesktopShortcut(inst.name, iconPathToUse);
                        if (res?.success) {
                            showToast(t("msg_shortcut_updated", "Raccourci bureau mis à jour !"), "success");
                        }
                    } else {
                        inst._hasDesktopShortcut = false;
                        safeWriteJSONAsync(store.instanceFile, store.allInstances);
                        renderUI();
                    }
                },
            );
            renderUI();
            if (iconWasChanged && checkAchievement) checkAchievement("artist");
            return;
        }
        renderUI();
        if (iconWasChanged && checkAchievement) checkAchievement("artist");
        closeEditModal();
    };

    _openDir = async (f: string) => {
        if (store.selectedInstanceIdx === null) return;
        const dir = path.join(store.instancesRoot, safeDir(store.allInstances[store.selectedInstanceIdx].name), f);
        if (!(await fs.promises.exists(dir))) await fs.promises.mkdir(dir, { recursive: true });
        shell.openPath(dir);
    };

    _copyInstance = async () => {
        sysLog("[INSTANCE] Début copie de l'instance.");
        if (store.selectedInstanceIdx === null) return;
        const oldInst = store.allInstances[store.selectedInstanceIdx];
        const inst = JSON.parse(JSON.stringify(oldInst));
        let newName = inst.name + t("lbl_copy_suffix", " - Copie");
        let copyCounter = 2;
        while (instanceNameTaken(newName)) {
            newName = inst.name + t("lbl_copy_suffix", " - Copie") + ` (${copyCounter++})`;
        }
        inst.name = newName;
        inst.playTime = 0;
        inst.lastPlayed = 0;
        showLoading(t("msg_copy", "Copie en cours..."), 0);
        await yieldUI();
        try {
            const oldPath = path.join(store.instancesRoot, safeDir(oldInst.name));
            const newPath = path.join(store.instancesRoot, safeDir(inst.name));
            if (await fs.promises.exists(oldPath)) {
                let copyOk = false;
                try {
                    const dupRes = await instanceApi.duplicateFolder(oldPath, newPath);
                    if (dupRes?.success) copyOk = true;
                } catch (_) {}
                if (!copyOk) {
                    await fs.promises.cp(oldPath, newPath, {
                        recursive: true,
                        filter: (src: string) => {
                            const base = path.basename(src).toLowerCase();
                            return base !== "instance.lock" && !base.endsWith(".log") && !base.endsWith(".tmp");
                        },
                    });
                }
            }
            const safeOldName = safeDir(oldInst.name);
            const safeNewName = safeDir(inst.name);
            if (inst.icon?.includes(safeOldName)) {
                inst.icon = inst.icon.replace(`/${safeOldName}/`, `/${safeNewName}/`);
            }
            store.allInstances.push(inst);
            store.globalSettings.totalInstancesCreated = (store.globalSettings.totalInstancesCreated || 0) + 1;
            safeWriteJSONAsync(store.settingsFile, store.globalSettings);
            safeWriteJSONAsync(store.instanceFile, store.allInstances);
            try {
                await fs.promises.writeFile(path.join(newPath, "instance.json"), JSON.stringify(inst, null, 2));
            } catch (e: any) {
                if (e && e.code !== "ENOENT") console.warn("Ignored error in InstancesUI.ts:", e);
            }
        } catch (e) {
            sysLog("Erreur Copie: " + e, true);
        }
        hideLoading();
        renderUI();
    };

    const repairInstance = async (): Promise<void> => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        if (store.activeInstances.has(inst.name)) {
            showToast(t("msg_err_repair_running", "Impossible de réparer une instance en cours d'exécution."), "error");
            return;
        }
        const instanceDir = path.join(store.instancesRoot, safeDir(inst.name));
        const baseMsg = t("msg_repairing", "Vérification de l'intégrité en cours...");
        showLoading(baseMsg, 0);
        await yieldUI();
        const unlistenRepair = ipcOn("repair-progress", (p: any) => {
            const pct = typeof p?.percent === "number" ? p.percent : 0;
            const detail = p?.total > 0 ? ` (${p.checked}/${p.total})` : "";
            showLoading(`${baseMsg}${detail}`, pct);
        });
        try {
            const res = await gameApi.verifyRepairInstance(instanceDir, inst.version || "");
            if (res?.success) {
                const checked = res.checked ?? 0;
                const corrupted = res.corruptedRemoved ?? 0;
                const missing = res.missing ?? 0;
                const repaired = res.repaired ?? 0;
                const cleaned = res.cleanedLogs ?? 0;
                const summary = t(
                    "msg_repair_summary",
                    "{checked} fichiers vérifiés — {repaired} réparé(s) ({corrupted} corrompus, {missing} manquants), {cleaned} nettoyé(s).",
                )
                    .replace("{checked}", String(checked))
                    .replace("{repaired}", String(repaired))
                    .replace("{corrupted}", String(corrupted))
                    .replace("{missing}", String(missing))
                    .replace("{cleaned}", String(cleaned));
                sysLog(`[REPAIR] ${inst.name}: ${summary}`);
                showToast(summary, repaired > 0 ? "info" : "success");
            } else {
                showToast(res?.error || t("msg_err_repair", "Erreur lors de la vérification."), "error");
            }
        } catch (e: any) {
            sysLog(`Erreur Vérifier & Réparer: ${e?.message || e}`, true);
            showToast(t("msg_err_repair", "Erreur lors de la vérification."), "error");
        } finally {
            unlistenRepair?.();
            hideLoading();
        }
    };
    _repairInstance = repairInstance;
    $("btn-repair")?.addEventListener("click", repairInstance);

    _deleteInstance = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst: any = store.allInstances[store.selectedInstanceIdx];
        if (inst && store.activeInstances.has(inst.name)) {
            showToast(t("msg_err_delete_running", "Impossible de supprimer une instance en cours d'exécution."), "error");
            return;
        }
        if (await showCustomConfirm(t("msg_delete_inst", "Supprimer l'instance localement ?"), true)) {
            const safeName = safeDir(inst.name);
            const instName = inst.name;
            const instIdx = store.selectedInstanceIdx;
            const hasShortcut = inst._hasDesktopShortcut;
            let deleteCloudToo = false;
            try {
                if (store.horizonActive) {
                    const metaPath = await resolveHorizonFilePath("metadata", `meta_${safeName}.json`);
                    const onCloud = (store._cloudInstances?.includes(safeName)) || (await existsSafe(metaPath));
                    if (onCloud) {
                        const confirmMsg = t("msg_also_delete_cloud", 'Voulez-vous ÉGALEMENT supprimer "{name}" du Cloud ?').replace(
                            "{name}",
                            instName,
                        );
                        deleteCloudToo = await showCustomConfirm(confirmMsg, true);
                    }
                }
            } catch (e) {
                console.error("Erreur vérification métadonnées cloud:", e);
            }
            store.allInstances.splice(instIdx, 1);
            store.selectedInstanceIdx = null;
            $("panel-stats").style.display = "none";
            $("action-panel").style.opacity = "0.4";
            $("action-panel").style.pointerEvents = "none";
            $("panel-title").textContent = t("panel_title", "Sélectionnez une instance");
            applyTheme();
            renderUI();
            safeWriteJSONAsync(store.instanceFile, store.allInstances);
            const instFolder = path.join(store.instancesRoot, safeName);
            try {
                if (await fs.promises.exists(instFolder)) {
                    await fs.promises.rm(instFolder, { recursive: true, force: true });
                }
                invalidateScreenshotCache(instName);
                if (hasShortcut) {
                    appApi.deleteDesktopShortcut(instName).catch((e: any) => console.warn("Erreur raccourci:", e));
                }
                sysLog(`[INSTANCE] Instance "${instName}" et ses fichiers ont été supprimés avec succès.`);
            } catch (localErr: any) {
                sysLog(`[FALLBACK] Impossible de supprimer le dossier de ${instName}: ${localErr.message}`, true);
                showToast(t("msg_err_del_running", "Impossible de supprimer le dossier complet. Le dossier est peut-être verrouillé."), "error");
                store.allInstances.splice(instIdx, 0, inst);
                safeWriteJSONAsync(store.instanceFile, store.allInstances);
                renderUI();
                return;
            }
            if (deleteCloudToo) {
                try {
                    showToast(t("horizon_cloud_deleting", "Suppression du Cloud en cours..."), "info");
                    await horizonApi.call(["--sync", "--delete", safeName]);
                    if (horizonScheduleCloudRefresh) {
                        await horizonScheduleCloudRefresh({ refreshQuota: true });
                    }
                } catch (cloudErr: any) {
                    sysLog(`[CLOUD] Échec de la suppression Cloud pour ${instName}: ${cloudErr.message}`, true);
                    showToast(
                        t("msg_warn_cloud_del", "Impossible de supprimer la copie Cloud, mais l'instance locale va être retirée."),
                        "warn",
                    );
                }
            }
        }
    };

    _previewInstanceIcon = async (input: HTMLInputElement) => {
        const file = input.files?.[0];
        if (file) {
            const filePath = typeof file === "string" ? file : getFilePath(file);
            store.pendingIconPath = filePath;
            if (typeof file !== "string" && typeof FileReader !== "undefined") {
                try {
                    const reader = new FileReader();
                    reader.onload = () => {
                        if (typeof reader.result === "string") {
                            $("edit-icon-preview").src = reader.result;
                        }
                    };
                    reader.readAsDataURL(file);
                } catch (_) {
                    $("edit-icon-preview").src = pathToFileUrl(filePath.replace(/\\/g, "/"));
                }
            } else {
                try {
                    const previewRes = await copyImageToSandbox(filePath, "preview_icon", "temp");
                    if (previewRes?.success && previewRes.destPath) {
                        store.pendingIconPath = previewRes.destPath;
                        $("edit-icon-preview").src = pathToFileUrl(previewRes.destPath.replace(/\\/g, "/")) + "?t=" + Date.now();
                    } else {
                        $("edit-icon-preview").src = pathToFileUrl(filePath.replace(/\\/g, "/"));
                    }
                } catch (_) {
                    $("edit-icon-preview").src = pathToFileUrl(filePath.replace(/\\/g, "/"));
                }
            }
        }
        input.value = "";
    };

    _dragInstanceStart = (e: any, idx: number) => {
        if (e.dataTransfer) {
            e.dataTransfer.setData("text/plain", String(idx));
            e.dataTransfer.effectAllowed = "move";
        }
        store._isInternalDrag = true;
        (store as any)._draggedInstIdx = idx;
    };

    _dropInstanceOnGroup = (e: any, targetGroup: string) => {
        e.preventDefault();
        e.stopPropagation();
        store._isInternalDrag = false;
        const rawIdx = e.dataTransfer?.getData("text/plain");
        const parsed = rawIdx ? parseInt(rawIdx, 10) : NaN;
        const idx = !Number.isNaN(parsed) ? parsed : Number((store as any)._draggedInstIdx ?? NaN);
        (store as any)._draggedInstIdx = null;
        if (!Number.isNaN(idx) && store.allInstances[idx]) {
            store.allInstances[idx].group = targetGroup;
            safeWriteJSONAsync(store.instanceFile, store.allInstances);
            renderUI();
        }
    };

    const defaultGalleryIcons = [
        store.defaultIcons.vanilla,
        store.defaultIcons.forge,
        store.defaultIcons.fabric,
        store.defaultIcons.quilt,
        store.defaultIcons.neoforge,
        "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Cpath d='M2 2h12v12H2z' fill='%238b8b8b'/%3E%3Cpath d='M4 4h8v8H4z' fill='%23555'/%3E%3C/svg%3E",
        "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Cpath d='M8 2l6 6-6 6-6-6z' fill='%2355ffff'/%3E%3C/svg%3E",
        "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Ccircle cx='8' cy='8' r='6' fill='%23ff5555'/%3E%3Cpath d='M8 2v4' stroke='%2300aa00' stroke-width='2'/%3E%3C/svg%3E",
        "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Cpath d='M1 4h14v8H1z' fill='%238b5a2b'/%3E%3Crect x='7' y='6' width='2' height='3' fill='%23ccc'/%3E%3C/svg%3E",
        "data:image/svg+xml;charset=UTF-8,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'%3E%3Ccircle cx='8' cy='8' r='6' fill='%2300aaaa'/%3E%3Ccircle cx='6' cy='6' r='2' fill='%23aaffff'/%3E%3C/svg%3E",
    ];

    _openIconGallery = () => {
        const grid = $("icon-gallery-grid");
        grid.innerHTML = "";
        defaultGalleryIcons.forEach((icon) => {
            const img = document.createElement("img");
            img.src = icon;
            img.className = "icon-gallery-thumb";
            img.addEventListener("click", () => selectGalleryIcon(icon));
            grid.appendChild(img);
        });
        $("modal-icon-gallery").style.display = "flex";
    };

    _selectGalleryIcon = (icon: string) => {
        store.pendingIconPath = null;
        $("edit-icon-preview").src = icon;
        closeModal("modal-icon-gallery");
    };

    let searchTimer: ReturnType<typeof setTimeout> | null = null;
    _scheduleSearch = () => {
        if (searchTimer) clearTimeout(searchTimer);
        searchTimer = setTimeout(() => renderUI(), 200);
    };

    _updateIconCache = async (inst: any) => {
        if (!store.defaultIcons) return;
        const fallbackIcon = (store.defaultIcons as any)[inst.loader] || store.defaultIcons.vanilla;
        let iconSrc = fallbackIcon;
        const instFolder = pathUtils.join(store.instancesRoot, safeDir(inst.name));

        if (inst.icon && isSafeIconDataUri(inst.icon)) {
            iconSrc = inst.icon;
        } else {
            const foundIcon = await instanceApi.findIcon(instFolder).catch(() => null);
            if (foundIcon?.path) {
                const mtime = foundIcon.mtimeMs || Date.now();
                const expectedUrl = pathToFileUrl(foundIcon.path);
                const cacheToken = inst._iconCacheBuster || mtime;
                iconSrc = `${expectedUrl}?t=${cacheToken}`;

                if (!inst.icon || (inst.icon !== iconSrc && inst.icon !== expectedUrl && !inst.icon.startsWith(expectedUrl))) {
                    inst.icon = expectedUrl;
                }
            } else if (
                inst.icon?.startsWith("file://") ||
                inst.icon?.startsWith("asset://") ||
                inst.icon?.startsWith("http://asset.localhost/") ||
                inst.icon?.startsWith("https://asset.localhost/")
            ) {
                console.warn(`[Icon] Icône stale réinitialisée pour "${inst.name}" : ${inst.icon}`);
                inst.icon = "";
                iconSrc = fallbackIcon;
            }
        }
        inst._cachedIconSrc = iconSrc;
    };

    let _instancesContainerBound = false;
    function bindInstancesContainerEvents(container: HTMLElement): void {
        if (_instancesContainerBound || !container) return;
        _instancesContainerBound = true;
        container.addEventListener(
            "error",
            (e) => {
                const img = e.target as HTMLImageElement | null;
                if (!img?.classList?.contains("instance-icon") || img.dataset.fallbackApplied === "1") return;
                img.dataset.fallbackApplied = "1";
                const fb = img.dataset.fallback;
                if (fb && img.src !== fb) img.src = fb;
            },
            true,
        );
        container.addEventListener("click", (e) => {
            const target = e.target as HTMLElement | null;
            const card = target?.closest(".instance-card") as HTMLElement | null;
            if (card) {
                const idx = parseInt(card.dataset.index || "0", 10);
                selectInstance(idx);
                return;
            }
            const header = target?.closest(".category-header") as HTMLElement | null;
            if (header) {
                toggleCategory(header, header.dataset.group || "");
            }
        });
        container.addEventListener("dblclick", (e) => {
            const target = e.target as HTMLElement | null;
            const card = target?.closest(".instance-card") as HTMLElement | null;
            if (card) {
                const idx = parseInt(card.dataset.index || "0", 10);
                handleInstanceDoubleClick(idx);
            }
        });
        container.addEventListener("contextmenu", (e) => {
            const target = e.target as HTMLElement | null;
            const card = target?.closest(".instance-card") as HTMLElement | null;
            if (card) {
                const idx = parseInt(card.dataset.index || "0", 10);
                openContextMenu(e, idx);
            }
        });
        const clearDragVisuals = () => {
            container.querySelectorAll(".is-dragging").forEach((el) => el.classList.remove("is-dragging"));
            container.querySelectorAll(".drag-over, .drag-over-above, .drag-over-below").forEach((el) => {
                el.classList.remove("drag-over", "drag-over-above", "drag-over-below");
            });
            (store as any)._draggedGroupKey = null;
        };
        container.addEventListener("dragstart", (e) => {
            const target = e.target as HTMLElement | null;
            const card = target?.closest(".instance-card") as HTMLElement | null;
            if (card) {
                (store as any)._draggedGroupKey = null;
                card.classList.add("is-dragging");
                const idx = parseInt(card.dataset.index || "0", 10);
                dragInstanceStart(e, idx);
                return;
            }
            const header = target?.closest(".category-header") as HTMLElement | null;
            if (header) {
                const groupKey = header.dataset.group ?? "";
                (store as any)._draggedGroupKey = groupKey;
                store._isInternalDrag = true;
                header.classList.add("is-dragging");
                if (e.dataTransfer) {
                    e.dataTransfer.setData("text/category", groupKey);
                    e.dataTransfer.effectAllowed = "move";
                }
            }
        });
        container.addEventListener("dragend", () => {
            store._isInternalDrag = false;
            clearDragVisuals();
        });
        container.addEventListener("dragover", (e) => {
            if (!store._isInternalDrag) return;
            const target = e.target as HTMLElement | null;
            const header = target?.closest(".category-header") as HTMLElement | null;
            const grid = target?.closest(".instances-grid") as HTMLElement | null;
            const prev = grid?.previousElementSibling as HTMLElement | null;
            const groupHeader = header || (prev?.classList.contains("category-header") ? prev : null);
            if (!groupHeader) return;

            const draggedGroup = (store as any)._draggedGroupKey;
            if (draggedGroup !== null && draggedGroup !== undefined) {
                const targetGroup = groupHeader.dataset.group ?? "";
                if (targetGroup === draggedGroup) return;
                e.preventDefault();
                if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
                const rect = groupHeader.getBoundingClientRect();
                const isAbove = header ? e.clientY < rect.top + rect.height / 2 : false;
                container.querySelectorAll(".drag-over-above, .drag-over-below").forEach((el) => {
                    el.classList.remove("drag-over-above", "drag-over-below");
                });
                groupHeader.classList.add(isAbove ? "drag-over-above" : "drag-over-below");
                return;
            }

            e.preventDefault();
            if (e.dataTransfer) e.dataTransfer.dropEffect = "move";
            if (!groupHeader.classList.contains("drag-over")) {
                container.querySelectorAll(".drag-over").forEach((el) => el.classList.remove("drag-over"));
                groupHeader.classList.add("drag-over");
                const groupGrid = groupHeader.nextElementSibling as HTMLElement | null;
                if (groupGrid?.classList.contains("instances-grid")) {
                    groupGrid.classList.add("drag-over");
                }
            }
        });
        container.addEventListener("drop", (e) => {
            if (!store._isInternalDrag) return;
            const target = e.target as HTMLElement | null;
            const header = target?.closest(".category-header") as HTMLElement | null;
            const grid = target?.closest(".instances-grid") as HTMLElement | null;
            const prev = grid?.previousElementSibling as HTMLElement | null;
            const groupHeader = header || (prev?.classList.contains("category-header") ? prev : null);
            const draggedGroup = (store as any)._draggedGroupKey;
            const rect = groupHeader?.getBoundingClientRect();
            const isAbove = header && rect ? e.clientY < rect.top + rect.height / 2 : false;
            clearDragVisuals();
            store._isInternalDrag = false;
            if (!groupHeader) return;

            if (draggedGroup !== null && draggedGroup !== undefined) {
                e.preventDefault();
                e.stopPropagation();
                const targetGroup = groupHeader.dataset.group ?? "";
                if (targetGroup !== draggedGroup) {
                    const currentOrder = Array.from(container.querySelectorAll<HTMLElement>(".category-header")).map(
                        (h) => h.dataset.group ?? "",
                    );
                    const filtered = currentOrder.filter((g) => g !== draggedGroup);
                    const targetIdx = filtered.indexOf(targetGroup);
                    if (targetIdx !== -1) {
                        filtered.splice(isAbove ? targetIdx : targetIdx + 1, 0, draggedGroup);
                    } else {
                        filtered.push(draggedGroup);
                    }
                    store.globalSettings.groupOrder = filtered;
                    safeWriteJSONAsync(store.settingsFile, store.globalSettings);
                    renderUI();
                }
                return;
            }

            const targetGroup = groupHeader.dataset.group ?? "";
            dropInstanceOnGroup(e, targetGroup);
        });
        container.addEventListener("keydown", (e) => {
            const card = (e.target as HTMLElement | null)?.closest(".instance-card") as HTMLElement | null;
            if (!card) return;
            if (e.key === "Enter" || e.key === " ") {
                e.preventDefault();
                const idx = parseInt(card.dataset.index || "0", 10);
                selectInstance(idx);
            } else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
                const cards = Array.from(container.querySelectorAll(".instance-card")) as HTMLElement[];
                const pos = cards.indexOf(card);
                if (pos !== -1) {
                    const next = cards[e.key === "ArrowRight" ? pos + 1 : pos - 1];
                    next?.focus();
                }
            }
        });
    }

    let _lastJumpListKey = "";
    _renderUI = () => {
        const container = $("instances-container");
        if (!container) return;
        bindInstancesContainerEvents(container);
        if (store.allInstances.length === 0) {
            container.innerHTML = `
            <div class="u-s244">
                <svg width="64" height="64" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" class="u-s245"><path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"></path><polyline points="3.27 6.96 12 12.01 20.73 6.96"></polyline><line x1="12" y1="22.08" x2="12" y2="12"></line></svg>
                <div data-i18n="msg_welcome_title" class="u-s246">
                    ${t("msg_welcome_title", "Bienvenue sur Gens Launcher !")}
                </div>
                <div data-i18n="msg_welcome_desc" class="u-s247">
                    ${t("msg_welcome_desc", "Vous n'avez pas encore d'instance. Créez-en une nouvelle ou téléchargez un Modpack pour commencer à jouer.")}
                </div>
                <button id="btn-welcome-add-instance" class="btn-primary u-s248" data-i18n="toolbar_add">
                    ${t("toolbar_add", "Ajouter une instance")}
                </button>
            </div>`;
            const btnWelcome = $("btn-welcome-add-instance");
            if (btnWelcome) {
                btnWelcome.onclick = (e: Event) => {
                    e.preventDefault();
                    openInstanceModal();
                };
            }
            return;
        }
        const search = $("search-bar").value.toLowerCase();
        const sort = $("sort-dropdown").value;
        const filtered = store.allInstances
            .map((inst: any, index: number) => ({ ...inst, originalIndex: index }))
            .filter((inst: any) => inst.name.toLowerCase().includes(search));
        if (sort === "name") filtered.sort((a: any, b: any) => a.name.localeCompare(b.name));
        else if (sort === "lastPlayed") filtered.sort((a: any, b: any) => (Number(b.lastPlayed) || 0) - (Number(a.lastPlayed) || 0));
        else if (sort === "playTime") filtered.sort((a: any, b: any) => (b.playTime || 0) - (a.playTime || 0));
        const defaultGroup = t("lbl_group_general", "Général");
        const groups: Record<string, any[]> = {};
        filtered.forEach((inst: any) => {
            let g = inst.group;
            if (!g || g.trim() === "" || g.toLowerCase() === "général" || g.toLowerCase() === "general") {
                g = defaultGroup;
            }
            if (!groups[g]) groups[g] = [];
            groups[g].push(inst);
        });
        const groupList = $("group-paths-list");
        if (groupList) {
            groupList.innerHTML = "";
            Object.keys(groups).forEach((g) => {
                if (g !== defaultGroup) {
                    const opt = document.createElement("option");
                    opt.value = g;
                    groupList.appendChild(opt);
                }
            });
        }
        const savedOrder = Array.isArray(store.globalSettings.groupOrder) ? store.globalSettings.groupOrder : [];
        const groupEntries = Object.keys(groups).map((g) => ({
            label: g,
            safeGroup: g === defaultGroup ? "" : g,
        }));
        groupEntries.sort((a, b) => {
            const ia = savedOrder.indexOf(a.safeGroup);
            const ib = savedOrder.indexOf(b.safeGroup);
            if (ia === -1 && ib === -1) return 0;
            if (ia === -1) return 1;
            if (ib === -1) return -1;
            return ia - ib;
        });
        const renderKey = groupEntries
            .map(({ label: g }) => `${g}:${groups[g].map((it) => `${it.originalIndex}|${it.name}|${it.version}|${it.loader}|${it._cachedIconSrc || ""}|${it._hasDesktopShortcut ? 1 : 0}`).join(",")}`)
            .join(";");
        if (container.dataset.renderKey === renderKey && container.querySelector(".instance-card")) {
            const isAnyRunning = store.activeInstances.size > 0;
            container.querySelectorAll(".instance-card").forEach((el: Element) => {
                const card = el as HTMLElement;
                const idx = Number(card.dataset.index);
                const inst = store.allInstances[idx];
                if (!inst) return;
                const isActive = store.selectedInstanceIdx === idx;
                const isPhantom = inst.version === "...";
                const isRunning = store.activeInstances.has(inst.name);
                const isLockedByMulti = isAnyRunning && !isRunning && !store.globalSettings.multiInstance;
                card.classList.toggle("active", isActive);
                card.classList.toggle("is-phantom", isPhantom);
                card.classList.toggle("is-locked", isLockedByMulti);
                card.draggable = !isLockedByMulti;
                const prog = card.querySelector(".progress-circle-container");
                if (prog) prog.classList.toggle("is-visible", isPhantom);
                const existingBadge = card.querySelector(".u-s249");
                if (isRunning && !existingBadge) {
                    const badge = document.createElement("div");
                    badge.className = "u-s249";
                    badge.textContent = t("lbl_running", "En cours");
                    card.prepend(badge);
                } else if (!isRunning && existingBadge) {
                    existingBadge.remove();
                }
            });
            return;
        }
        container.dataset.renderKey = renderKey;
        container.innerHTML = "";

        const fragment = document.createDocumentFragment();
        const buildCardEl = (inst: any): HTMLElement => {
            const isActive = store.selectedInstanceIdx === inst.originalIndex ? "active" : "";
            const isPhantom = inst.version === "...";
            const phantomClass = isPhantom ? "is-phantom" : "";
            const isAnyRunning = store.activeInstances.size > 0;
            const isRunning = store.activeInstances.has(inst.name);
            const isLockedByMulti = isAnyRunning && !isRunning && !store.globalSettings.multiInstance;
            const lockedClass = isLockedByMulti ? "is-locked" : "";
            const fallbackIcon = (store.defaultIcons as any)[inst.loader] || store.defaultIcons.vanilla;

            const isSafeRemoteOrAsset = (src: string) =>
                src.startsWith("https://") ||
                src.startsWith("asset://") ||
                src.startsWith("http://asset.localhost/") ||
                src.startsWith("https://asset.localhost/");
            const rawIconSrc =
                inst._cachedIconSrc && isSafeIconDataUri(inst._cachedIconSrc)
                    ? inst._cachedIconSrc
                    : inst._cachedIconSrc && isSafeRemoteOrAsset(inst._cachedIconSrc)
                      ? inst._cachedIconSrc
                      : fallbackIcon;
            const iconSrc = escapeHTML(rawIconSrc);
            const safeName = escapeHTML(inst.name);
            const safeVersion = escapeHTML(inst.version);
            const safeLoader = escapeHTML(inst.loader);
            const runningBadge = isRunning ? `<div class="u-s249">${escapeHTML(t("lbl_running", "En cours"))}</div>` : "";
            const shortcutBadge = inst._hasDesktopShortcut
                ? `<div class="shortcut-badge u-s250" title="Raccourci bureau créé">
                    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"></path><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"></path></svg>
                   </div>`
                : "";
            const tpl = document.createElement("template");
            tpl.innerHTML = `
                <div class="instance-card instance-card-rel ${isActive} ${phantomClass} ${lockedClass}"
                    role="button"
                    tabindex="0"
                    aria-label="${safeName}"
                    data-index="${inst.originalIndex}"
                    data-slug="${escapeHTML(safeDir(inst.name))}"
                    draggable="${isLockedByMulti ? "false" : "true"}"
                >
                    <div class="progress-circle-container${isPhantom ? " is-visible" : ""}">
                        <div class="spinner progress-circle-spinner"></div>
                        <div class="progress-text progress-circle-text">0%</div>
                    </div>
                    ${runningBadge}
                    ${shortcutBadge}
                    <img src="${iconSrc}" class="instance-icon" draggable="false" data-fallback="${escapeHTML(fallbackIcon)}">
                    <div class="instance-name">${safeName}</div>
                    <div class="instance-version u-s251">${isPhantom ? escapeHTML(t("lbl_restoring", "Restauration...")) : safeVersion + " (" + safeLoader + ")"}</div>
                </div>`;
            return tpl.content.firstElementChild as HTMLElement;
        };

        const groupGrids: Array<{ gridEl: HTMLElement; items: any[] }> = [];
        for (const { label: g, safeGroup } of groupEntries) {
            const isCollapsed = Boolean(store.globalSettings.collapsedGroups?.[safeGroup]);
            const headerEl = document.createElement("div");
            headerEl.className = "category-header category-header-flex";
            headerEl.draggable = true;
            headerEl.dataset.group = safeGroup;
            headerEl.innerHTML = `<span>${escapeHTML(g)} (${groups[g].length})</span><span class="cat-arrow${isCollapsed ? " is-collapsed" : ""}">▼</span>`;
            fragment.appendChild(headerEl);

            const gridEl = document.createElement("div");
            gridEl.className = `instances-grid${isCollapsed ? " is-hidden" : ""}`;
            fragment.appendChild(gridEl);
            groupGrids.push({ gridEl, items: groups[g] });
        }
        container.innerHTML = "";
        container.appendChild(fragment);
        for (const { gridEl, items } of groupGrids) {
            renderProgressiveList(gridEl, items, (inst) => buildCardEl(inst), { batchSize: 30 });
        }
        if (store.allInstances.length > 0) {
            const recent = [...store.allInstances].sort((a, b) => (Number(b.lastPlayed) || 0) - (Number(a.lastPlayed) || 0)).slice(0, 3);
            const jumpKey = recent.map((i) => i.name).join("\0");
            if (jumpKey !== _lastJumpListKey) {
                _lastJumpListKey = jumpKey;
                appApi.updateJumpList(
                    recent.map((i) => ({ name: i.name })),
                );
            }
        }
    };

    _switchTab = (tabId: string) => {
        document.querySelectorAll("#modal-edit .settings-tab").forEach((tab) => tab.classList.remove("active"));
        document.querySelectorAll("#modal-edit .settings-content").forEach((c) => c.classList.remove("active"));
        const btn = $("tab-btn-" + tabId.replace("tab-", ""));
        if (btn) btn.classList.add("active");
        const tab = $(tabId);
        if (tab) tab.classList.add("active");
        if (tabId === "tab-mods") {
            const chEl = document.getElementById("mods-update-channel") as HTMLSelectElement | null;
            if (chEl) chEl.value = "release";
            renderModsManager();
        }
        if (tabId === "tab-shaders" && renderShadersManager) renderShadersManager();
        if (tabId === "tab-resourcepacks" && renderResourcePacksManager) renderResourcePacksManager();
        if (tabId === "tab-servers" && renderServersManager) renderServersManager();
        if (tabId === "tab-logs") {
            const sel = document.getElementById("edit-log-config-select") as HTMLSelectElement | null;
            const searchEl = document.getElementById("edit-log-config-search") as HTMLInputElement | null;
            const refreshBtn = document.getElementById("btn-refresh-log-config") as HTMLButtonElement | null;
            const viewer = document.getElementById("edit-log-config-viewer") as HTMLTextAreaElement | null;
            const saveBtn = document.getElementById("btn-save-log-config") as HTMLButtonElement | null;
            const inst = store.selectedInstanceIdx !== null ? store.allInstances[store.selectedInstanceIdx] : null;
            if (sel && viewer && inst) {
                const instDir = path.join(store.instancesRoot, safeDir(inst.name));
                let rawContent = "";
                const applyFilter = () => {
                    const q = (searchEl?.value || "").trim().toLowerCase();
                    if (!q) {
                        viewer.value = rawContent;
                        return;
                    }
                    viewer.value = rawContent
                        .split(/\r?\n/)
                        .filter((line) => line.toLowerCase().includes(q))
                        .join("\n");
                };
                const loadSelected = async () => {
                    const chosen = sel.value;
                    if (!chosen) {
                        rawContent = "";
                        viewer.value = "";
                        if (saveBtn) saveBtn.classList.add("is-hidden");
                        return;
                    }
                    const full = path.join(instDir, chosen);
                    const txt = await fs.promises.readFile(full, "utf-8").catch(() => "");
                    rawContent = txt.length > 100000 ? txt.slice(-100000) : txt;
                    const isEditable = chosen === "options.txt";
                    viewer.readOnly = !isEditable;
                    if (saveBtn) saveBtn.classList.toggle("is-hidden", !isEditable);
                    if (searchEl) {
                        searchEl.classList.toggle("is-hidden", isEditable);
                        searchEl.placeholder = t("ph_filter_logs", "Filtrer les logs...");
                    }
                    if (isEditable) {
                        viewer.value = rawContent;
                        viewer.scrollTop = 0;
                    } else {
                        applyFilter();
                        viewer.scrollTop = viewer.scrollHeight;
                    }
                };
                const refreshList = async () => {
                    const prev = sel.value;
                    const files: string[] = [];
                    if (await existsSafe(path.join(instDir, "options.txt"))) files.push("options.txt");
                    for (const sub of ["logs", "crash-reports"]) {
                        const subDir = path.join(instDir, sub);
                        if (await existsSafe(subDir)) {
                            const list = await fs.promises.readdir(subDir).catch(() => []);
                            list.filter((f: string) => f.endsWith(".log") || f.endsWith(".txt"))
                                .slice(0, 15)
                                .forEach((f: string) => files.push(`${sub}/${f}`));
                        }
                    }
                    if (files.length === 0) {
                        sel.innerHTML = `<option value="">${escapeHTML(t("msg_no_results", "Aucun résultat."))}</option>`;
                    } else {
                        sel.innerHTML = files.map((f) => `<option value="${escapeHTML(f)}">${escapeHTML(f)}</option>`).join("");
                        if (prev && files.includes(prev)) sel.value = prev;
                    }
                    await loadSelected();
                };
                sel.onchange = loadSelected;
                if (searchEl) searchEl.oninput = applyFilter;
                if (refreshBtn) refreshBtn.onclick = refreshList;
                if (saveBtn) {
                    saveBtn.onclick = async () => {
                        if (sel.value !== "options.txt") return;
                        rawContent = viewer.value;
                        await fs.promises.writeFile(path.join(instDir, "options.txt"), rawContent);
                        showToast(t("msg_saved", "Enregistré !"), "success");
                    };
                }
                refreshList();
            }
        }
    };

    let tooltipEl = $("global-tooltip");
    if (!tooltipEl) {
        tooltipEl = document.createElement("div");
        tooltipEl.id = "global-tooltip";
        document.body.appendChild(tooltipEl);
    }
    document.addEventListener("mouseover", (e) => {
        const target = e.target as HTMLElement | null;
        const trigger = target?.closest(".custom-tooltip-trigger");
        if (trigger) {
            const key = trigger.getAttribute("data-i18n-tooltip");
            let text = trigger.getAttribute("data-tooltip");
            if (key && store.currentLangObj?.[key]) {
                text = store.currentLangObj[key];
            }
            if (text) {
                tooltipEl.textContent = text;
                const rect = trigger.getBoundingClientRect();
                tooltipEl.style.left = rect.left + rect.width / 2 + "px";
                tooltipEl.style.top = rect.top - 8 + "px";
                tooltipEl.style.opacity = "1";
            }
        }
    });
    document.addEventListener("mouseout", (e) => {
        const target = e.target as HTMLElement | null;
        const trigger = target?.closest(".custom-tooltip-trigger");
        if (trigger && tooltipEl) tooltipEl.style.opacity = "0";
    });

    const dropOverlay = $("drop-overlay");
    let dragCounter = 0;
    document.addEventListener("dragend", () => {
        store._isInternalDrag = false;
    });
    document.addEventListener("dragenter", (e) => {
        e.preventDefault();
        if (!store._isInternalDrag) {
            dragCounter++;
            if (dropOverlay) dropOverlay.style.display = "flex";
        }
    });
    document.addEventListener("dragleave", (e) => {
        e.preventDefault();
        if (!store._isInternalDrag) {
            dragCounter--;
            if (dragCounter <= 0) {
                dragCounter = 0;
                if (dropOverlay) dropOverlay.style.display = "none";
            }
        }
    });
    document.addEventListener("dragover", (e) => e.preventDefault());
    document.addEventListener("keydown", (e) => {
        if (e.key === "Escape") {
            store._isInternalDrag = false;
            dragCounter = 0;
            if (dropOverlay) dropOverlay.style.display = "none";
        }
    });
    document.addEventListener("drop", async (e) => {
        e.preventDefault();
        if (store._isInternalDrag) {
            store._isInternalDrag = false;
            return;
        }
        dragCounter = 0;
        if (dropOverlay) dropOverlay.style.display = "none";
        if (!e.dataTransfer?.files || e.dataTransfer.files.length === 0) return;
        const files = e.dataTransfer.files;
        const isEditModalOpen = $("modal-edit")?.style.display === "flex";
        if (files.length === 1 && !isEditModalOpen) {
            const nameLower = files[0].name.toLowerCase();
            if (nameLower.endsWith(".mrpack") || (nameLower.endsWith(".zip") &&
                    !nameLower.includes("shader") &&
                    !nameLower.includes("bsl") &&
                    !nameLower.includes("complementary") &&
                    !nameLower.includes("ptgi") &&
                    !nameLower.includes("iris") &&
                    !nameLower.includes("seus")
                )) {
                    const tempInput: any = { files: [files[0]], value: "" };
                    if (handleImport) {
                        handleImport(tempInput);
                        return;
                    }
            }
        }
        if (store.selectedInstanceIdx === null) {
            showToast(t("msg_select_inst", "Sélectionnez d'abord une instance !"), "error");
            return;
        }
        const inst = store.allInstances[store.selectedInstanceIdx];
        let added = 0;
        for (const file of files) {
            const filePath = getFilePath(file);
            const rawName = path.basename(String(file.name || filePath || ""));
            const safeDropName = rawName.replace(/[^a-zA-Z0-9._\-+() ]/g, "_");
            if (!safeDropName || safeDropName === "." || safeDropName === "..") continue;
            const ext = path.extname(safeDropName).toLowerCase();
            try {
                if (ext === ".jar" || ext === ".zip") {
                    const nameLower = safeDropName.toLowerCase();
                    const isShadersTab = $("modal-edit")?.style.display === "flex" && $("tab-shaders")?.classList.contains("active");
                    const isRpTab = $("modal-edit")?.style.display === "flex" && $("tab-resourcepacks")?.classList.contains("active");
                    const subFolder =
                        ext === ".jar"
                            ? "mods"
                            : isShadersTab ||
                                nameLower.includes("shader") ||
                                nameLower.includes("bsl") ||
                                nameLower.includes("complementary") ||
                                nameLower.includes("ptgi") ||
                                nameLower.includes("iris") ||
                                nameLower.includes("seus")
                              ? "shaderpacks"
                              : isRpTab || ext === ".zip"
                                ? "resourcepacks"
                                : "resourcepacks";
                    const relSubDir = path.join("instances", safeDir(inst.name), subFolder);
                    let cpRes: any = null;
                    if (filePath) {
                        cpRes = await copyFileToSandbox(filePath, safeDropName, relSubDir);
                    } else {
                        const ab = await file.arrayBuffer();
                        const bytes = new Uint8Array(ab);
                        const destFile = path.join(store.instancesRoot, safeDir(inst.name), subFolder, safeDropName);
                        await fsUtils.mkdir(path.dirname(destFile), { recursive: true }).catch(() => {});
                        await fsUtils.writeFile(destFile, bytes);
                        cpRes = { success: true };
                    }
                    if (cpRes?.success) {
                        added++;
                    }
                }
            } catch (err) {
                console.error("Erreur d'import : ", err);
            }
        }
        if (added > 0) {
            showToast(`${added} ${t("msg_files_added", "fichier(s) ajouté(s) !")}`, "success");
            if ($("modal-edit").style.display === "flex") {
                if ($("tab-mods").classList.contains("active") && renderModsManager) renderModsManager();
                if ($("tab-shaders").classList.contains("active") && renderShadersManager) renderShadersManager();
                if ($("tab-resourcepacks").classList.contains("active") && renderResourcePacksManager) {
                    renderResourcePacksManager();
                }
            }
        } else if (showToast) {
            showToast(t("msg_err_format_drag", "Format non supporté (.jar ou .zip uniquement)."), "error");
        }
    });
        _processAutoLaunch = (instName: string) => {
            const idx = store.allInstances.findIndex((i) => i.name === instName);
            if (idx === -1) {
                store._isAutoLaunch = true;
                document.body.classList.add("is-auto-launch");
                const overlay = $("auto-launch-overlay");
                if (overlay) overlay.style.display = "flex";
                const notFound = $("auto-not-found-zone");
                if (notFound) notFound.style.display = "block";
                const nameEl = $("auto-inst-name");
                if (nameEl) nameEl.textContent = instName;
                requestAnimationFrame(() => {
                    appApi.overlayReady();
                });
                return;
            }
            if (idx !== -1) {
                store._isAutoLaunch = true;
                document.body.classList.add("is-auto-launch");
                const overlay = $("auto-launch-overlay");
                if (overlay) overlay.style.display = "flex";
                const inst: any = store.allInstances[idx];
                const iconEl = $("auto-icon");
                if (iconEl) {
                    const iconSrc = inst._cachedIconSrc || inst.icon || (store.defaultIcons as any)[inst.loader] || store.defaultIcons.vanilla;
                    iconEl.src = iconSrc;
                }
                const bgEl = $("auto-bg-screenshot");
                const rawBgUrl = String(inst._cachedIconSrc || inst.icon || "");
                if (bgEl && /^(file:\/\/|asset:\/\/|https?:\/\/asset\.localhost\/|data:image\/)/i.test(rawBgUrl)) {
                    const safeCssUrl = rawBgUrl.replace(/['"\\()\r\n]/g, (ch) => encodeURIComponent(ch));
                    bgEl.style.backgroundImage = `url('${safeCssUrl}')`;
                    bgEl.style.opacity = "1";
                }
                const nameEl = $("auto-inst-name");
                if (nameEl) nameEl.textContent = inst.name;
                const badgeVersion = $("auto-badge-version");
                const badgeLoader = $("auto-badge-loader");
                const badgeRam = $("auto-badge-ram");
                if (badgeVersion) badgeVersion.textContent = inst.version || "";
                if (badgeLoader) badgeLoader.textContent = inst.loader || "vanilla";
                if (badgeRam) {
                    let ram = inst.ram ? parseInt(String(inst.ram), 10) : store.globalSettings.defaultRam;
                    if (ram > 0 && ram < 8) ram = ram * 1024;
                    badgeRam.textContent = ram >= 1024 ? (ram / 1024).toFixed(1) + " Go" : ram + " Mo";
                }
                const accNameEl = $("auto-acc-name");
                if (accNameEl) {
                    const acc = store.selectedAccountIdx !== null ? store.allAccounts[store.selectedAccountIdx] : null;
                    accNameEl.textContent = acc ? acc.name : "";
                }
                requestAnimationFrame(() => {
                    appApi.overlayReady();
                });
                selectInstance(idx);
                if (autoLaunchTimer) clearTimeout(autoLaunchTimer);
                autoLaunchTimer = setTimeout(() => {
                    autoLaunchTimer = null;
                    if (store._isAutoLaunch) {
                        $("launch-btn").click();
                    }
                }, 500);
            }
        };

        let autoLaunchTimer: ReturnType<typeof setTimeout> | null = null;
        ipcOn("trigger-auto-launch", (instName: string) => {
            if (!store._isStorageLoaded) {
                store._pendingAutoLaunch = instName;
            } else {
                processAutoLaunch(instName);
            }
        });

        _abortAutoLaunch = () => {
            if (autoLaunchTimer) {
                clearTimeout(autoLaunchTimer);
                autoLaunchTimer = null;
            }
            if (store._isAutoLaunch) {
                store._isAutoLaunch = false;
                const status = $("status-text");
                if (status) status.textContent = t("status_error", "Erreur, redémarrage du launcher...");
                const autoStatus = $("auto-status-text");
                if (autoStatus) autoStatus.textContent = "Erreur ! Redémarrage...";
                setTimeout(() => {
                    appApi.relaunchApp();
                }, 3000);
            }
        };

    _openContextMenu = (e: any, idx: number) => {
        e.preventDefault();
        selectInstance(idx);
        store.ctxTargetIdx = idx;
        const menu = $("custom-context-menu");
        if (!menu) return;
        const cloudDivider = $("ctx-cloud-divider");
        const cloudSync = $("ctx-cloud-import") || $("ctx-cloud-sync");
        const cloudUpload = $("ctx-cloud-upload");
        const inst: any = store.allInstances[idx];
        const isPhantom = inst && inst.version === "...";
        const showCloud = store.horizonActive === true && !isPhantom;
        const cloudDisplay = showCloud ? "block" : "none";
        if (cloudDivider) cloudDivider.style.display = cloudDisplay;
        if (cloudSync) cloudSync.style.display = cloudDisplay;
        if (cloudUpload) cloudUpload.style.display = cloudDisplay;
        const createShortcutItem = $("ctx-create-shortcut");
        const deleteShortcutItem = $("ctx-delete-shortcut");
        const ctxLaunch = $("ctx-launch");
        const ctxEdit = $("ctx-edit");

        if (inst) {
            const isRunning = store.activeInstances.has(inst.name);

            if (ctxLaunch) {
                if (isRunning) {
                    ctxLaunch.setAttribute("data-i18n", "btn_stop");
                    ctxLaunch.textContent = t("btn_stop", "Arrêter");
                    ctxLaunch.style.color = "#f87171";
                } else {
                    ctxLaunch.setAttribute("data-i18n", "ctx_launch");
                    ctxLaunch.textContent = t("ctx_launch", "Lancer");
                    ctxLaunch.style.color = "";
                }
            }

            const disableableItems = [ctxEdit, cloudSync, cloudUpload].filter((el) => el);
            disableableItems.forEach((el) => {
                if (isRunning) {
                    el.style.opacity = "0.5";
                    el.style.pointerEvents = "none";
                } else {
                    el.style.opacity = "1";
                    el.style.pointerEvents = "auto";
                }
            });

            const hasShortcut = !!inst._hasDesktopShortcut;
            if (createShortcutItem) createShortcutItem.style.display = hasShortcut ? "none" : "flex";
            if (deleteShortcutItem) deleteShortcutItem.style.display = hasShortcut ? "flex" : "none";
            if (hasShortcut) {
                const safeShortcutName = inst.name.replace(/[<>:"/\\|?*\r\n\0'"`;$]/g, "").trim().substring(0, 100);
                appApi
                    .checkShortcutExists(safeShortcutName)
                    .then((exists: boolean) => {
                        if (exists === false && inst._hasDesktopShortcut) {
                            inst._hasDesktopShortcut = false;
                            safeWriteJSONAsync(store.instanceFile, store.allInstances);
                            if (createShortcutItem) createShortcutItem.style.display = "flex";
                            if (deleteShortcutItem) deleteShortcutItem.style.display = "none";
                            renderUI();
                        }
                    })
                    .catch(() => {});
            }
        }
        menu.style.display = "flex";
        let x = e.clientX;
        let y = e.clientY;
        if (x + menu.offsetWidth > window.innerWidth) x = window.innerWidth - menu.offsetWidth - 5;
        if (y + menu.offsetHeight > window.innerHeight) y = window.innerHeight - menu.offsetHeight - 5;
        menu.style.left = x + "px";
        menu.style.top = y + "px";
    };

    document.addEventListener("click", () => {
        const menu = $("custom-context-menu");
        const menuCloud = $("cloud-only-context-menu");
        if (menu) menu.style.display = "none";
        if (menuCloud) menuCloud.style.display = "none";
    });

    _ctxLaunch = () => {
        $("launch-btn").click();
    };
    _ctxFolder = () => {
        openDir("");
    };
    _ctxEdit = () => {
        const inst = store.ctxTargetIdx !== null ? store.allInstances[store.ctxTargetIdx] : undefined;
        if (inst && store.activeInstances.has(inst.name)) {
            showToast(t("msg_cannot_edit_running", "Impossible d'éditer une instance en cours d'exécution."), "error");
            return;
        }
        openEditModal();
    };
    _ctxDelete = () => {
        deleteInstance();
    };

    async function getOrGenerateIconPath(inst: any): Promise<string | null> {
        const instFolder = pathUtils.join(store.instancesRoot, safeDir(inst.name));
        const pngPath = pathUtils.join(instFolder, "icon.png");
        if (await fsUtils.exists(pngPath)) {
            return pngPath;
        }
        const rawIcon = typeof inst.icon === "string" ? inst.icon : "";
        let safeCustomIcon: string | null = null;
        if (rawIcon) {
            if (isSafeIconDataUri(rawIcon)) {
                if (!rawIcon.startsWith("data:image/svg+xml")) {
                    safeCustomIcon = rawIcon;
                } else {
                    safeCustomIcon = rawIcon;
                }
            } else if (rawIcon.startsWith("file:///") || rawIcon.startsWith("asset://") || rawIcon.startsWith("http://asset.localhost/") || rawIcon.startsWith("https://asset.localhost/")) {
                try {
                    const rawUrlPath = rawIcon.startsWith("file:///")
                        ? rawIcon.slice("file:///".length)
                        : rawIcon.replace(/^https?:\/\/asset\.localhost\/|^asset:\/\//i, "");
                    let decodedPath = decodeURIComponent(rawUrlPath).split("?")[0];
                    if (!/^[A-Za-z]:/.test(decodedPath) && !decodedPath.startsWith("/")) {
                        decodedPath = "/" + decodedPath;
                    }
                    if (store.dataDir && isPathInsideDir(decodedPath, store.dataDir) && (await fsUtils.exists(decodedPath))) {
                        return decodedPath;
                    }
                } catch (_) {}
            }
        }
        const svgData = safeCustomIcon || (store.defaultIcons as any)[inst.loader] || store.defaultIcons.vanilla;
        return new Promise((resolve) => {
            const img = new Image();
            img.onload = async () => {
                const canvas = document.createElement("canvas");
                canvas.width = 256;
                canvas.height = 256;
                const ctx = canvas.getContext("2d");
                if (!ctx) {
                    resolve(null);
                    return;
                }
                ctx.drawImage(img, 0, 0, 256, 256);
                const base64Png = canvas.toDataURL("image/png").replace(/^data:image\/png;base64,/, "");
                try {
                    const buffer = Uint8Array.from(atob(base64Png), (c) => c.charCodeAt(0));
                    await fsUtils.writeFile(pngPath, buffer);
                    resolve(pngPath);
                } catch (_) {
                    resolve(null);
                }
            };
            img.onerror = () => resolve(null);
            img.src = svgData;
        });
    }

    _ctxShortcut = async () => {
        const inst: any = store.ctxTargetIdx !== null ? store.allInstances[store.ctxTargetIdx] : undefined;
        if (!inst) return;
        $("custom-context-menu").style.display = "none";
        const iconPath = await getOrGenerateIconPath(inst);
        const res = await appApi.createDesktopShortcut(inst.name, iconPath);
        if (res?.success) {
            inst._hasDesktopShortcut = true;
            safeWriteJSONAsync(store.instanceFile, store.allInstances);
            showToast(t("msg_shortcut_created", "Raccourci créé sur le bureau !"), "success");
            renderUI();
        } else {
            showToast(t("msg_shortcut_err", "Erreur lors de la création du raccourci."), "error");
        }
    };

    _ctxDeleteShortcut = async () => {
        const inst: any = store.ctxTargetIdx !== null ? store.allInstances[store.ctxTargetIdx] : undefined;
        if (!inst) return;
        $("custom-context-menu").style.display = "none";
        const res = await appApi.deleteDesktopShortcut(inst.name);
        if (res?.success) {
            inst._hasDesktopShortcut = false;
            safeWriteJSONAsync(store.instanceFile, store.allInstances);
            showToast(t("msg_shortcut_deleted", "Raccourci supprimé du bureau."), "success");
            renderUI();
        }
    };
}
