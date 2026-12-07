import { store } from "./store";
import { dialogUtils, getBootInfo, getFilePath } from "./tauri/client";
import { closeSkinModal, exportSkin, openSkinModal, previewLocalSkin, updateSkinVariantPreview, uploadSkinToMojang } from "./ui/AccountUI";

const $ = <T extends HTMLElement = HTMLElement>(id: string): T | null => document.getElementById(id) as T | null;

document.addEventListener("DOMContentLoaded", () => {
    const checkOffline = (e: Event | undefined = undefined): boolean => {
        if (store.globalSettings.offlineMode || !window.isTrulyOnline) {
            if (window.showToast) window.showToast(window.t("msg_err_offline", "Cette fonctionnalité nécessite une connexion internet."), "error");
            if (e) {
                e.preventDefault();
                e.stopPropagation();
            }
            return true;
        }
        return false;
    };
    window.checkOffline = checkOffline;
    $("btn-save-first-launch")?.addEventListener("click", () => window.saveFirstLaunch());
    $("btn-close-updates-modal")?.addEventListener("click", () => {
        window.closeModal("modal-updates");
    });
    $("btn-ms-login")?.addEventListener("click", (e) => {
        if (!checkOffline(e)) window.loginMicrosoft();
    });
    $("btn-toggle-offline")?.addEventListener("click", () => window.toggleOfflineInput());
    $("btn-save-offline")?.addEventListener("click", () => window.saveOfflineAccount());
    $("btn-use-acc")?.addEventListener("click", () => window.useSelectedRow());
    $("btn-skin-acc")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        openSkinModal();
    });
    $("btn-del-acc")?.addEventListener("click", () => window.deleteSelectedRow());
    $("btn-close-account-modal")?.addEventListener("click", () => window.closeAccountModal());
    $("btn-open-instance-modal")?.addEventListener("click", () => window.openInstanceModal());
    $("btn-toolbar-builder")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        window.openBuilderModal();
    });
    $("btn-import-upload")?.addEventListener("click", async () => {
        if (typeof dialogUtils.openFile === "function") {
            try {
                const selectedPath = await dialogUtils.openFile({
                    title: window.t ? window.t("toolbar_import", "Importer un Modpack") : "Importer un Modpack",
                    filters: [{ name: "Modpacks (.zip, .mrpack)", extensions: ["zip", "mrpack"] }],
                });
                if (selectedPath && window.handleImport) {
                    await window.handleImport({ files: [selectedPath], value: "" } as any);
                }
                return;
            } catch (_) {
                /* fallback to HTML file input */
            }
        }
        $("import-upload")?.click();
    });
    $("import-upload")?.addEventListener("change", (e: any) => {
        if (window.handleImport) window.handleImport(e.target);
    });
    $("btn-toolbar-catalog")?.addEventListener("click", (e) => {
        if (!checkOffline(e)) window.openCatalogModal();
    });
    $("btn-open-global-settings")?.addEventListener("click", () => window.openGlobalSettings());
    $("btn-show-console")?.addEventListener("click", () => {
        const cc = $("console-container");
        if (cc) cc.style.display = "block";
    });
    $("btn-open-stats")?.addEventListener("click", () => window.openStatsModal());
    $("btn-open-account-modal")?.addEventListener("click", () => window.openAccountModal());
    $("btn-copy-logs")?.addEventListener("click", () => window.copyLogs());
    $("btn-hide-console")?.addEventListener("click", () => {
        const cc = $("console-container");
        if (cc) cc.style.display = "none";
    });
    $("btn-edit")?.addEventListener("click", () => window.openEditModal("tab-general"));
    $("btn-mods")?.addEventListener("click", () => window.openEditModal("tab-mods"));
    $("btn-saves")?.addEventListener("click", () => window.openWorldsModal());
    $("btn-screens")?.addEventListener("click", () => window.openGalleryModal());
    $("btn-folder")?.addEventListener("click", () => window.openDir(""));
    $("btn-delete")?.addEventListener("click", () => window.deleteInstance());
    $("btn-copy")?.addEventListener("click", () => window.copyInstance());
    $("btn-export")?.addEventListener("click", () => window.exportInstance());
    $("btn-clean-cache")?.addEventListener("click", () => window.cleanCache());
    $("btn-close-stats")?.addEventListener("click", () => window.closeStatsModal());
    $("btn-close-import-mc")?.addEventListener("click", () => {
        window.closeModal("modal-import-mc");
    });
    $("btn-open-import-mc")?.addEventListener("click", () => window.openImportMCWorldsModal());
    $("btn-open-dir-root")?.addEventListener("click", () => window.openDir(""));
    $("btn-open-dir-saves")?.addEventListener("click", () => window.openDir("saves"));
    $("btn-open-dir-backups")?.addEventListener("click", () => window.openDir("backups"));
    $("btn-close-worlds")?.addEventListener("click", () => window.closeWorldsModal());
    $("btn-close-restore")?.addEventListener("click", () => {
        window.closeModal("modal-restore");
    });
    $("btn-open-dir-root-gallery")?.addEventListener("click", () => window.openDir(""));
    $("btn-open-dir-screenshots")?.addEventListener("click", () => window.openDir("screenshots"));
    $("btn-close-gallery")?.addEventListener("click", () => window.closeGalleryModal());
    $("btn-search-catalog")?.addEventListener("click", () => window.searchGlobalCatalog());
    $("btn-close-catalog")?.addEventListener("click", () => window.closeCatalogModal());
    $("btn-close-instance-modal")?.addEventListener("click", () => window.closeInstanceModal());
    $("btn-save-instance")?.addEventListener("click", () => window.saveInstance());
    $("tab-btn-glob-gen")?.addEventListener("click", () => window.switchTabGlob("tab-glob-gen"));
    $("tab-btn-glob-app")?.addEventListener("click", () => window.switchTabGlob("tab-glob-app"));
    $("tab-btn-glob-updates")?.addEventListener("click", () => window.switchTabGlob("tab-glob-updates"));
    $("tab-btn-glob-java")?.addEventListener("click", () => window.switchTabGlob("tab-glob-java"));
    $("tab-btn-glob-horizon")?.addEventListener("click", () => window.switchTabGlob("tab-glob-horizon"));
    $("btn-reconnect-discord")?.addEventListener("click", () => window.reconnectDiscord());
    $("btn-scan-java")?.addEventListener("click", () => window.scanJavaVersions());
    const openNativeFile = async (
        opts: any,
        fallbackClick: () => void,
        onPicked: (p: string) => void | Promise<void>,
    ): Promise<void> => {
        if (typeof dialogUtils.openFile === "function") {
            try {
                const selectedPath = await dialogUtils.openFile(opts);
                if (selectedPath) await onPicked(selectedPath);
                return;
            } catch (_) {
                /* fallback to HTML file input */
            }
        }
        fallbackClick();
    };
    const javaDialogOpts = () => ({
        title: window.t ? window.t("lbl_select_java", "Sélectionner l'exécutable Java") : "Sélectionner Java",
        filters: getBootInfo().platform === "win32" ? [{ name: "Java (java.exe, javaw.exe)", extensions: ["exe"] }] : undefined,
    });
    const imageDialogOpts = () => ({
        title: window.t ? window.t("lbl_select_image", "Sélectionner une image") : "Sélectionner une image",
        filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"] }],
    });

    $("btn-custom-java-browse")?.addEventListener("click", () => {
        openNativeFile(javaDialogOpts(), () => $("custom-java-file")?.click(), (p) => window.addCustomJava({ files: [p], value: "" }, "global-java"));
    });
    $("btn-save-default-options")?.addEventListener("click", () => window.saveDefaultOptions());
    $("btn-save-default-servers")?.addEventListener("click", () => window.saveDefaultServers());
    $("btn-bg-upload")?.addEventListener("click", () => {
        openNativeFile(imageDialogOpts(), () => $("bg-upload")?.click(), (p) => {
            const target = $("global-bg-path") as HTMLInputElement | null;
            if (target) target.value = p;
        });
    });
    $("btn-clear-bg")?.addEventListener("click", () => {
        ($("global-bg-path") as HTMLInputElement).value = "";
    });
    $("btn-start-update")?.addEventListener("click", () => window.startLauncherUpdate());
    $("btn-check-launcher")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        window.checkLauncherUpdates();
    });
    $("btn-export-diagnostic")?.addEventListener("click", () => window.exportDiagnosticReport?.());
    $("btn-close-global-settings")?.addEventListener("click", () => window.closeGlobalSettings());
    $("btn-save-global-settings")?.addEventListener("click", () => window.saveGlobalSettings());
    $("tab-btn-general")?.addEventListener("click", () => window.switchTab("tab-general"));
    $("tab-btn-mods")?.addEventListener("click", () => window.switchTab("tab-mods"));
    $("tab-btn-shaders")?.addEventListener("click", () => window.switchTab("tab-shaders"));
    $("tab-btn-resourcepacks")?.addEventListener("click", () => window.switchTab("tab-resourcepacks"));
    $("tab-btn-servers")?.addEventListener("click", () => window.switchTab("tab-servers"));
    $("tab-btn-backups")?.addEventListener("click", () => window.switchTab("tab-backups"));
    $("tab-btn-java")?.addEventListener("click", () => window.switchTab("tab-java"));
    $("tab-btn-notes")?.addEventListener("click", () => window.switchTab("tab-notes"));
    $("btn-edit-icon-upload")?.addEventListener("click", () => {
        openNativeFile(imageDialogOpts(), () => $("edit-icon-upload")?.click(), (p) => window.previewInstanceIcon({ files: [p], value: "" }));
    });
    $("btn-open-icon-gallery")?.addEventListener("click", () => window.openIconGallery());
    $("btn-force-inject-options")?.addEventListener("click", () => window.forceInjectOptions());
    $("btn-check-mod-updates")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        window.checkModUpdates();
    });
    $("btn-open-dir-mods")?.addEventListener("click", () => window.openDir("mods"));
    $("btn-open-catalog-mods")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        window.closeEditModal();
        ($("catalog-type") as HTMLSelectElement).value = "mod";
        window.openCatalogModal();
    });
    $("btn-open-dir-shaderpacks")?.addEventListener("click", () => window.openDir("shaderpacks"));
    $("btn-open-catalog-shaders")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        window.closeEditModal();
        ($("catalog-type") as HTMLSelectElement).value = "shader";
        window.openCatalogModal();
    });
    $("btn-open-dir-resourcepacks")?.addEventListener("click", () => window.openDir("resourcepacks"));
    $("btn-open-catalog-resourcepacks")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        window.closeEditModal();
        ($("catalog-type") as HTMLSelectElement).value = "resourcepack";
        window.openCatalogModal();
    });
    $("btn-add-server")?.addEventListener("click", () => window.addServer());
    $("btn-open-dir-backups-edit")?.addEventListener("click", () => window.openDir("backups"));
    $("btn-scan-java-edit")?.addEventListener("click", () => window.scanJavaVersions());
    $("btn-custom-edit-java-browse")?.addEventListener("click", () => {
        openNativeFile(javaDialogOpts(), () => $("custom-edit-java-file")?.click(), (p) => window.addCustomJava({ files: [p], value: "" }, "edit-javapath"));
    });
    $("btn-close-edit-modal")?.addEventListener("click", () => window.closeEditModal());
    $("btn-save-edit")?.addEventListener("click", () => window.saveEdit());
    $("ms-device-btn-copy")?.addEventListener("click", () => window.copyMsDeviceCode());
    $("ms-device-btn-open")?.addEventListener("click", () => window.openMsDevicePage());
    $("ms-device-btn-cancel")?.addEventListener("click", () => window.cancelMsDeviceLogin());
    $("btn-upload-skin")?.addEventListener("click", () => $("skin-upload")?.click());
    $("btn-export-skin")?.addEventListener("click", () => exportSkin());
    $("btn-skin-mojang-upload")?.addEventListener("click", () => $("skin-mojang-input")?.click());
    $("btn-close-skin-modal")?.addEventListener("click", () => closeSkinModal());
    $("btn-export-zip-light")?.addEventListener("click", () => window.doExport("zip_light"));
    $("btn-export-zip-full")?.addEventListener("click", () => window.doExport("zip_full"));
    $("btn-close-export-modal")?.addEventListener("click", () => {
        window.closeModal("modal-export");
    });
    $("btn-copy-crash-log")?.addEventListener("click", () => window.copyCrashLog());
    $("btn-close-crash-modal")?.addEventListener("click", () => {
        window.closeModal("modal-crash");
    });
    $("btn-close-icon-gallery")?.addEventListener("click", () => {
        window.closeModal("modal-icon-gallery");
    });
    $("btn-build-modpack")?.addEventListener("click", () => window.buildModpack());
    $("btn-close-builder-modal")?.addEventListener("click", () => window.closeBuilderModal());
    $("ctx-launch")?.addEventListener("click", () => {
        if (window.ctxLaunch) window.ctxLaunch();
    });
    $("ctx-cloud-import")?.addEventListener("click", () => window.ctxSyncCloud());
    $("ctx-cloud-upload")?.addEventListener("click", () => window.ctxUploadCloud());
    $("ctx-folder")?.addEventListener("click", () => window.ctxFolder());
    $("ctx-edit")?.addEventListener("click", () => window.ctxEdit());
    $("ctx-create-shortcut")?.addEventListener("click", () => window.ctxShortcut());
    $("ctx-delete-shortcut")?.addEventListener("click", () => window.ctxDeleteShortcut());
    $("ctx-delete")?.addEventListener("click", () => window.ctxDelete());
    $("ctx-cloud-restore-item")?.addEventListener("click", () => window.ctxRestoreCloud());
    $("ctx-cloud-sync-item")?.addEventListener("click", () => window.ctxSyncCloudFromMenu());
    $("ctx-cloud-upload-item")?.addEventListener("click", () => window.ctxUploadCloudFromMenu());
    $("ctx-delete-cloud-only")?.addEventListener("click", () => window.ctxDeleteCloudOnly());
    $("auto-crash-banner")?.addEventListener("click", () => window.openLastCrashReport());
    $("auto-cancel-btn")?.addEventListener("click", () => window.cancelAutoLaunch());
    $("account-dropdown")?.addEventListener("change", () => window.changeAccount());
    $("search-bar")?.addEventListener("input", () => window.scheduleSearch());
    $("sort-dropdown")?.addEventListener("change", () => window.renderUI());
    $("check-beta")?.addEventListener("change", (e: any) => window.updateVersionList(e.target.checked));
    $("new-version")?.addEventListener("change", () => window.updateLoaderVersions());
    $("new-loader")?.addEventListener("change", () => window.updateLoaderVersions());
    $("new-ram-input")?.addEventListener("input", (e: any) => {
        const s = $("new-ram-slider") as HTMLInputElement | null;
        if (s) s.value = e.target.value;
    });
    $("new-ram-slider")?.addEventListener("input", (e: any) => {
        const i = $("new-ram-input") as HTMLInputElement | null;
        if (i) i.value = e.target.value;
    });
    $("global-lang")?.addEventListener("change", (e: any) => window.changeLanguage(e.target.value));
    $("global-ram-input")?.addEventListener("input", (e: any) => {
        const s = $("global-ram-slider") as HTMLInputElement | null;
        if (s) s.value = e.target.value;
    });
    $("global-ram-slider")?.addEventListener("input", (e: any) => {
        const i = $("global-ram-input") as HTMLInputElement | null;
        if (i) i.value = e.target.value;
    });
    $("custom-java-file")?.addEventListener("change", (e: any) => window.addCustomJava(e.target, "global-java"));
    $("bg-upload")?.addEventListener("change", (e: any) => {
        const p = $("global-bg-path") as HTMLInputElement | null;
        if (p && e.target.files[0]) p.value = getFilePath(e.target.files[0]);
    });
    $("edit-mc-version")?.addEventListener("change", () => window.updateEditLoaderVersions());
    $("edit-show-snapshots")?.addEventListener("change", () => window.toggleEditSnapshots());
    $("edit-loader-type")?.addEventListener("change", () => window.updateEditLoaderVersions());
    $("edit-ram-input")?.addEventListener("input", (e: any) => {
        const s = $("edit-ram-slider") as HTMLInputElement | null;
        if (s) s.value = e.target.value;
    });
    $("edit-ram-slider")?.addEventListener("input", (e: any) => {
        const i = $("edit-ram-input") as HTMLInputElement | null;
        if (i) i.value = e.target.value;
    });
    $("local-mod-search")?.addEventListener("input", () => window.filterLocalMods());
    $("custom-edit-java-file")?.addEventListener("change", (e: any) => window.addCustomJava(e.target, "edit-javapath"));
    $("edit-jvm-profile")?.addEventListener("change", () => window.updateJvmDesc());
    $("skin-upload")?.addEventListener("change", (e: any) => previewLocalSkin(e.target));
    $("edit-icon-upload")?.addEventListener("change", (e: any) => window.previewInstanceIcon(e.target));
    $("skin-variant-select")?.addEventListener("change", (e: any) => updateSkinVariantPreview(e.target));
    $("skin-mojang-input")?.addEventListener("change", (e: any) => uploadSkinToMojang(e.target));
    $("builder-version")?.addEventListener("change", () => window.searchBuilderMods());
    $("builder-loader")?.addEventListener("change", () => window.searchBuilderMods());
    $("builder-type")?.addEventListener("change", () => window.searchBuilderMods());
    $("builder-source")?.addEventListener("change", () => window.searchBuilderMods());
    $("builder-search")?.addEventListener("input", () => window.scheduleBuilderSearch());
    $("acc-name")?.addEventListener("keydown", (e: KeyboardEvent) => {
        if (e.key === "Enter") window.saveOfflineAccount();
    });
    $("catalog-search")?.addEventListener("keydown", (e: KeyboardEvent) => {
        if (e.key === "Enter") window.searchGlobalCatalog();
    });
    ["catalog-source", "catalog-type", "catalog-loader", "catalog-version"].forEach((id) => {
        $(id)?.addEventListener("change", () => {
            if (typeof window.searchGlobalCatalog === "function") window.searchGlobalCatalog();
        });
    });
    $("new-server-ip")?.addEventListener("keydown", (e: KeyboardEvent) => {
        if (e.key === "Enter") window.addServer();
    });
    document.querySelectorAll(".export-card").forEach((el) => {
        const card = el as HTMLElement;
        card.addEventListener("mouseenter", () => {
            card.style.borderColor = "var(--accent)";
        });
        card.addEventListener("mouseleave", () => {
            card.style.borderColor = "var(--border)";
        });
    });
});
