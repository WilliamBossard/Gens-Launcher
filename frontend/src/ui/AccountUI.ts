import type { SkinViewer } from "skinview3d";
import { appEvents } from "../events";
import { store } from "../store";
import { authApi, getBootInfo, osUtils, pathUtils, shellUtils, toolsUtils, writeSecureJson } from "../tauri/client";
import { escapeHTML, safeWriteJSONAsync, showCustomConfirm, showToast, t } from "../utils";
import { closeManagedModal, openManagedModal } from "./ModalManager";
import { renderUI } from "./InstancesUI";
import { updateLaunchButton } from "../launch/launchUI";

let _changeAccount: (...args: any[]) => any = () => {};
export function changeAccount(...args: any[]): any {
    return _changeAccount(...args);
}
let _closeAccountModal: (...args: any[]) => any = () => {};
export function closeAccountModal(...args: any[]): any {
    return _closeAccountModal(...args);
}
let _deleteSelectedRow: (...args: any[]) => any = () => {};
export function deleteSelectedRow(...args: any[]): any {
    return _deleteSelectedRow(...args);
}
let _getCustomSkin: (...args: any[]) => any = () => {};
export function getCustomSkin(...args: any[]): any {
    return _getCustomSkin(...args);
}
let _migrateSkins: (...args: any[]) => any = () => {};
export function migrateSkins(...args: any[]): any {
    return _migrateSkins(...args);
}
let _openAccountModal: (...args: any[]) => any = () => {};
export function openAccountModal(...args: any[]): any {
    return _openAccountModal(...args);
}
let _renderAccountManager: (...args: any[]) => any = () => {};
export function renderAccountManager(...args: any[]): any {
    return _renderAccountManager(...args);
}
let _saveOfflineAccount: (...args: any[]) => any = () => {};
export function saveOfflineAccount(...args: any[]): any {
    return _saveOfflineAccount(...args);
}
let _selectAccountRow: (...args: any[]) => any = () => {};
export function selectAccountRow(...args: any[]): any {
    return _selectAccountRow(...args);
}
let _toggleOfflineInput: (...args: any[]) => any = () => {};
export function toggleOfflineInput(...args: any[]): any {
    return _toggleOfflineInput(...args);
}
let _updateAccountDropdown: (...args: any[]) => any = () => {};
export function updateAccountDropdown(...args: any[]): any {
    return _updateAccountDropdown(...args);
}
let _useSelectedRow: (...args: any[]) => any = () => {};
export function useSelectedRow(...args: any[]): any {
    return _useSelectedRow(...args);
}


let fullscreenSkinViewer: SkinViewer | null = null;
let skinModalSeq = 0;

function toSkinModel(value: string): "default" | "slim" {
    return value === "slim" ? "slim" : "default";
}

let _skinCache: Record<string, string> | null = null;
let _customSkinCache: Record<string, string> | null = null;

function getSkinCacheFile(): string {
    return pathUtils.join(getBootInfo().appData, "GensLauncher", "skin-cache.json");
}

function getCustomSkinCacheFile(): string {
    return pathUtils.join(getBootInfo().appData, "GensLauncher", "custom-skins.json");
}

async function ensureSkinCachesLoaded(): Promise<void> {
    if (_skinCache !== null && _customSkinCache !== null) return;
    try {
        const loaded = await authApi.loadSkinCaches() as any;
        _skinCache = loaded?.skinCache && typeof loaded.skinCache === "object" ? loaded.skinCache : {};
        _customSkinCache = loaded?.customSkinCache && typeof loaded.customSkinCache === "object" ? loaded.customSkinCache : {};
    } catch (_) {
        _skinCache = {};
        _customSkinCache = {};
    }
}

async function getSkinCache(): Promise<Record<string, string>> {
    await ensureSkinCachesLoaded();
    return _skinCache || {};
}

async function saveSkin(name: string, b64: string): Promise<void> {
    const cache = await getSkinCache();
    cache[name] = b64;
    safeWriteJSONAsync(getSkinCacheFile(), cache);
}

async function getCachedSkin(name: string): Promise<string | null> {
    const cache = await getSkinCache();
    return cache[name] || null;
}

async function getCustomSkinCache(): Promise<Record<string, string>> {
    await ensureSkinCachesLoaded();
    return _customSkinCache || {};
}

async function saveCustomSkin(name: string, b64: string): Promise<void> {
    const cache = await getCustomSkinCache();
    cache[name] = b64;
    safeWriteJSONAsync(getCustomSkinCacheFile(), cache);
}

