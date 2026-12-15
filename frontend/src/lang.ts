import { checkAchievement } from "./achievements";
import { updateRPC } from "./discord";
import defaultEn from "./locales/en.json";
import defaultFr from "./locales/fr.json";
import { store } from "./store";
import { fsMkdir, fsReaddir, fsReadText, fsWriteText, getBootInfo, pathUtils } from "./tauri/client";
import { existsSafe, safeWriteJSONAsync } from "./utils";
import { renderUI } from "./ui/InstancesUI";
import { checkServerStatus } from "./ui/ServerUI";
import { updateLaunchButton } from "./launch/launchUI";

let _applyTranslations: () => void = () => {};
let _loadLanguage: (code: string) => Promise<void> = async () => {};
let _changeLanguage: (code: string) => Promise<void> = async () => {};
let _saveFirstLaunch: () => Promise<void> = async () => {};
let _populateLangDropdown: () => Promise<void> = async () => {};

export function applyTranslations(): void {
    _applyTranslations();
}
export function loadLanguage(code: string): Promise<void> {
    return _loadLanguage(code);
}
export function changeLanguage(code: string): Promise<void> {
    return _changeLanguage(code);
}
export function saveFirstLaunch(): Promise<void> {
    return _saveFirstLaunch();
}
export function populateLangDropdown(): Promise<void> {
    return _populateLangDropdown();
}

export async function setupLang(): Promise<void> {
    _applyTranslations = () => {
        document.querySelectorAll("[data-i18n]").forEach((element) => {
            const el = element as HTMLElement;
            const key = el.getAttribute("data-i18n");
            if (key && store.currentLangObj[key]) {
                if (el instanceof HTMLInputElement && el.type === "text") {
                    el.placeholder = store.currentLangObj[key];
                } else {
                    el.textContent = store.currentLangObj[key];
                }
            }
        });
        document.querySelectorAll("[data-i18n-title]").forEach((element) => {
            const el = element as HTMLElement;
            const key = el.getAttribute("data-i18n-title");
            if (key && store.currentLangObj[key]) el.title = store.currentLangObj[key];
        });
        document.querySelectorAll("[data-i18n-tooltip]").forEach((element) => {
            const el = element as HTMLElement;
            const key = el.getAttribute("data-i18n-tooltip");
            if (key && store.currentLangObj[key]) {
                el.setAttribute("data-tooltip", store.currentLangObj[key]);
            }
        });
        document.querySelectorAll("[data-i18n-placeholder]").forEach((element) => {
            const el = element as HTMLInputElement | HTMLTextAreaElement;
            const key = el.getAttribute("data-i18n-placeholder");
            if (key && store.currentLangObj[key]) {
                el.placeholder = store.currentLangObj[key];
            }
        });

        const cv = document.getElementById("current-app-version");
        if (cv) cv.textContent = `v${getBootInfo().version}`;
        updateLaunchButton();
        updateRPC();
    };

    const syncReadyPromise = (async () => {
        async function syncLangFile(filePath: string, defaultObj: Record<string, any>) {
            const current: Record<string, any> = Object.create(null);
            if (await existsSafe(filePath)) {
                try {
                    const parsed = JSON.parse(await fsReadText(filePath));
                    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
                        for (const [k, v] of Object.entries(parsed)) {
                            if (k !== "__proto__" && k !== "constructor" && k !== "prototype") {
                                current[k] = v;
                            }
                        }
                    }
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in lang.ts:", e);
                }
            }
            const merged = Object.assign(Object.create(null), defaultObj, current);
            const dir = pathUtils.dirname(filePath);
            if (!(await existsSafe(dir))) {
                await fsMkdir(dir, { recursive: true });
            }
            const mergedJson = JSON.stringify(merged, null, 2);
            if (JSON.stringify(current, null, 2) !== mergedJson) {
                await fsWriteText(filePath, mergedJson);
            }
        }

        await syncLangFile(pathUtils.join(store.langDir, "fr.json"), defaultFr);
        await syncLangFile(pathUtils.join(store.langDir, "en.json"), defaultEn);
    })();

    _loadLanguage = async (code: string) => {
        await syncReadyPromise;
        const safeCode = typeof code === "string" && /^[a-zA-Z0-9_-]{1,32}$/.test(code.trim()) ? code.trim() : "fr";
        const p = pathUtils.join(store.langDir, `${safeCode}.json`);
        if (await existsSafe(p)) {
            try {
                const content = await fsReadText(p);
                const parsed = JSON.parse(content);
                const safeObj: Record<string, any> = Object.create(null);
                if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
                    for (const [k, v] of Object.entries(parsed)) {
                        if (k !== "__proto__" && k !== "constructor" && k !== "prototype") {
                            safeObj[k] = v;
                        }
                    }
                }
                store.currentLangObj = safeObj;
                applyTranslations();
            } catch (e) {
                console.error("Erreur lecture fichier de langue:", e);
            }
        }
    };

    _changeLanguage = async (code: string) => {
        store.globalSettings.language = code;
        await safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        await loadLanguage(code);
        renderUI();
        if (checkServerStatus && store.globalSettings.serverIp?.trim()) {
            checkServerStatus();
        }
        checkAchievement("polyglot");
    };

    _saveFirstLaunch = async () => {
        const input = document.getElementById("first-launch-lang") as HTMLSelectElement | HTMLInputElement | null;
        const code = input ? input.value : "fr";
        store.globalSettings.language = code;
        await safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        await loadLanguage(code);
        await populateLangDropdown();
        const modal = document.getElementById("modal-first-launch");
        if (modal) modal.style.display = "none";
    };

    _populateLangDropdown = async () => {
        await syncReadyPromise;
        const select = document.getElementById("global-lang") as HTMLSelectElement | null;
        if (!select) return;
        select.innerHTML = "";
        const allFiles: string[] = await fsReaddir(store.langDir);
        allFiles
            .filter((f) => f.endsWith(".json"))
            .forEach((f) => {
                const code = f.replace(".json", "");
                const opt = document.createElement("option");
                opt.value = code;
                opt.textContent = code.toUpperCase();
                if (code === store.globalSettings.language) opt.selected = true;
                select.appendChild(opt);
            });
    };

    await syncReadyPromise;
}
