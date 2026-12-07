import type { MinecraftInstance } from "../types/models";
import { store } from "../store";
import { escapeHTML, et, safeDir, safeWriteJSONAsync, showToast, sysLog, t } from "../utils";
import { ipcInvoke, pathUtils } from "../tauri/client";

let _addServer: (...args: any[]) => any = () => {};
export function addServer(...args: any[]): any {
    return _addServer(...args);
}
let _pingServers: (...args: any[]) => any = () => {};
export function pingServers(...args: any[]): any {
    return _pingServers(...args);
}
let _removeServer: (...args: any[]) => any = () => {};
export function removeServer(...args: any[]): any {
    return _removeServer(...args);
}
let _renderServersManager: (...args: any[]) => any = () => {};
export function renderServersManager(...args: any[]): any {
    return _renderServersManager(...args);
}
let _setAutoConnect: (...args: any[]) => any = () => {};
export function setAutoConnect(...args: any[]): any {
    return _setAutoConnect(...args);
}


const path = pathUtils;

export function setup(): void {
    async function syncServersDat(inst: MinecraftInstance): Promise<void> {
        try {
            const instDir = path.join(store.instancesRoot, safeDir(inst.name));
            await ipcInvoke("sync-servers-dat", {
                instanceDir: instDir,
                servers: Array.isArray(inst.servers) ? inst.servers : [],
                replace: true,
            });
        } catch (e: any) {
            sysLog(`Erreur sync servers.dat : ${e.message || e}`, true);
        }
    }

    _addServer = async () => {
        const input = document.getElementById("new-server-ip") as HTMLInputElement | null;
        const ip = input ? input.value.trim() : "";
        if (!ip) return;
        const serverValid = /^[a-zA-Z0-9.-]+(:\d{1,5})?$/.test(ip);
        if (!serverValid) {
            showToast(t("msg_err_server_invalid", "Adresse de serveur invalide."), "error");
            return;
        }
        const portMatch = ip.match(/:(\d+)$/);
        if (portMatch) {
            const port = parseInt(portMatch[1], 10);
            if (port < 1 || port > 65535) {
                showToast(t("msg_err_server_invalid", "Port invalide (1-65535)."), "error");
                return;
            }
        }
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        if (!inst.servers) inst.servers = [];
        if (!inst.servers.includes(ip)) {
            inst.servers.push(ip);
            safeWriteJSONAsync(store.instanceFile, store.allInstances);
            await syncServersDat(inst);
        }
        if (input) input.value = "";
        await renderServersManager();
    };

    _removeServer = async (index: number) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst?.servers) return;
        inst.servers.splice(index, 1);
        safeWriteJSONAsync(store.instanceFile, store.allInstances);
        await syncServersDat(inst);
        await renderServersManager();
    };

    _setAutoConnect = async (ip: string) => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        inst.autoConnect = inst.autoConnect === ip ? null : ip;
        safeWriteJSONAsync(store.instanceFile, store.allInstances);
        await renderServersManager();
    };

    async function syncServersDatToStore(inst: MinecraftInstance): Promise<boolean> {
        try {
            const instDir = path.join(store.instancesRoot, safeDir(inst.name));
            const ips = await ipcInvoke("read-servers-dat-ips", { instanceDir: instDir });
            if (!Array.isArray(ips) || ips.length === 0) return false;
            if (!inst.servers) inst.servers = [];
            let changed = false;
            for (const ip of ips) {
                if (!inst.servers.includes(ip)) {
                    inst.servers.push(ip);
                    changed = true;
                }
            }
            if (changed) {
                safeWriteJSONAsync(store.instanceFile, store.allInstances);
                sysLog(
                    `syncServersDatToStore : ${inst.name} — ${ips.length} serveur(s) importé(s) depuis servers.dat`
                );
            }
            return changed;
        } catch (e: any) {
            sysLog(`syncServersDatToStore erreur : ${e.message || e}`, true);
            return false;
        }
    }

    let _serversRenderSeq = 0;
    _renderServersManager = async () => {
        const list = document.getElementById("server-list");
        if (!list) return;
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const seq = ++_serversRenderSeq;
        list.innerHTML = `<div class="u-s225">${et("msg_loading", "Chargement...")}</div>`;
        await syncServersDatToStore(inst);
        if (seq !== _serversRenderSeq) return;
        if (!inst.servers || inst.servers.length === 0) {
            list.innerHTML = `<div class="u-s226">${et("msg_no_servers", "Aucun serveur.")}</div>`;
            return;
        }
        let srvHtml = "";
        inst.servers.forEach((ip: string, i: number) => {
            const isAuto = inst.autoConnect === ip;
            const safeIp = escapeHTML(ip);
            const autoBtnHtml = `<button class="btn-secondary btn-auto-connect server-autoconnect-btn${isAuto ? " is-active" : ""}" data-ip="${safeIp}" title="${et("lbl_quick_connect", "Connexion automatique au lancement")}">&gt;&gt; ${et("btn_auto_connect", "Auto")}</button>`;
            srvHtml += `
            <div class="server-card-row${isAuto ? " is-active" : ""}">
                <div class="server-card-info">
                    <span class="server-card-ip">${safeIp}</span>
                    <div id="srv-ping-${i}" class="server-card-ping">- ${et("msg_ping", "Ping...")}</div>
                </div>
                <div class="server-card-actions">
                    ${autoBtnHtml}
                    <button class="btn-secondary btn-remove-server server-remove-btn" data-index="${i}">${et("btn_delete", "Supprimer")}</button>
                </div>
            </div>`;
        });
        list.innerHTML = srvHtml;
        list.querySelectorAll(".btn-auto-connect").forEach((btn) => {
            const htmlBtn = btn as HTMLElement;
            htmlBtn.addEventListener("click", () => {
                if (htmlBtn.dataset.ip) setAutoConnect(htmlBtn.dataset.ip);
            });
        });
        list.querySelectorAll(".btn-remove-server").forEach((btn) => {
            const htmlBtn = btn as HTMLElement;
            htmlBtn.addEventListener("click", () => {
                if (htmlBtn.dataset.index) removeServer(parseInt(htmlBtn.dataset.index, 10));
            });
        });
        pingServers();
    };

    let _pingAbortController: AbortController | null = null;
    _pingServers = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst?.servers || inst.servers.length === 0) return;
        if (_pingAbortController) _pingAbortController.abort();
        const controller = new AbortController();
        _pingAbortController = controller;
        const signal = controller.signal;
        const instName = inst.name;
        const servers = [...inst.servers];

        const isOffline = store.globalSettings.offlineMode || !store.isTrulyOnline;
        if (isOffline) {
            for (let i = 0; i < servers.length; i++) {
                const statusDiv = document.getElementById(`srv-ping-${i}`);
                if (statusDiv) {
                    statusDiv.innerHTML = `<span class="u-s227">[x] ${t("msg_offline", "Hors-ligne")}</span>`;
                }
            }
            return;
        }

        const pingOne = async (ip: string, i: number) => {
            const statusDiv = document.getElementById(`srv-ping-${i}`);
            if (!statusDiv || signal.aborted) return;
            try {
                const res = await ipcInvoke("ping-server", ip);
                if (signal.aborted) return;
                if (store.selectedInstanceIdx === null) return;
                const currentInst = store.allInstances[store.selectedInstanceIdx];
                if (!currentInst || currentInst.name !== instName) return;
                const freshDiv = document.getElementById(`srv-ping-${i}`);
                if (!freshDiv) return;
                if (!res.success) throw new Error(res.error);
                const data = res.data;
                const safeInt = (v: unknown) => {
                    const n = Number(v);
                    return Number.isFinite(n) && n >= 0 ? Math.trunc(n) : 0;
                };
                const formatNum = (n: number) =>
                    n >= 1000 ? `${(n / 1000).toFixed(1).replace(".0", "")}k` : String(n);
                if (data.online) {
                    freshDiv.innerHTML = `<span class="u-s228">[+] ${et("msg_online", "En ligne")}</span> <span class="u-s215">- ${formatNum(safeInt(data.players?.online))}/${formatNum(safeInt(data.players?.max))}</span>`;
                } else {
                    freshDiv.innerHTML = `<span class="u-s227">[x] ${et("msg_offline", "Hors-ligne")}</span>`;
                }
            } catch (e: any) {
                if (signal.aborted || e.name === "AbortError") return;
                const freshDiv = document.getElementById(`srv-ping-${i}`);
                if (freshDiv) {
                    freshDiv.innerHTML = `<span class="u-s229">[x] ${et("msg_err_ping", "Erreur")}</span>`;
                }
            }
        };

        const timeoutMs = Math.max(8000, servers.length * 250 + 5000);
        const timeoutId = setTimeout(() => controller.abort(), timeoutMs);
        const pingPromises: Promise<void>[] = [];
        try {
            for (let i = 0; i < servers.length; i++) {
                if (signal.aborted) break;
                pingPromises.push(pingOne(servers[i], i));
                await new Promise((r) => setTimeout(r, 200));
            }
            await Promise.allSettled(pingPromises);
        } finally {
            clearTimeout(timeoutId);
        }
    };
}