export function setupAccountUI(): void {
    appEvents.on("account:render", () => _renderAccountManager());
    appEvents.on("account:dropdown", () => _updateAccountDropdown());
    const customSkinCacheFile = getCustomSkinCacheFile();

    _getCustomSkin = async (name: string) => {
        const cache = await getCustomSkinCache();
        return cache[name] || null;
    };

    (_migrateSkins = async function migrateSkins() {
        let changed = false;
        store.allAccounts.forEach((acc: any) => {
            if (acc.skinBase64) {
                saveSkin(acc.name, acc.skinBase64);
                delete acc.skinBase64;
                changed = true;
            }
        });
        if (changed) {
            await writeSecureJson(store.accountFile, { list: store.allAccounts, lastUsed: store.selectedAccountIdx });
        }

        const customCache = await getCustomSkinCache();
        for (const [name, b64] of Object.entries(customCache)) {
            if (b64?.startsWith("data:image")) {
                const img = new Image();
                img.onload = () => {
                    if (img.width !== 64) {
                        delete customCache[name];
                        safeWriteJSONAsync(customSkinCacheFile, customCache);
                    }
                };
                img.src = b64;
            }
        }
    })();

    async function fetchSkinBase64(acc: any): Promise<string | null> {
        try {
            const res = await authApi.fetchMojangRawSkin({
                name: acc.name,
                uuid: acc.type === "microsoft" ? acc.uuid : null,
            }) as any;
            if (!res.success) {
                return null;
            }
            const rawDataUrl = "data:image/png;base64," + res.data;
            saveCustomSkin(acc.name, rawDataUrl);
            return new Promise((resolve) => {
                const img = new Image();
                img.onload = () => {
                    const canvas = document.createElement("canvas");
                    canvas.width = 32;
                    canvas.height = 32;
                    const ctx = canvas.getContext("2d");
                    if (!ctx) {
                        resolve(null);
                        return;
                    }
                    ctx.imageSmoothingEnabled = false;
                    ctx.drawImage(img, 8, 8, 8, 8, 0, 0, 32, 32);
                    ctx.drawImage(img, 40, 8, 8, 8, 0, 0, 32, 32);
                    resolve(canvas.toDataURL("image/png"));
                };
                img.onerror = () => {
                    resolve(null);
                };
                img.src = rawDataUrl;
            });
        } catch (_) {
            return null;
        }
    }

    _openAccountModal = () => {
        const accNameInput = document.getElementById("acc-name") as HTMLInputElement | null;
        if (accNameInput) accNameInput.value = "";
        const offlineContainer = document.getElementById("offline-input-container");
        if (offlineContainer) offlineContainer.style.display = "none";
        openManagedModal("modal-account");
        store.uiSelectedAccRow = store.selectedAccountIdx;
        renderAccountManager();
    };

    _renderAccountManager = async () => {
        const list = document.getElementById("account-list");
        if (!list) return;
        list.innerHTML = "";
        const btnUse = document.getElementById("btn-use-acc") as HTMLButtonElement | null;
        const btnDel = document.getElementById("btn-del-acc") as HTMLButtonElement | null;
        const btnSkin = document.getElementById("btn-skin-acc") as HTMLButtonElement | null;
        if (store.allAccounts.length === 0) {
            list.innerHTML = `<div class="u-s243">${t("msg_no_acc", "Aucun profil")}</div>`;
            if (btnUse) btnUse.disabled = true;
            if (btnDel) btnDel.disabled = true;
            if (btnSkin) btnSkin.disabled = true;
            store.uiSelectedAccRow = null;
            return;
        }
        if (btnUse) btnUse.disabled = store.uiSelectedAccRow === null || store.uiSelectedAccRow === store.selectedAccountIdx;
        if (btnDel) btnDel.disabled = store.uiSelectedAccRow === null;
        if (btnSkin) btnSkin.disabled = store.uiSelectedAccRow === null;
        let rowsHtml = "";
        const fallbackUrl =
            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAACXBIWXMAAA7EAAAOxAGVKw4bAAABHElEQVRYhWM0VhH8z4AH8LCx4JMmCL78+oPC/4HGZ6LIdCqAUQewfPzyHUWAn4cThY8eh4TSBKnqBzwERh3Aws7GiiKQYW+BwpcQE0XVwMWLwv/z7TMK//vP3yj8jx8/oPBnHjqJwh/wEBh1AOPsZE+UuoCfXwBFASc7ahpBB+hxTgigp4kBD4FRB7Cgx3lo7zIUfrBdFwo/wvQCCh89TrffckDhrz1UhsJfXRyFwh/wEBh1AMFyAB0cOHcdr7yDkSZe+dFyYNA5gOXrt28oAl9+f0Xh7zp+CYWvJ6uK18AZqzei8H0dTVD4n76i1h0DHgKjDmBhYUftGr79jBpHP3/8QuFfenwbrzw7BxsKHz3O+bhR2xcDHgKjDgAAmYhW7ARMCXsAAAAASUVORK5CYII=";
        const cachedSkins = await Promise.all(store.allAccounts.map((acc: any) => getCachedSkin(acc.name)));
        const canFetchSkins = store.isTrulyOnline && !store.globalSettings.offlineMode;
        for (let i = 0; i < store.allAccounts.length; i++) {
            const acc: any = store.allAccounts[i];
            const isSelected = store.uiSelectedAccRow === i;
            const isActive = store.selectedAccountIdx === i;
            const typeText = acc.type === "microsoft" ? t("lbl_ms_account", "Compte Microsoft") : t("lbl_offline_account", "Hors-Ligne (Crack)");
            const activeText = isActive ? `\u2713 ${t("lbl_active_acc", "Actif")}` : "";
            const safeName = escapeHTML(acc.name);
            const cachedSkin = cachedSkins[i];
            const imgSrc = cachedSkin || fallbackUrl;
            if (!cachedSkin && !acc._fetchingSkin && canFetchSkins) {
                acc._fetchingSkin = true;
                fetchSkinBase64(acc)
                    .then((b64) => {
                        acc._fetchingSkin = false;
                        if (b64) {
                            saveSkin(acc.name, b64);
                            const imgEl = document.getElementById(`acc-img-${i}`) as HTMLImageElement | null;
                            if (imgEl) imgEl.src = b64;
                            if (store.selectedAccountIdx === i) {
                                const activeImg = document.getElementById("active-skin") as HTMLImageElement | null;
                                if (activeImg) activeImg.src = b64;
                            }
                        }
                    })
                    .catch(() => {
                        acc._fetchingSkin = false;
                    });
            }
            const safeImgSrc =
                typeof imgSrc === "string" && /^data:image\/(?:png|jpeg|jpg|webp|gif);base64,[A-Za-z0-9+/=]+$/.test(imgSrc)
                    ? imgSrc
                    : typeof store.defaultIcons?.vanilla === "string"
                      ? store.defaultIcons.vanilla
                      : "";
            rowsHtml += `
            <div class="mmc-account-item ${isSelected ? "selected" : ""}" data-acc-index="${i}">
                <img id="acc-img-${i}" src="${escapeHTML(safeImgSrc)}" alt="${safeName}">
                <div class="mmc-info">
                    <div class="mmc-name">${safeName}</div>
                    <div class="mmc-type">${typeText}</div>
                </div>
                <div class="mmc-active-label">${activeText}</div>
            </div>`;
        }
        list.innerHTML = rowsHtml;
        list.querySelectorAll(".mmc-account-item").forEach((el) => {
            const htmlEl = el as HTMLElement;
            const idx = parseInt(htmlEl.dataset.accIndex || "0", 10);
            el.addEventListener("click", () => selectAccountRow(idx));
            el.addEventListener("dblclick", () => useSelectedRow());
        });
    };

    _selectAccountRow = async (index: number) => {
        store.uiSelectedAccRow = index;
        const list = document.getElementById("account-list");
        if (list) {
            list.querySelectorAll(".mmc-account-item").forEach((el) => {
                const htmlEl = el as HTMLElement;
                const idx = parseInt(htmlEl.dataset.accIndex || "-1", 10);
                htmlEl.classList.toggle("selected", idx === index);
            });
        }
        const btnUse = document.getElementById("btn-use-acc") as HTMLButtonElement | null;
        const btnDel = document.getElementById("btn-del-acc") as HTMLButtonElement | null;
        const btnSkin = document.getElementById("btn-skin-acc") as HTMLButtonElement | null;
        if (btnUse) btnUse.disabled = store.uiSelectedAccRow === null || store.uiSelectedAccRow === store.selectedAccountIdx;
        if (btnDel) btnDel.disabled = store.uiSelectedAccRow === null;
        if (btnSkin) btnSkin.disabled = store.uiSelectedAccRow === null;
    };

    _useSelectedRow = async () => {
        if (store.uiSelectedAccRow !== null) {
            store.selectedAccountIdx = store.uiSelectedAccRow;
            await writeSecureJson(store.accountFile, { list: store.allAccounts, lastUsed: store.selectedAccountIdx });
            renderAccountManager();
            updateAccountDropdown();
        }
    };

    _deleteSelectedRow = async () => {
        if (store.uiSelectedAccRow !== null) {
            const confirmMsg = store.currentLangObj?.msg_remove_acc || "Retirer ce compte ?";
            if (await showCustomConfirm(confirmMsg, true)) {
                const accToDel = store.allAccounts[store.uiSelectedAccRow];
                if (accToDel.type === "microsoft") {
                    const msaCacheKey = accToDel.mclcAuth?.meta?.msaCacheKey;
                    if (msaCacheKey) {
                        await authApi.deleteMsaCache(msaCacheKey);
                    }
                }
                store.allAccounts.splice(store.uiSelectedAccRow, 1);
                if (store.selectedAccountIdx === store.uiSelectedAccRow) {
                    store.selectedAccountIdx = store.allAccounts.length > 0 ? 0 : null;
                } else if (store.selectedAccountIdx !== null && store.selectedAccountIdx > store.uiSelectedAccRow) {
                    store.selectedAccountIdx--;
                }
                store.uiSelectedAccRow = null;
                await writeSecureJson(store.accountFile, { list: store.allAccounts, lastUsed: store.selectedAccountIdx });
                renderAccountManager();
                updateAccountDropdown();
            }
        }
    };

    _toggleOfflineInput = () => {
        const container = document.getElementById("offline-input-container");
        if (!container) return;
        const isHidden = container.classList.contains("is-hidden") || container.style.display === "none" || getComputedStyle(container).display === "none";
        container.classList.toggle("is-hidden", !isHidden);
        container.style.display = isHidden ? "flex" : "none";
        if (isHidden) {
            const accName = document.getElementById("acc-name");
            if (accName) accName.focus();
        }
    };

    _saveOfflineAccount = async () => {
        const nameInput = document.getElementById("acc-name") as HTMLInputElement | null;
        if (!nameInput) return;
        const name = nameInput.value.trim();
        if (!name) {
            showToast(t("msg_err_pseudo_req", "Le pseudo est obligatoire !"), "error");
            return;
        }
        const encoder = new TextEncoder();
        const dataToHash = encoder.encode("OfflinePlayer:" + name);
        const md5Hex = await toolsUtils.hashBuffer(dataToHash, "md5");
        const offlineUuid =
            md5Hex.substring(0, 12) +
            "3" +
            md5Hex.substring(13, 16) +
            ((parseInt(md5Hex.substring(16, 17), 16) & 0x3) | 0x8).toString(16) +
            md5Hex.substring(17, 32);
        store.allAccounts.push({
            type: "offline",
            name,
            uuid: offlineUuid,
        });
        store.selectedAccountIdx = store.allAccounts.length - 1;
        await writeSecureJson(store.accountFile, { list: store.allAccounts, lastUsed: store.selectedAccountIdx });
        nameInput.value = "";
        const offlineContainer = document.getElementById("offline-input-container");
        if (offlineContainer) offlineContainer.style.display = "none";
        renderAccountManager();
        updateAccountDropdown();
        void migrateSkins().then(() => {
            renderAccountManager();
            updateAccountDropdown();
        });
    };

    _closeAccountModal = () => {
        closeManagedModal("modal-account");
    };

    _updateAccountDropdown = async () => {
        const dropdown = document.getElementById("account-dropdown") as HTMLSelectElement | null;
        const skinImg = document.getElementById("active-skin") as HTMLImageElement | null;
        if (!dropdown) return;
        dropdown.innerHTML = "";
        if (store.allAccounts.length === 0) {
            dropdown.innerHTML = `<option value="">${t("msg_no_acc", "Aucun profil")}</option>`;
            if (skinImg) skinImg.style.display = "none";
            return;
        }
        store.allAccounts.forEach((acc, i) => {
            const opt = document.createElement("option");
            opt.value = String(i);
            opt.textContent = acc.name;
            if (i === store.selectedAccountIdx) opt.selected = true;
            dropdown.appendChild(opt);
        });
        if (skinImg && store.selectedAccountIdx !== null) {
            const activeAcc: any = store.allAccounts[store.selectedAccountIdx];
            const fallbackUrl =
                "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAACAAAAAgCAYAAABzenr0AAAACXBIWXMAAA7EAAAOxAGVKw4bAAABHElEQVRYhWM0VhH8z4AH8LCx4JMmCL78+oPC/4HGZ6LIdCqAUQewfPzyHUWAn4cThY8eh4TSBKnqBzwERh3Aws7GiiKQYW+BwpcQE0XVwMWLwv/z7TMK//vP3yj8jx8/oPBnHjqJwh/wEBh1AOPsZE+UuoCfXwBFASc7ahpBB+hxTgigp4kBD4FRB7Cgx3lo7zIUfrBdFwo/wvQCCh89TrffckDhrz1UhsJfXRyFwh/wEBh1AMFyAB0cOHcdr7yDkSZe+dFyYNA5gOXrt28oAl9+f0Xh7zp+CYWvJ6uK18AZqzei8H0dTVD4n76i1h0DHgKjDmBhYUftGr79jBpHP3/8QuFfenwbrzw7BxsKHz3O+bhR2xcDHgKjDgAAmYhW7ARMCXsAAAAASUVORK5CYII=";
            const activeSkin = await getCachedSkin(activeAcc.name);
            if (!activeSkin && !activeAcc._fetchingSkin && store.isTrulyOnline && !store.globalSettings.offlineMode) {
                activeAcc._fetchingSkin = true;
                fetchSkinBase64(activeAcc)
                    .then((b64) => {
                        activeAcc._fetchingSkin = false;
                        if (b64) {
                            saveSkin(activeAcc.name, b64);
                            if (skinImg) skinImg.src = b64;
                        }
                    })
                    .catch(() => {
                        activeAcc._fetchingSkin = false;
                    });
            }
            skinImg.src = activeSkin || fallbackUrl;
            skinImg.style.display = "block";
        } else if (skinImg) {
            skinImg.style.display = "none";
        }
        updateLaunchButton();
    };

    _changeAccount = async () => {
        const dropdown = document.getElementById("account-dropdown") as HTMLSelectElement | null;
        if (!dropdown) return;
        const newIdx = parseInt(dropdown.value, 10);
        if (!Number.isNaN(newIdx)) {
            store.selectedAccountIdx = newIdx;
            await writeSecureJson(store.accountFile, { list: store.allAccounts, lastUsed: store.selectedAccountIdx });
            updateAccountDropdown();
            renderUI();
            renderAccountManager();
        }
    };

}

