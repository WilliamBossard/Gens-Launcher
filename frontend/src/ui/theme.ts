import { store } from "../store";
import { getBootInfo, pathUtils } from "../tauri/client";
import { existsSafe, isPathInsideDir, pathToFileUrl } from "../utils";

let _applyTheme: (...args: any[]) => any = () => {};
export function applyTheme(...args: any[]): any {
    return _applyTheme(...args);
}


export function setupTheme(): void {
    _applyTheme = async () => {
        const root = document.documentElement;
        const th = store.globalSettings.theme || {
            accent: "#007acc",
            bg: "",
            dim: 0.5,
            blur: 5,
            panelOpacity: 0.6,
        };
        const accentRaw = String(th.accent || "#007acc");
        const accent = /^#[0-9a-fA-F]{3,8}$/.test(accentRaw) ? accentRaw : "#007acc";
        root.style.setProperty("--accent", accent);

        const disableTransp = Boolean(store.globalSettings.disableTransparency);
        const rawOp =
            th.panelOpacity !== undefined ? parseFloat(String(th.panelOpacity)) : 0.6;
        const op = disableTransp
            ? 1
            : Math.max(0.1, Math.min(1, Number.isNaN(rawOp) ? 0.6 : rawOp));

        root.style.setProperty("--panel-opacity", String(op));

        const isLight = false;
        if (!isLight) {
            root.style.setProperty("--bg-main", `rgba(30, 30, 30, ${op})`);
            root.style.setProperty("--bg-panel", `rgba(45, 45, 48, ${op})`);
            root.style.setProperty("--bg-toolbar", `rgba(51, 51, 55, ${op})`);
        }

        const appBg = document.getElementById("app-background");
        if (appBg) {
            const { appData } = getBootInfo();
            const safeDataDir = appData ? pathUtils.join(appData, "GensLauncher") : null;
            const isSandboxed = Boolean(
                th.bg && safeDataDir && isPathInsideDir(th.bg, safeDataDir)
            );
            if (isSandboxed && (await existsSafe(th.bg))) {
                const parsedDim = parseFloat(String(th.dim));
                const parsedBlur = parseInt(String(th.blur), 10);
                const dim = Math.max(0, Math.min(0.95, Number.isNaN(parsedDim) ? 0.5 : parsedDim));
                const blur = Math.max(0, Math.min(50, Number.isNaN(parsedBlur) ? 5 : parsedBlur));
                appBg.style.backgroundImage = `url("${pathToFileUrl(th.bg)}")`;
                appBg.style.filter = disableTransp
                    ? "none"
                    : `brightness(${1 - dim}) blur(${blur}px)`;
            } else {
                appBg.style.backgroundImage = "";
                appBg.style.filter = "";
            }
        }

        if (store.globalSettings.disableAnimations) document.body.classList.add("no-animations");
        else document.body.classList.remove("no-animations");

        if (disableTransp) document.body.classList.add("no-transparency");
        else document.body.classList.remove("no-transparency");
    };
}
