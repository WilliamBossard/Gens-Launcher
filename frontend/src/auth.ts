import { store } from "./store";
import { ipcSend, openExternalUrl, tauriInvoke, tauriListen, writeSecureJson } from "./tauri/client";

let isLoginSessionActive = false;
let _msDeviceVerificationUri = "";
let _msDeviceUserCode = "";
let _msDeviceFinalizeHintTimer: ReturnType<typeof setTimeout> | null = null;

function openMicrosoftDeviceModal(data: any): void {
    _msDeviceVerificationUri = data.verification_uri || data.verificationUri || "https://microsoft.com/link";
    _msDeviceUserCode = data.user_code || data.userCode || "";
    const helpEl = document.getElementById("ms-device-help");
    if (helpEl) {
        helpEl.textContent = t(
            "ms_device_help",
            "Copie le code ci-dessous, ouvre la page Microsoft, puis saisis le code quand le site le demande.",
        );
    }
    const codeEl = document.getElementById("ms-device-code-display");
    if (codeEl) codeEl.textContent = _msDeviceUserCode;
    const statusEl = document.getElementById("ms-device-status");
    if (statusEl) statusEl.textContent = t("ms_device_status_1", "En attente...");
    const footerEl = document.getElementById("ms-device-footer-note");
    if (footerEl) footerEl.textContent = t("ms_device_footer", "");
    const modal = document.getElementById("modal-ms-device");
    if (modal) modal.style.display = "flex";
    if (_msDeviceFinalizeHintTimer) clearTimeout(_msDeviceFinalizeHintTimer);
    _msDeviceFinalizeHintTimer = setTimeout(() => {
        const modalCheck = document.getElementById("modal-ms-device");
        const statusCheck = document.getElementById("ms-device-status");
        if (modalCheck && modalCheck.style.display === "flex" && statusCheck) {
            statusCheck.textContent = t("ms_device_status_2", "Finalisation...");
        }
    }, 7000);
}

export function closeMicrosoftDeviceModal(): void {
    const modal = document.getElementById("modal-ms-device");
    if (modal) modal.style.display = "none";
    if (_msDeviceFinalizeHintTimer) {
        clearTimeout(_msDeviceFinalizeHintTimer);
        _msDeviceFinalizeHintTimer = null;
    }
    _msDeviceVerificationUri = "";
    _msDeviceUserCode = "";
}

let _authSetupDone = false;

export function setupAuth(): void {
    if (_authSetupDone) return;
    _authSetupDone = true;
    tauriListen("microsoft-device-code", (data: any) => {
        if (!isLoginSessionActive && !window._msLoginSessionActive) return;
        openMicrosoftDeviceModal(data);
    });

    window.copyMsDeviceCode = async () => {
        const code = _msDeviceUserCode;
        if (!code) return;
        let success = false;
        if (window.copyToClipboard) {
            success = await window.copyToClipboard(code);
        } else {
            try {
                await tauriInvoke("cmd_write_clipboard", { text: code });
                success = true;
            } catch {
                success = false;
            }
        }
        if (success) {
            if (window.showToast) window.showToast(t("ms_device_copied", "Code copié dans le presse-papiers."), "success");
        } else if (window.showToast) {
            window.showToast(t("msg_err_sys", "Erreur : ") + "clipboard", "error");
        }
    };

    window.openMsDevicePage = () => {
        const uri = _msDeviceVerificationUri;
        const code = _msDeviceUserCode;
        if (uri && /^https?:\/\//i.test(uri)) openExternalUrl(uri);
        else if (code) openExternalUrl(`https://www.microsoft.com/link?otc=${encodeURIComponent(code)}`);
    };

    window.cancelMsDeviceLogin = () => {
        ipcSend("cancel-login-microsoft");
        closeMicrosoftDeviceModal();
    };

    window.loginMicrosoft = async () => {
        const btn = document.getElementById("btn-ms-login") as HTMLButtonElement | null;
        if (!btn) return;
        const originalText = btn.textContent;
        btn.textContent = t("msg_conn_ms", "Connexion...");
        btn.disabled = true;
        isLoginSessionActive = true;
        const msModal = document.getElementById("modal-ms-device");
        if (msModal) {
            const codeDisplay = document.getElementById("ms-device-code-display");
            if (codeDisplay) codeDisplay.innerHTML = `<span class="u-s214">${t("msg_ms_generating_code", "⏳ Génération du code...")}</span>`;
            const statusText = document.getElementById("ms-device-status");
            if (statusText) statusText.textContent = t("msg_conn_ms", "Connexion...");
            msModal.style.display = "flex";
        }
        try {
            const result = await tauriInvoke<any>("cmd_login_microsoft");
            if (result.success) {
                const existingIdx = store.allAccounts.findIndex((a) => a.uuid === result.auth.uuid);
                if (existingIdx !== -1) {
                    store.allAccounts[existingIdx].mclcAuth = result.auth;
                    store.allAccounts[existingIdx].name = result.auth.name;
                    store.selectedAccountIdx = existingIdx;
                } else {
                    store.allAccounts.push({
                        type: "microsoft",
                        name: result.auth.name,
                        uuid: result.auth.uuid,
                        mclcAuth: result.auth,
                    });
                    store.selectedAccountIdx = store.allAccounts.length - 1;
                }
                store.uiSelectedAccRow = store.selectedAccountIdx;
                await writeSecureJson(store.accountFile, {
                    list: store.allAccounts,
                    lastUsed: store.selectedAccountIdx,
                });
                if (window.renderAccountManager) window.renderAccountManager();
                if (window.updateAccountDropdown) window.updateAccountDropdown();
                if (window.closeAccountModal) window.closeAccountModal();
                if (window.showToast) window.showToast(t("msg_login_success", "Connexion réussie !"), "success");
                if (window.checkAchievement) window.checkAchievement("vip");
            } else if (result.cancelled) {
                if (window.showToast) window.showToast(t("ms_device_cancelled", "Connexion Microsoft annulée."), "info");
            } else {
                let errMsg = result.error || "";
                if (result.errorCode === "ERR_AUTH_RUNNING") {
                    errMsg = t("msg_err_auth_running", "Une connexion Microsoft est déjà en cours.");
                } else if (result.errorCode === "ERR_NO_MC_TOKEN") {
                    errMsg = t("msg_err_no_mc_token", "Jeton Minecraft introuvable. Vérifiez que le compte possède Minecraft Java.");
                } else if (result.errorCode === "ERR_NO_MC_PROFILE") {
                    errMsg = t("msg_err_no_mc_profile", "Aucun profil Minecraft trouvé sur ce compte. Lancez le launcher officiel au moins une fois.");
                }
                if (window.showToast) window.showToast(t("msg_err_ms", "Erreur Microsoft : ") + errMsg, "error");
            }
        } catch (e) {
            if (window.showToast) window.showToast(t("msg_err_sys", "Erreur système : ") + e, "error");
        } finally {
            isLoginSessionActive = false;
            closeMicrosoftDeviceModal();
            btn.textContent = originalText;
            btn.disabled = false;
        }
    };
}