export async function openSkinModal(): Promise<void> {
        if (store.uiSelectedAccRow === null) return;
        const seq = ++skinModalSeq;
        const acc = store.allAccounts[store.uiSelectedAccRow];
        const btnUpload = document.getElementById("btn-upload-skin") as HTMLButtonElement | null;
        const btnLink = document.getElementById("btn-link-ms-skin") as HTMLButtonElement | null;
        const divider = document.getElementById("skin-divider");
        const titleName = document.getElementById("skin-modal-name");
        if (titleName) titleName.textContent = acc.name;
        openManagedModal("modal-skin");
        if (acc.type === "offline") {
            if (btnUpload) {
                btnUpload.style.display = "block";
                btnUpload.textContent = t("btn_test_skin", "Charger un Skin Local");
            }
            if (btnLink) btnLink.style.display = "none";
            if (divider) divider.style.display = "none";
        } else {
            if (btnUpload) {
                btnUpload.style.display = "block";
                btnUpload.textContent = t("btn_test_skin", "Charger un Skin Local");
            }
            if (btnLink) btnLink.style.display = "block";
            if (divider) divider.style.display = "block";
        }
        const canvas = document.getElementById("fullscreen-skin-canvas") as HTMLCanvasElement | null;
        if (!canvas) return;
        canvas.style.transition = "opacity 0.2s ease";
        canvas.style.opacity = "0";
        const id = acc.type === "microsoft" && acc.uuid ? acc.uuid : null;

        async function loadSkinFromMojang(accParam: any): Promise<any> {
            const uuid = accParam.uuid;
            let token = null;
            if (accParam.type === "microsoft" && accParam.mclcAuth?.access_token) {
                try {
                    const refreshRes = await authApi.refreshMicrosoft(accParam.mclcAuth.meta.msaCacheKey) as any;
                    if (refreshRes.success && refreshRes.access_token) {
                        accParam.mclcAuth.access_token = refreshRes.access_token;
                    }
                    token = accParam.mclcAuth.access_token;
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in AccountUI.ts:", e);
                }
            }

            const res = await authApi.fetchMojangProfile({ token, uuid }) as any;
            if (res.success && res.data) {
                return res.data;
            }
            throw new Error(res.error || "Profile not found");
        }

        const STEVE_URL =
            "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAEAAAABACAYAAACqaXHeAAAFDUlEQVR42u2a20sUURzH97G0LKMotPuWbVpslj1olJXdjCgyisowsSjzgrB0gSKyC5UF1ZNQWEEQSBQ9dHsIe+zJ/+nXfM/sb/rN4ZwZ96LOrnPgyxzP/M7Z+X7OZc96JpEISfWrFhK0YcU8knlozeJKunE4HahEqSc2nF6zSEkCgGCyb+82enyqybtCZQWAzdfVVFgBJJNJn1BWFgC49/VpwGVlD0CaxQiA5HSYEwBM5sMAdKTqygcAG9+8coHKY/XXAZhUNgDYuBSPjJL/GkzVVhAEU5tqK5XZ7cnFtHWtq/TahdSw2l0HUisr1UKIWJQBAMehDuqiDdzndsP2EZECAG1ZXaWMwOCODdXqysLf++uXUGv9MhUHIByDOijjdiSAoH3ErANQD73C7TXXuGOsFj1d4YH4OTJAEy8y9Hd0mCaeZ5z8dfp88zw1bVyiYhCLOg1ZeAqC0ybaDttHRGME1DhDeVWV26u17lRAPr2+mj7dvULfHw2q65fhQRrLXKDfIxkau3ZMCTGIRR3URR5toU38HbaPiMwUcKfBAkoun09PzrbQ2KWD1JJaqswjdeweoR93rirzyCMBCmIQizqoizZkm2H7iOgAcHrMHbbV9KijkUYv7qOn55sdc4fo250e+vUg4329/Xk6QB/6DtOws+dHDGJRB3XRBve+XARt+4hIrAF4UAzbnrY0ve07QW8uHfB+0LzqanMM7qVb+3f69LJrD90/1axiEIs6qIs21BTIToewfcSsA+Bfb2x67OoR1aPPzu2i60fSNHRwCw221Suz0O3jO+jh6V1KyCMGse9721XdN5ePutdsewxS30cwuMjtC860T5JUKpXyKbSByUn7psi5l+juDlZYGh9324GcPKbkycaN3jUSAGxb46IAYPNZzW0AzgiQ5tVnzLUpUDCAbakMQXXrOtX1UMtHn+Q9/X5L4wgl7t37r85OSrx+TYl379SCia9KXjxRpiTjIZTBFOvrV1f8ty2eY/T7XJ81FQAwmA8ASH1ob68r5PnBsxA88/xAMh6SpqW4HRnLBrkOA9Xv5wPAZjAUgOkB+SHxgBgR0qSMh0zmZRsmwDJm1gFg2PMDIC8/nAHIMls8x8GgzOsG5WiaqREgYzDvpTwjLDy8NM15LpexDEA3LepjU8Z64my+8PtDCmUyRr+fFwA2J0eAFYA0AxgSgMmYBMZTwFQnO9RNAEaHOj2DXF5UADmvAToA2ftyxZYA5BqgmZZApDkdAK4mAKo8GzPlr8G8AehzMAyA/i1girUA0HtYB2CaIkUBEHQ/cBHSvwF0AKZFS5M0ZwMQtEaEAmhtbSUoDADH9ff3++QZ4o0I957e+zYAMt6wHkhzpjkuAcgpwNcpA7AZDLsvpwiuOkBvxygA6Bsvb0HlaeKIF2EbADZpGiGzBsA0gnwQHGOhW2snRpbpPexbAB2Z1oicAMQpTnGKU5ziFKc4xSlOcYpTnOIUpzgVmgo+XC324WfJAdDO/+ceADkCpuMFiFKbApEHkOv7BfzfXt+5gpT8V7rpfYJcDz+jAsB233r6yyBsJ0mlBCDofuBJkel4vOwBFPv8fyYAFPJ+wbSf/88UANNRVy4Awo6+Ig2gkCmgA5DHWjoA+X7AlM//owLANkX0w0359od++pvX8fdMAcj3/QJ9iJsAFPQCxHSnQt8vMJ3v2wCYpkhkAOR7vG7q4aCXoMoSgG8hFAuc/grMdAD4B/kHl9da7Ne9AAAAAElFTkSuQmCC";
        const customSkin = await getCustomSkin(acc.name);
        if (seq !== skinModalSeq) return;
        let currentSkinUrl = customSkin || STEVE_URL;

        async function applyTextures(): Promise<void> {
            let capeUrl = null;
            if (id) {
                try {
                    const data = await loadSkinFromMojang(acc);
                    if (seq !== skinModalSeq) return;
                    if (data.skinUrl && !customSkin) {
                        currentSkinUrl = data.skinUrl;
                    }
                    capeUrl = data.capeUrl;
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in AccountUI.ts:", e);
                }
            } else if (!customSkin && store.isTrulyOnline && !store.globalSettings.offlineMode) {
                try {
                    const rawRes = await authApi.fetchMojangRawSkin({ name: acc.name, uuid: null }) as any;
                    if (seq !== skinModalSeq) return;
                    if (rawRes?.success && rawRes.data) {
                        currentSkinUrl = "data:image/png;base64," + rawRes.data;
                        saveCustomSkin(acc.name, currentSkinUrl);
                    }
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in AccountUI.ts:", e);
                }
            }
            if (seq !== skinModalSeq) return;
            if (!fullscreenSkinViewer && canvas) {
                try {
                    const { SkinViewer: SkinViewerCtor, WalkingAnimation } = await import("skinview3d");
                    if (seq !== skinModalSeq) return;
                    fullscreenSkinViewer = new SkinViewerCtor({
                        canvas,
                        width: 200,
                        height: 300,
                    });
                    fullscreenSkinViewer.controls.enableRotate = true;
                    fullscreenSkinViewer.controls.enableZoom = true;
                    fullscreenSkinViewer.animation = new WalkingAnimation();

                    if (fullscreenSkinViewer.scene) {
                        fullscreenSkinViewer.scene.traverse((child: any) => {
                            if (child.isLight && child.shadow && child.shadow.bias < -16) {
                                child.shadow.bias = -0.001;
                            }
                        });
                    }
                } catch (webglErr) {
                    console.error("WebGL not supported:", webglErr);
                    canvas.style.display = "none";
                    if (!document.getElementById("skin-webgl-error")) {
                        const fallback = document.createElement("div");
                        fallback.id = "skin-webgl-error";
                        fallback.style.color = "#f87171";
                        fallback.style.textAlign = "center";
                        fallback.style.padding = "20px";
                        fallback.style.width = "200px";
                        fallback.textContent = t("msg_webgl_unsupported", "Aperçu 3D indisponible\n(WebGL non supporté)");
                        if (canvas.parentElement) canvas.parentElement.appendChild(fallback);
                    }
                    return;
                }
            } else if (fullscreenSkinViewer) {
                if (fullscreenSkinViewer.animation) fullscreenSkinViewer.animation.paused = false;
            }
            const variantSelect = document.getElementById("skin-variant-select") as HTMLSelectElement | null;
            const currentModel = toSkinModel(variantSelect ? variantSelect.value : "classic");
            try {
                store.lastLoadedSkinUrl = currentSkinUrl;
                if (fullscreenSkinViewer) await fullscreenSkinViewer.loadSkin(currentSkinUrl, { model: currentModel });
            } catch (_) {
                store.lastLoadedSkinUrl = STEVE_URL;
                try {
                    if (fullscreenSkinViewer) await fullscreenSkinViewer.loadSkin(STEVE_URL, { model: currentModel });
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in AccountUI.ts:", e);
                }
            }
            try {
                if (capeUrl && fullscreenSkinViewer) {
                    await fullscreenSkinViewer.loadCape(capeUrl);
                } else if (fullscreenSkinViewer) {
                    await fullscreenSkinViewer.loadCape(null);
                }
            } catch (_) {
                try {
                    if (fullscreenSkinViewer) fullscreenSkinViewer.loadCape(null);
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in AccountUI.ts:", e);
                }
            }
            if (canvas) canvas.style.opacity = "1";
        }
        applyTextures();
    }

