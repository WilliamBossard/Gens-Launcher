import { dialogUtils, getBootInfo, getFilePath } from "./tauri/client";
import { changeAccount, closeAccountModal, closeSkinModal, deleteSelectedRow, exportSkin, openAccountModal, openSkinModal, previewLocalSkin, saveOfflineAccount, toggleOfflineInput, updateSkinVariantPreview, uploadSkinToMojang, useSelectedRow } from "./ui/AccountUI";
import { checkOffline, copyLogs, reconnectDiscord, t } from "./utils";
import { changeLanguage, saveFirstLaunch } from "./lang";
import { cleanCache, closeStatsModal, openStatsModal } from "./stats";
import { cancelMsDeviceLogin, copyMsDeviceCode, loginMicrosoft, openMsDevicePage } from "./auth";
import { closeModal } from "./uiCore";
import { copyCrashLog } from "./ui/console";
import { ctxDeleteCloudOnly, ctxRestoreCloud, ctxSyncCloud, ctxSyncCloudFromMenu, ctxUploadCloud, ctxUploadCloudFromMenu } from "./ui/cloudActions";
import { closeEditModal, closeInstanceModal, copyInstance, ctxDelete, ctxDeleteShortcut, ctxEdit, ctxFolder, ctxLaunch, ctxShortcut, deleteInstance, forceInjectOptions, openDir, openEditModal, openIconGallery, openInstanceModal, previewInstanceIcon, renderUI, saveEdit, saveInstance, scheduleSearch, switchTab, toggleEditSnapshots, updateEditLoaderVersions, updateJvmDesc, updateLoaderVersions, updateVersionList } from "./ui/InstancesUI";
import { buildModpack, closeBuilderModal, closeCatalogModal, openBuilderModal, openCatalogModal, scheduleBuilderSearch, searchBuilderMods, searchGlobalCatalog } from "./ui/ModsUI";
import { addCustomJava, checkLauncherUpdates, closeGlobalSettings, exportDiagnosticReport, openGlobalSettings, saveDefaultOptions, saveDefaultServers, saveGlobalSettings, scanJavaVersions, startLauncherUpdate, switchTabGlob } from "./ui/SettingsUI";
import { cancelAutoLaunch, openLastCrashReport } from "./launch/launchUI";
import { handleImport } from "./archives";
import { doExport, exportInstance } from "./archives/export";
import { closeGalleryModal, openGalleryModal } from "./local/gallery";
import { checkModUpdates } from "./local/installers";
import { filterLocalMods } from "./local/mods";
import { addServer } from "./local/servers";
import { closeWorldsModal, openImportMCWorldsModal, openWorldsModal } from "./local/worlds";

const $ = <T extends HTMLElement = HTMLElement>(id: string): T | null => document.getElementById(id) as T | null;

