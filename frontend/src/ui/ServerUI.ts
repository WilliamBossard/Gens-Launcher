import { store } from "../store";
import { tauriInvoke } from "../tauri/client";
import { escapeHTML, et, showToast, t } from "../utils";

let _checkServerStatus: (...args: any[]) => any = () => {};
export function checkServerStatus(...args: any[]): any {
    return _checkServerStatus(...args);
}


export function setupServer(): void {
    let _isCheckingServer = false;
    _checkServerStatus = async () => {
        if (_isCheckingServer) return;

        const ip = store.globalSettings.serverIp ? store.globalSettings.serverIp.trim() : "";
        const banner = document.getElementById("server-banner-container");
        if (!banner) return;
        if (!ip || store.globalSettings.offlineMode || !store.isTrulyOnline) {
            banner.style.display = "none";
            return;
        }

        _isCheckingServer = true;
        banner.style.display = "flex";
        if (banner.innerHTML === "") {
            banner.innerHTML = `<div class="u-s292">${t("msg_server_search", "Recherche du serveur")} ${escapeHTML(ip)}...</div>`;
        }
        try {
            const res = (await tauriInvoke("cmd_ping_server", { ip })) as {
                success?: boolean;
                error?: string;
                data?: any;
            };
            if (!res.success) throw new Error(`ping HTTP ${res.error}`);
            const data = res.data;
            if (data.online) {
                const safeIcon =
                    data.icon &&
                    (/^https:\/\//i.test(data.icon) ||
                        /^data:image\/(?:png|jpe?g|gif|webp|bmp|x-icon|vnd\.microsoft\.icon)(?:;|,)/i.test(
                            data.icon
                        ))
                        ? data.icon
                        : "";
                const iconHtml = safeIcon
                    ? `<img src="${escapeHTML(safeIcon)}" class="u-s293">`
                    : `<div class="u-s294"></div>`;
                let motdNode: DocumentFragment | null = null;
                if (data.motd?.html) {
                    const parser = new DOMParser();
                    const doc = parser.parseFromString(data.motd.html, "text/html");
                    const clean = document.createDocumentFragment();
                    const SAFE_MC_CLASS =
                        /^mc-(?:c-[a-z_]{3,16}|bold|italic|underlined|strikethrough)$/;
                    const HEX_COLOR_RE = /^#[0-9a-fA-F]{3,8}$/;
                    const processNode = (src: Node, dest: Node) => {
                        for (const child of Array.from(src.childNodes)) {
                            if (child.nodeType === Node.TEXT_NODE) {
                                dest.appendChild(
                                    document.createTextNode(child.textContent || "")
                                );
                            } else if (child.nodeType === Node.ELEMENT_NODE) {
                                const el = child as HTMLElement;
                                if (el.tagName === "BR") {
                                    dest.appendChild(document.createElement("br"));
                                } else if (el.tagName === "SPAN") {
                                    const span = document.createElement("span");
                                    for (const cls of Array.from(el.classList)) {
                                        if (SAFE_MC_CLASS.test(cls)) span.classList.add(cls);
                                    }
                                    const rgb = el.getAttribute("data-mc-rgb") || "";
                                    if (HEX_COLOR_RE.test(rgb)) {
                                        span.style.color = rgb;
                                    }
                                    processNode(el, span);
                                    dest.appendChild(span);
                                } else {
                                    processNode(el, dest);
                                }
                            }
                        }
                    };
                    processNode(doc.body, clean);
                    motdNode = clean;
                }
                const safePlayerCount = (v: unknown): string => {
                    const n = Number(v);
                    return Number.isFinite(n) && n >= 0 ? String(Math.trunc(n)) : "?";
                };
                banner.innerHTML = `
                ${iconHtml}
                <div class="server-banner-info">
                    <div class="server-banner-ip">${escapeHTML(ip)}</div>
                    <div class="server-banner-motd"></div>
                </div>
                <div class="server-banner-status">
                    <div class="server-banner-online">[+] ${et("msg_online", "En ligne")}</div>
                    <div class="server-banner-players">${safePlayerCount(data.players?.online)} / ${safePlayerCount(data.players?.max)} ${et("lbl_players", "joueurs")}</div>
                    <button id="btn-server-quickplay" class="btn-primary server-join-btn">${et("btn_join_server", "Rejoindre")}</button>
                </div>`;
                const qpBtn = banner.querySelector("#btn-server-quickplay");
                if (qpBtn) {
                    qpBtn.addEventListener("click", () => {
                        if (store.selectedInstanceIdx === null) {
                            showToast(
                                t("msg_select_inst", "Sélectionnez une instance d'abord !"),
                                "error"
                            );
                            return;
                        }
                        if (
                            store.selectedAccountIdx === null ||
                            !store.allAccounts[store.selectedAccountIdx]
                        ) {
                            showToast(
                                t(
                                    "msg_err_no_account",
                                    "Veuillez ajouter un compte dans l'onglet Compte pour pouvoir jouer."
                                ),
                                "error"
                            );
                            return;
                        }
                        const inst = store.allInstances[store.selectedInstanceIdx];
                        if (!inst) return;
                        const verParts = String(inst.version || "").split(".");
                        const minor = verParts[0] === "1" ? parseInt(verParts[1], 10) || 20 : 99;
                        const qpType = minor < 20 ? "legacy" : "multiplayer";
                        store._pendingQuickPlay = { type: qpType, identifier: ip };
                        document.getElementById("launch-btn")?.click();
                    });
                }
                const motdBox = banner.querySelector(".server-banner-motd");
                if (motdBox) {
                    if (motdNode) motdBox.replaceChildren(motdNode);
                    else motdBox.textContent = "Serveur Minecraft";
                }
            } else {
                banner.innerHTML = `
                <div class="u-s295">[X]</div>
                <div class="u-s296">
                    <div class="u-s297">${escapeHTML(ip)}</div>
                    <div class="u-s298">${t("msg_server_offline_desc", "Le serveur est actuellement hors-ligne.")}</div>
                </div>`;
            }
        } catch {
            banner.innerHTML = `<div class="u-s299">${t("msg_server_error", "Erreur de connexion à")} ${escapeHTML(ip)}</div>`;
        } finally {
            _isCheckingServer = false;
        }
    };
}