export function updateSkinVariantPreview(select: HTMLSelectElement): void {
    if (fullscreenSkinViewer && store.lastLoadedSkinUrl) {
        fullscreenSkinViewer.loadSkin(store.lastLoadedSkinUrl, { model: toSkinModel(select.value) });
    }
}

export function closeSkinModal(): void {
    skinModalSeq++;
    closeManagedModal("modal-skin");
    if (fullscreenSkinViewer) {
        if (fullscreenSkinViewer.animation) {
            fullscreenSkinViewer.animation.paused = true;
        }
        if (typeof fullscreenSkinViewer.dispose === "function") {
            fullscreenSkinViewer.dispose();
            fullscreenSkinViewer = null;
        }
    }
}

export function previewLocalSkin(input: HTMLInputElement): void {
    const file = input.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = (e) => {
        const img = new Image();
        img.onload = () => {
            if (img.width !== 64 || (img.height !== 64 && img.height !== 32)) {
                if (showToast) {
                    showToast(t("msg_err_skin_invalid", "Erreur: Le fichier doit être une image de Skin Minecraft valide (64x64 pixels)."), "error");
                }
                return;
            }
            if (fullscreenSkinViewer) {
                const variantSelect = document.getElementById("skin-variant-select") as HTMLSelectElement | null;
                const currentModel = toSkinModel(variantSelect ? variantSelect.value : "classic");
                const resultUrl = typeof e.target?.result === "string" ? e.target.result : "";
                store.lastLoadedSkinUrl = resultUrl;
                fullscreenSkinViewer.loadSkin(resultUrl, { model: currentModel });
                showToast(t("msg_skin_preview", "Skin chargé dans le visualiseur !"), "info");
            }
        };
        if (typeof e.target?.result === "string") img.src = e.target.result;
    };
    reader.readAsDataURL(file);
    input.value = "";
}

