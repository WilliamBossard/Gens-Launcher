import defaultEn from "./locales/en.json";
import defaultFr from "./locales/fr.json";
import { store } from "./store";
import { fsMkdir, fsReaddir, fsReadText, fsWriteText, getBootInfo, pathUtils } from "./tauri/client";

export async function setupLang(): Promise<void> {
    window.applyTranslations = () => {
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

        const cv = document.getElementById("current-app-version");
        if (cv) cv.textContent = `v${getBootInfo().version}`;
        if (window.updateLaunchButton) window.updateLaunchButton();
        if (window.updateRPC) window.updateRPC();
    };

    const syncReadyPromise = (async () => {
        async function syncLangFile(filePath: string, defaultObj: Record<string, any>) {
            let current: Record<string, any> = {};
            if (await window.existsSafe(filePath)) {
                try {
                    current = JSON.parse(await fsReadText(filePath));
                } catch (e: any) {
                    if (e && e.code !== "ENOENT") console.warn("Ignored error in lang.ts:", e);
                }
            }
            const merged = Object.assign({}, defaultObj, current);
            const dir = pathUtils.dirname(filePath);
            if (!(await window.existsSafe(dir))) {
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

    window.loadLanguage = async (code: string) => {
        await syncReadyPromise;
        const safeCode = typeof code === "string" && /^[a-zA-Z0-9_-]{1,32}$/.test(code.trim()) ? code.trim() : "fr";
        const p = pathUtils.join(store.langDir, `${safeCode}.json`);
        if (await window.existsSafe(p)) {
            try {
                const content = await fsReadText(p);
                store.currentLangObj = JSON.parse(content);
                window.applyTranslations();
            } catch (e) {
                console.error("Erreur lecture fichier de langue:", e);
            }
        }
    };

    window.changeLanguage = async (code: string) => {
        store.globalSettings.language = code;
        if (window.safeWriteJSONAsync) {
            await window.safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        } else {
            await fsWriteText(store.settingsFile, JSON.stringify(store.globalSettings, null, 2));
        }
        await window.loadLanguage(code);
        if (window.renderUI) window.renderUI();
        if (window.checkServerStatus && store.globalSettings.serverIp?.trim()) {
            window.checkServerStatus();
        }
        if (window.checkAchievement) {
            window.checkAchievement("polyglot");
        }
    };

    window.saveFirstLaunch = async () => {
        const input = document.getElementById("first-launch-lang") as HTMLSelectElement | HTMLInputElement | null;
        const code = input ? input.value : "fr";
        store.globalSettings.language = code;
        if (window.safeWriteJSONAsync) {
            await window.safeWriteJSONAsync(store.settingsFile, store.globalSettings);
        } else {
            await fsWriteText(store.settingsFile, JSON.stringify(store.globalSettings, null, 2));
        }
        await window.loadLanguage(code);
        if (window.populateLangDropdown) await window.populateLangDropdown();
        const modal = document.getElementById("modal-first-launch");
        if (modal) modal.style.display = "none";
    };

    window.populateLangDropdown = async () => {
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
