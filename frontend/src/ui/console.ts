import { store } from "../store";
import { copyToClipboard, showToast, t } from "../utils";

const $ = <T extends HTMLElement = any>(id: string): T | null => document.getElementById(id) as T | null;

let _consoleLogLevel: "all" | "info" | "warn" | "error" = "all";
let _consoleAutoScrollPaused = false;
let _consoleFilterTimer: ReturnType<typeof setTimeout> | null = null;

export function isConsoleAutoScrollPaused(): boolean {
    return _consoleAutoScrollPaused;
}

export function hasActiveConsoleFilter(): boolean {
    if (_consoleLogLevel !== "all") return true;
    const filterInput = $("console-filter") as HTMLInputElement | null;
    return Boolean(filterInput?.value);
}

export function applyConsoleFilters(): void {
    const filterInput = $("console-filter") as HTMLInputElement | null;
    const rawFilter = filterInput?.value || "";
    const filter = rawFilter.toLowerCase();
    const logLines = document.querySelectorAll("#log-output .log-line");
    logLines.forEach((line) => {
        const text = line.textContent || "";
        const lower = text.toLowerCase();
        const matchesText = !filter || lower.includes(filter);
        let matchesLevel = true;
        if (_consoleLogLevel === "error") {
            matchesLevel = line.classList.contains("log-error");
        } else if (_consoleLogLevel === "warn") {
            matchesLevel = line.classList.contains("log-warn") || line.classList.contains("log-error");
        } else if (_consoleLogLevel === "info") {
            matchesLevel = !line.classList.contains("log-warn") && !line.classList.contains("log-error");
        }
        const visible = matchesText && matchesLevel;
        line.classList.toggle("log-hidden", !visible);

        // Surlignage sûr des occurrences via nœuds DOM (sans innerHTML)
        if (visible && filter && matchesText) {
            const frag = document.createDocumentFragment();
            let pos = 0;
            let idx = lower.indexOf(filter, pos);
            while (idx !== -1) {
                if (idx > pos) {
                    frag.appendChild(document.createTextNode(text.slice(pos, idx)));
                }
                const mark = document.createElement("mark");
                mark.className = "console-highlight";
                mark.textContent = text.slice(idx, idx + rawFilter.length);
                frag.appendChild(mark);
                pos = idx + rawFilter.length;
                idx = lower.indexOf(filter, pos);
            }
            if (pos < text.length) {
                frag.appendChild(document.createTextNode(text.slice(pos)));
            }
            line.textContent = "";
            line.appendChild(frag);
        } else if (!filter && line.querySelector(".console-highlight")) {
            line.textContent = text;
        }
    });
}

export async function copyCrashLog(): Promise<void> {
    if (store._currentCrashLog) {
        const success = await copyToClipboard(store._currentCrashLog);
        if (success) {
            showToast(t("msg_logs_copied", "Logs copiés dans le presse-papier !"), "success");
        } else {
            showToast(t("msg_err_copy", "Erreur lors de la copie."), "error");
        }
    } else {
        showToast(t("msg_no_logs", "Aucun log à copier."), "error");
    }
}

export function setupConsole(): void {
    document.querySelectorAll(".console-level-btn").forEach((btn) => {
        btn.addEventListener("click", () => {
            const lvl = (btn.getAttribute("data-log-level") || "all") as "all" | "info" | "warn" | "error";
            _consoleLogLevel = lvl;
            document.querySelectorAll(".console-level-btn").forEach((b) => b.classList.toggle("active", b === btn));
            applyConsoleFilters();
        });
    });

    $("btn-pause-logs")?.addEventListener("click", (ev: Event) => {
        _consoleAutoScrollPaused = !_consoleAutoScrollPaused;
        const btn = ev.currentTarget as HTMLElement | null;
        if (btn) {
            btn.classList.toggle("paused", _consoleAutoScrollPaused);
            btn.textContent = _consoleAutoScrollPaused
                ? t("btn_resume_logs", "Reprendre") || "Reprendre"
                : t("btn_pause_logs", "Pause") || "Pause";
        }
    });

    $("btn-clear-logs")?.addEventListener("click", () => {
        const out = $("log-output");
        if (out) out.innerHTML = "";
    });

    $("console-filter")?.addEventListener("input", () => {
        if (_consoleFilterTimer) clearTimeout(_consoleFilterTimer);
        _consoleFilterTimer = setTimeout(() => {
            _consoleFilterTimer = null;
            applyConsoleFilters();
        }, 150);
    });
}