export async function exportSkin(): Promise<void> {
        if (store.uiSelectedAccRow === null) return;
        const acc = store.allAccounts[store.uiSelectedAccRow];
        const urlToExport = store.lastLoadedSkinUrl;
        if (!urlToExport) return;
        try {
            let finalUrl = urlToExport;
            if (!urlToExport.startsWith("data:")) {
                const res = await fetch(urlToExport, { signal: AbortSignal.timeout(15000) });
                if (!res.ok) throw new Error("Impossible de récupérer le skin");
                const blob = await res.blob();
                finalUrl = URL.createObjectURL(blob);
            }
            const a = document.createElement("a");
            a.href = finalUrl;
            const fileName = `${acc.name}_skin.png`;
            a.download = fileName;
            document.body.appendChild(a);
            a.click();
            document.body.removeChild(a);
            if (!urlToExport.startsWith("data:")) {
                URL.revokeObjectURL(finalUrl);
            }
            const homeDir = osUtils.userInfo().homedir;
            const downloadsDir = homeDir ? pathUtils.join(homeDir, "Downloads") : "";
            const destPath = downloadsDir ? pathUtils.join(downloadsDir, fileName) : fileName;
            setTimeout(() => {
                void shellUtils.showItemInFolder(destPath).catch(() => {});
            }, 250);
            showToast(
                t("msg_skin_exported_path", "Skin exporté : {path}").replace("{path}", destPath),
                "success",
            );
        } catch (e) {
            console.error(e);
            showToast(t("msg_err_skin_export", "Erreur lors de l'exportation du skin."), "error");
        }
    }