document.addEventListener("DOMContentLoaded", () => {
    $("btn-save-first-launch")?.addEventListener("click", () => saveFirstLaunch());
    $("btn-close-updates-modal")?.addEventListener("click", () => {
        closeModal("modal-updates");
    });
    $("btn-ms-login")?.addEventListener("click", (e) => {
        if (!checkOffline(e)) loginMicrosoft();
    });
    $("btn-toggle-offline")?.addEventListener("click", () => toggleOfflineInput());
    $("btn-save-offline")?.addEventListener("click", () => saveOfflineAccount());
    $("btn-use-acc")?.addEventListener("click", () => useSelectedRow());
    $("btn-skin-acc")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        openSkinModal();
    });
    $("btn-del-acc")?.addEventListener("click", () => deleteSelectedRow());
    $("btn-close-account-modal")?.addEventListener("click", () => closeAccountModal());
    $("btn-open-instance-modal")?.addEventListener("click", () => openInstanceModal());
    $("btn-toolbar-builder")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        openBuilderModal();
    });
    $("btn-import-upload")?.addEventListener("click", async () => {
        if (typeof dialogUtils.openFile === "function") {
            try {
                const selectedPath = await dialogUtils.openFile({
                    title: t ? t("toolbar_import", "Importer un Modpack") : "Importer un Modpack",
                    filters: [{ name: "Modpacks (.zip, .mrpack)", extensions: ["zip", "mrpack"] }],
                });
                if (selectedPath && handleImport) {
                    await handleImport({ files: [selectedPath], value: "" } as any);
                }
                return;
            } catch (_) {
                /* fallback to HTML file input */
            }
        }
        $("import-upload")?.click();
    });
    $("import-upload")?.addEventListener("change", (e: any) => {
        handleImport(e.target);
    });
    $("btn-toolbar-catalog")?.addEventListener("click", (e) => {
        if (!checkOffline(e)) openCatalogModal();
    });
    $("btn-open-global-settings")?.addEventListener("click", () => openGlobalSettings());
    $("btn-show-console")?.addEventListener("click", () => {
        const cc = $("console-container");
        if (cc) cc.style.display = "block";
    });
    $("btn-open-stats")?.addEventListener("click", () => openStatsModal());
    $("btn-open-account-modal")?.addEventListener("click", () => openAccountModal());
    $("btn-copy-logs")?.addEventListener("click", () => copyLogs());
    $("btn-hide-console")?.addEventListener("click", () => {
        const cc = $("console-container");
        if (cc) cc.style.display = "none";
    });
    $("btn-edit")?.addEventListener("click", () => openEditModal("tab-general"));
    $("btn-mods")?.addEventListener("click", () => openEditModal("tab-mods"));
    $("btn-saves")?.addEventListener("click", () => openWorldsModal());
    $("btn-screens")?.addEventListener("click", () => openGalleryModal());
    $("btn-folder")?.addEventListener("click", () => openDir(""));
    $("btn-delete")?.addEventListener("click", () => deleteInstance());
    $("btn-copy")?.addEventListener("click", () => copyInstance());
    $("btn-export")?.addEventListener("click", () => exportInstance());
    $("btn-clean-cache")?.addEventListener("click", () => cleanCache());
    $("btn-close-stats")?.addEventListener("click", () => closeStatsModal());
    $("btn-close-import-mc")?.addEventListener("click", () => {
        closeModal("modal-import-mc");
    });
    $("btn-open-import-mc")?.addEventListener("click", () => openImportMCWorldsModal());
    $("btn-open-dir-root")?.addEventListener("click", () => openDir(""));
    $("btn-open-dir-saves")?.addEventListener("click", () => openDir("saves"));
    $("btn-open-dir-backups")?.addEventListener("click", () => openDir("backups"));
    $("btn-close-worlds")?.addEventListener("click", () => closeWorldsModal());
    $("btn-close-restore")?.addEventListener("click", () => {
        closeModal("modal-restore");
    });
    $("btn-open-dir-root-gallery")?.addEventListener("click", () => openDir(""));
    $("btn-open-dir-screenshots")?.addEventListener("click", () => openDir("screenshots"));
    $("btn-close-gallery")?.addEventListener("click", () => closeGalleryModal());
    $("btn-search-catalog")?.addEventListener("click", () => searchGlobalCatalog());
    $("btn-close-catalog")?.addEventListener("click", () => closeCatalogModal());
    $("btn-close-instance-modal")?.addEventListener("click", () => closeInstanceModal());
    $("btn-save-instance")?.addEventListener("click", () => saveInstance());
    $("tab-btn-glob-gen")?.addEventListener("click", () => switchTabGlob("tab-glob-gen"));
    $("tab-btn-glob-app")?.addEventListener("click", () => switchTabGlob("tab-glob-app"));
    $("tab-btn-glob-updates")?.addEventListener("click", () => switchTabGlob("tab-glob-updates"));
    $("tab-btn-glob-java")?.addEventListener("click", () => switchTabGlob("tab-glob-java"));
    $("tab-btn-glob-horizon")?.addEventListener("click", () => switchTabGlob("tab-glob-horizon"));
    $("btn-reconnect-discord")?.addEventListener("click", () => reconnectDiscord());
    $("btn-scan-java")?.addEventListener("click", () => scanJavaVersions());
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
        title: t ? t("lbl_select_java", "Sélectionner l'exécutable Java") : "Sélectionner Java",
        filters: getBootInfo().platform === "win32" ? [{ name: "Java (java.exe, javaw.exe)", extensions: ["exe"] }] : undefined,
    });
    const imageDialogOpts = () => ({
        title: t ? t("lbl_select_image", "Sélectionner une image") : "Sélectionner une image",
        filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg", "webp", "gif", "bmp"] }],
    });

    $("btn-custom-java-browse")?.addEventListener("click", () => {
        openNativeFile(javaDialogOpts(), () => $("custom-java-file")?.click(), (p) => addCustomJava({ files: [p], value: "" }, "global-java"));
    });
    $("btn-save-default-options")?.addEventListener("click", () => saveDefaultOptions());
    $("btn-save-default-servers")?.addEventListener("click", () => saveDefaultServers());
    $("btn-bg-upload")?.addEventListener("click", () => {
        openNativeFile(imageDialogOpts(), () => $("bg-upload")?.click(), (p) => {
            const target = $("global-bg-path") as HTMLInputElement | null;
            if (target) target.value = p;
        });
    });
    $("btn-clear-bg")?.addEventListener("click", () => {
        ($("global-bg-path") as HTMLInputElement).value = "";
    });
    $("btn-start-update")?.addEventListener("click", () => startLauncherUpdate());
    $("btn-check-launcher")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        checkLauncherUpdates();
    });
    $("btn-export-diagnostic")?.addEventListener("click", () => exportDiagnosticReport());
    $("btn-close-global-settings")?.addEventListener("click", () => closeGlobalSettings());
    $("btn-save-global-settings")?.addEventListener("click", () => saveGlobalSettings());
    $("tab-btn-general")?.addEventListener("click", () => switchTab("tab-general"));
    $("tab-btn-mods")?.addEventListener("click", () => switchTab("tab-mods"));
    $("tab-btn-shaders")?.addEventListener("click", () => switchTab("tab-shaders"));
    $("tab-btn-resourcepacks")?.addEventListener("click", () => switchTab("tab-resourcepacks"));
    $("tab-btn-servers")?.addEventListener("click", () => switchTab("tab-servers"));
    $("tab-btn-backups")?.addEventListener("click", () => switchTab("tab-backups"));
    $("tab-btn-java")?.addEventListener("click", () => switchTab("tab-java"));
    $("tab-btn-logs")?.addEventListener("click", () => switchTab("tab-logs"));
    $("tab-btn-notes")?.addEventListener("click", () => switchTab("tab-notes"));
    document.querySelectorAll(".settings-tab").forEach((tabEl) => {
        tabEl.addEventListener("keydown", (e: Event) => {
            const ke = e as KeyboardEvent;
            if (ke.key === "Enter" || ke.key === " ") {
                ke.preventDefault();
                (tabEl as HTMLElement).click();
            }
        });
    });
    $("btn-edit-icon-upload")?.addEventListener("click", () => {
        openNativeFile(imageDialogOpts(), () => $("edit-icon-upload")?.click(), (p) => previewInstanceIcon({ files: [p], value: "" }));
    });
    $("btn-open-icon-gallery")?.addEventListener("click", () => openIconGallery());
    $("btn-force-inject-options")?.addEventListener("click", () => forceInjectOptions());
    $("btn-check-mod-updates")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        checkModUpdates();
    });
    $("btn-open-dir-mods")?.addEventListener("click", () => openDir("mods"));
    $("btn-open-catalog-mods")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        closeEditModal();
        ($("catalog-type") as HTMLSelectElement).value = "mod";
        openCatalogModal();
    });
    $("btn-open-dir-shaderpacks")?.addEventListener("click", () => openDir("shaderpacks"));
    $("btn-open-catalog-shaders")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        closeEditModal();
        ($("catalog-type") as HTMLSelectElement).value = "shader";
        openCatalogModal();
    });
    $("btn-open-dir-resourcepacks")?.addEventListener("click", () => openDir("resourcepacks"));
    $("btn-open-catalog-resourcepacks")?.addEventListener("click", (e) => {
        if (checkOffline(e)) return;
        closeEditModal();
        ($("catalog-type") as HTMLSelectElement).value = "resourcepack";
        openCatalogModal();
    });
    $("btn-add-server")?.addEventListener("click", () => addServer());
    $("btn-open-dir-backups-edit")?.addEventListener("click", () => openDir("backups"));
    $("btn-scan-java-edit")?.addEventListener("click", () => scanJavaVersions());
    $("btn-custom-edit-java-browse")?.addEventListener("click", () => {
        openNativeFile(javaDialogOpts(), () => $("custom-edit-java-file")?.click(), (p) => addCustomJava({ files: [p], value: "" }, "edit-javapath"));
    });
    $("btn-close-edit-modal")?.addEventListener("click", () => closeEditModal());
    $("btn-save-edit")?.addEventListener("click", () => saveEdit());
    $("ms-device-btn-copy")?.addEventListener("click", () => copyMsDeviceCode());
    $("ms-device-btn-open")?.addEventListener("click", () => openMsDevicePage());
    $("ms-device-btn-cancel")?.addEventListener("click", () => cancelMsDeviceLogin());
    $("btn-upload-skin")?.addEventListener("click", () => $("skin-upload")?.click());
    $("btn-export-skin")?.addEventListener("click", () => exportSkin());
    $("btn-skin-mojang-upload")?.addEventListener("click", () => $("skin-mojang-input")?.click());
    $("btn-close-skin-modal")?.addEventListener("click", () => closeSkinModal());
    $("btn-export-zip-light")?.addEventListener("click", () => doExport("zip_light"));
    $("btn-export-zip-full")?.addEventListener("click", () => doExport("zip_full"));
    $("btn-export-mrpack")?.addEventListener("click", () => doExport("mrpack"));
    $("btn-close-export-modal")?.addEventListener("click", () => {
        closeModal("modal-export");
    });
    $("btn-copy-crash-log")?.addEventListener("click", () => copyCrashLog());
    $("btn-close-crash-modal")?.addEventListener("click", () => {
        closeModal("modal-crash");
    });
    $("btn-close-icon-gallery")?.addEventListener("click", () => {
        closeModal("modal-icon-gallery");
    });
    $("btn-build-modpack")?.addEventListener("click", () => buildModpack());
    $("btn-close-builder-modal")?.addEventListener("click", () => closeBuilderModal());
    $("ctx-launch")?.addEventListener("click", () => {
        ctxLaunch();
    });
    $("ctx-cloud-import")?.addEventListener("click", () => ctxSyncCloud());
    $("ctx-cloud-upload")?.addEventListener("click", () => ctxUploadCloud());
    $("ctx-folder")?.addEventListener("click", () => ctxFolder());
    $("ctx-edit")?.addEventListener("click", () => ctxEdit());
    $("ctx-copy")?.addEventListener("click", () => copyInstance());
    $("ctx-create-shortcut")?.addEventListener("click", () => ctxShortcut());
    $("ctx-delete-shortcut")?.addEventListener("click", () => ctxDeleteShortcut());
    $("ctx-delete")?.addEventListener("click", () => ctxDelete());
    $("ctx-cloud-restore-item")?.addEventListener("click", () => ctxRestoreCloud());
    $("ctx-cloud-sync-item")?.addEventListener("click", () => ctxSyncCloudFromMenu());
    $("ctx-cloud-upload-item")?.addEventListener("click", () => ctxUploadCloudFromMenu());
    $("ctx-delete-cloud-only")?.addEventListener("click", () => ctxDeleteCloudOnly());
    $("auto-crash-banner")?.addEventListener("click", () => openLastCrashReport());
    $("auto-cancel-btn")?.addEventListener("click", () => cancelAutoLaunch());
    $("account-dropdown")?.addEventListener("change", () => changeAccount());
    $("search-bar")?.addEventListener("input", () => scheduleSearch());
    $("sort-dropdown")?.addEventListener("change", () => renderUI());
    $("check-beta")?.addEventListener("change", (e: any) => updateVersionList(e.target.checked));
    $("new-version")?.addEventListener("change", () => updateLoaderVersions());
    $("new-loader")?.addEventListener("change", () => updateLoaderVersions());
    $("new-ram-input")?.addEventListener("input", (e: any) => {
        const s = $("new-ram-slider") as HTMLInputElement | null;
        if (s) s.value = e.target.value;
    });
    $("new-ram-slider")?.addEventListener("input", (e: any) => {
        const i = $("new-ram-input") as HTMLInputElement | null;
        if (i) i.value = e.target.value;
    });
    $("global-lang")?.addEventListener("change", (e: any) => changeLanguage(e.target.value));
    $("global-ram-input")?.addEventListener("input", (e: any) => {
        const s = $("global-ram-slider") as HTMLInputElement | null;
        if (s) s.value = e.target.value;
    });
    $("global-ram-slider")?.addEventListener("input", (e: any) => {
        const i = $("global-ram-input") as HTMLInputElement | null;
        if (i) i.value = e.target.value;
    });
    $("custom-java-file")?.addEventListener("change", (e: any) => addCustomJava(e.target, "global-java"));
    $("bg-upload")?.addEventListener("change", (e: any) => {
        const p = $("global-bg-path") as HTMLInputElement | null;
        if (p && e.target.files[0]) p.value = getFilePath(e.target.files[0]);
    });
    $("edit-mc-version")?.addEventListener("change", () => updateEditLoaderVersions());
    $("edit-show-snapshots")?.addEventListener("change", () => toggleEditSnapshots());
    $("edit-loader-type")?.addEventListener("change", () => updateEditLoaderVersions());
    $("edit-ram-input")?.addEventListener("input", (e: any) => {
        const s = $("edit-ram-slider") as HTMLInputElement | null;
        if (s) s.value = e.target.value;
    });
    $("edit-ram-slider")?.addEventListener("input", (e: any) => {
        const i = $("edit-ram-input") as HTMLInputElement | null;
        if (i) i.value = e.target.value;
    });
    $("local-mod-search")?.addEventListener("input", () => filterLocalMods());
    $("custom-edit-java-file")?.addEventListener("change", (e: any) => addCustomJava(e.target, "edit-javapath"));
    $("edit-jvm-profile")?.addEventListener("change", () => updateJvmDesc());
    $("skin-upload")?.addEventListener("change", (e: any) => previewLocalSkin(e.target));
    $("edit-icon-upload")?.addEventListener("change", (e: any) => previewInstanceIcon(e.target));
    $("skin-variant-select")?.addEventListener("change", (e: any) => updateSkinVariantPreview(e.target));
    $("skin-mojang-input")?.addEventListener("change", (e: any) => uploadSkinToMojang(e.target));
    $("builder-version")?.addEventListener("change", () => searchBuilderMods());
    $("builder-loader")?.addEventListener("change", () => searchBuilderMods());
    $("builder-type")?.addEventListener("change", () => searchBuilderMods());
    $("builder-source")?.addEventListener("change", () => searchBuilderMods());
    $("builder-search")?.addEventListener("input", () => scheduleBuilderSearch());
    $("acc-name")?.addEventListener("keydown", (e: KeyboardEvent) => {
        if (e.key === "Enter") saveOfflineAccount();
    });
    $("catalog-search")?.addEventListener("keydown", (e: KeyboardEvent) => {
        if (e.key === "Enter") searchGlobalCatalog();
    });
    ["catalog-source", "catalog-type", "catalog-loader", "catalog-version"].forEach((id) => {
        $(id)?.addEventListener("change", () => {
            searchGlobalCatalog();
        });
    });
    $("new-server-ip")?.addEventListener("keydown", (e: KeyboardEvent) => {
        if (e.key === "Enter") addServer();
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
