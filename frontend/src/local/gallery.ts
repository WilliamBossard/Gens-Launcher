import { store } from "../store.js";
import { renderProgressiveList } from "../ui/components/VirtualList";
import { closeManagedModal, openManagedModal } from "../ui/ModalManager";
import { fsUtils, pathUtils } from "../tauri/client";
import { escapeHTML, et, existsSafe, openSystemPath, pathToFileUrl, safeDir, showCustomConfirm, showToast, t } from "../utils";

let _closeGalleryModal: (...args: any[]) => any = () => {};
export function closeGalleryModal(...args: any[]): any {
    return _closeGalleryModal(...args);
}
let _deleteScreenshot: (...args: any[]) => any = () => {};
export function deleteScreenshot(...args: any[]): any {
    return _deleteScreenshot(...args);
}
let _openGalleryModal: (...args: any[]) => any = () => {};
export function openGalleryModal(...args: any[]): any {
    return _openGalleryModal(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

export function setup(): void {
    let _gallerySeq = 0;
    _openGalleryModal = async () => {
        if (store.selectedInstanceIdx === null) return;
        const inst = store.allInstances[store.selectedInstanceIdx];
        if (!inst) return;
        const seq = ++_gallerySeq;
        const screensDir = path.join(store.instancesRoot, safeDir(inst.name), "screenshots");
        const grid = document.getElementById("gallery-grid");
        if (!grid) return;
        grid.innerHTML = "";
        if (await existsSafe(screensDir)) {
            const allFiles: string[] = await fs.promises.readdir(screensDir);
            if (seq !== _gallerySeq) return;
            const files = allFiles.filter((f) => f.endsWith(".png")).reverse();
            if (files.length === 0) {
                grid.innerHTML = `<div class="u-s218">${et("msg_no_screen", "Aucune capture d'écran.")}</div>`;
            } else {
                if (!grid.dataset.galleryEventsBound) {
                    grid.dataset.galleryEventsBound = "1";
                    grid.addEventListener("click", (e) => {
                        const target = e.target as HTMLElement | null;
                        const card = target?.closest(".gallery-screen-card") as HTMLElement | null;
                        const file = card?.dataset.file;
                        if (!file) return;
                        const currentScreensDir = grid.dataset.screensDir || "";
                        if (target?.closest(".btn-del-screen")) {
                            deleteScreenshot(file);
                        } else if (target?.closest(".screen-open-btn")) {
                            openSystemPath(path.join(currentScreensDir, file));
                        }
                    });
                }
                grid.dataset.screensDir = screensDir;
                renderProgressiveList(
                    grid,
                    files,
                    (f: string) => {
                        const fullPath = path.join(screensDir, f);
                        const fileUrl = pathToFileUrl
                            ? pathToFileUrl(fullPath.replace(/\\/g, "/"))
                            : `file:///${encodeURI(fullPath.replace(/\\/g, "/"))}`;
                        const safeF = escapeHTML(f);
                        const card = document.createElement("div");
                        card.className = "gallery-screen-card";
                        card.dataset.file = f;
                        card.innerHTML = `
                            <img src="${escapeHTML(fileUrl)}" loading="lazy" decoding="async" class="screen-open-btn u-s219">
                            <div class="u-s220">${safeF}</div>
                            <button class="btn-secondary btn-del-screen u-s221">X</button>`;
                        return card;
                    },
                    { batchSize: 30 },
                );
            }
        } else {
            if (seq !== _gallerySeq) return;
            grid.innerHTML = `<div class="u-s218">${et("msg_no_screen", "Aucune capture d'écran.")}</div>`;
        }
        openManagedModal("modal-gallery");
    };

    _closeGalleryModal = () => {
        closeManagedModal("modal-gallery");
    };

    _deleteScreenshot = async (filename: string) => {
        if (
            await showCustomConfirm(
                t(
                    "msg_del_screen_confirm",
                    "Voulez-vous vraiment supprimer cette capture d'écran ?"
                ),
                true
            )
        ) {
            if (store.selectedInstanceIdx === null) return;
            const inst = store.allInstances[store.selectedInstanceIdx];
            if (!inst) return;
            const screensDir = path.join(
                store.instancesRoot,
                safeDir(inst.name),
                "screenshots"
            );
            const filePath = path.resolve(screensDir, path.basename(String(filename || "")));
            if (path.dirname(filePath) !== path.resolve(screensDir)) {
                showToast(t("msg_del_screen_err", "Chemin invalide."), "error");
                return;
            }
            try {
                if (await existsSafe(filePath)) {
                    await fs.promises.unlink(filePath);
                    showToast(
                        t("msg_screen_deleted", "Capture d'écran supprimée."),
                        "success"
                    );
                    openGalleryModal();
                }
            } catch (e: any) {
                showToast(
                    t("msg_del_screen_err", "Erreur lors de la suppression : ") + e.message,
                    "error"
                );
            }
        }
    };
}