export async function uploadSkinToMojang(input: HTMLInputElement): Promise<void> {
        const file = input.files?.[0];
        if (!file) return;
        if (store.uiSelectedAccRow === null) return;
        const acc = store.allAccounts[store.uiSelectedAccRow];
        if (acc.type !== "microsoft" || !acc.mclcAuth) {
            showToast(t("msg_err_invalid_acc", "Compte invalide."), "error");
            return;
        }
        const variantSelect = document.getElementById("skin-variant-select") as HTMLSelectElement | null;
        const variant = variantSelect?.value || "classic";
        showToast(t("msg_skin_uploading", "Envoi vers Mojang en cours..."), "info");
        try {
            const refreshRes = await authApi.refreshMicrosoft(acc.mclcAuth.meta.msaCacheKey) as any;
            if (refreshRes.success && refreshRes.access_token) {
                acc.mclcAuth.access_token = refreshRes.access_token;
                await writeSecureJson(store.accountFile, { list: store.allAccounts, lastUsed: store.selectedAccountIdx });
            }
            if (file.size > 2 * 1024 * 1024) {
                throw new Error(t("msg_err_skin_size", "Fichier skin trop volumineux (max 2 Mo)."));
            }
            const skinData = await file.arrayBuffer();
            const res = await authApi.uploadMojangSkin({
                accessToken: acc.mclcAuth.access_token,
                skinData,
                variant,
            }) as any;
            if (res.success) {
                showToast(t("msg_skin_uploaded", "Skin mis à jour avec succès sur Mojang !"), "success");
                try {
                    const { faceB64, fullSkinB64 } = await new Promise<{ faceB64: string | null; fullSkinB64: string | null }>((resolve) => {
                        const img = new Image();
                        let fullSkin: string | null = null;
                        img.onload = () => {
                            const canvas = document.createElement("canvas");
                            canvas.width = 32;
                            canvas.height = 32;
                            const ctx = canvas.getContext("2d");
                            if (!ctx) {
                                resolve({ faceB64: null, fullSkinB64: null });
                                return;
                            }
                            ctx.imageSmoothingEnabled = false;
                            ctx.drawImage(img, 8, 8, 8, 8, 0, 0, 32, 32);
                            ctx.drawImage(img, 40, 8, 8, 8, 0, 0, 32, 32);
                            resolve({ faceB64: canvas.toDataURL("image/png"), fullSkinB64: fullSkin });
                        };
                        img.onerror = () => resolve({ faceB64: null, fullSkinB64: null });
                        const reader = new FileReader();
                        reader.onload = (e) => {
                            fullSkin = typeof e.target?.result === "string" ? e.target.result : null;
                            if (fullSkin) img.src = fullSkin;
                        };
                        reader.onerror = () => resolve({ faceB64: null, fullSkinB64: null });
                        reader.readAsDataURL(file);
                    });

                    if (fullSkinB64) saveCustomSkin(acc.name, fullSkinB64);
                    if (faceB64) saveSkin(acc.name, faceB64);
                } catch (err) {
                    console.warn("Face extraction error:", err);
                }
                updateAccountDropdown();
                renderAccountManager();
                const expectedRow = store.uiSelectedAccRow;
                setTimeout(() => {
                    const skinModal = document.getElementById("modal-skin");
                    if (skinModal && skinModal.style.display !== "none" && store.uiSelectedAccRow === expectedRow) {
                        openSkinModal();
                    }
                }, 1000);
            } else if (showToast) {
                showToast(t("msg_err_skin_upload", "Erreur: ") + res.error, "error");
            }
        } catch (e: any) {
            showToast("Erreur: " + e.message, "error");
        }
        input.value = "";
    }
