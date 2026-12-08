import { escapeHTML, t as defaultT } from "../utils";
export function showJavaTypeModal(
    version: string | number,
    t: (key: string, fallback?: string) => string = defaultT
): Promise<"jre" | "jdk" | null> {
    return new Promise((resolve) => {
        const modal = document.createElement("div");
        modal.id = "modal-java-choice";
        modal.className = "dynamic-modal-backdrop";

        const esc =
            typeof escapeHTML === "function"
                ? escapeHTML
                : (s: string) => String(s);
        modal.innerHTML = `
            <div class="u-s252">
                <h3 class="u-s253">
                    ${esc(t("java_choice_title", "Installation de Java {version}").replace("{version}", String(version)))}
                </h3>
                <p class="u-s254">
                    ${t("java_choice_desc", "Sélectionnez le type d'environnement à installer pour votre jeu :")}
                </p>
                <div id="choice-jre" class="u-s255">
                    <strong class="u-s256">JRE (Java Runtime Environment)</strong>
                    <span class="u-s257">
                        ${t("java_jre_spec", "Version allégée (env. 40 Mo). Idéale pour le jeu de base (Vanilla) et les modpacks légers. Consomme moins d'espace disque.")}
                    </span>
                </div>
                <div id="choice-jdk" class="u-s258">
                    <strong class="u-s256">JDK (Java Development Kit)</strong>
                    <span class="u-s257">
                        ${t("java_jdk_spec", "Version complète (env. 150 Mo). Recommandée pour les gros modpacks complexes (gros mods, serveurs locaux) et le développement.")}
                    </span>
                </div>
                <div class="u-s259">
                    <button id="choice-cancel" class="btn-secondary u-s260">
                        ${t("btn_cancel", "Annuler")}
                    </button>
                </div>
            </div>
        `;
        document.body.appendChild(modal);

        requestAnimationFrame(() => {
            modal.style.opacity = "1";
            const inner = modal.querySelector("div") as HTMLElement | null;
            if (inner) inner.style.transform = "scale(1)";
        });

        const jreBox = modal.querySelector("#choice-jre") as HTMLElement | null;
        const jdkBox = modal.querySelector("#choice-jdk") as HTMLElement | null;
        const cancelBtn = modal.querySelector("#choice-cancel") as HTMLElement | null;

        const hoverIn = (el: HTMLElement) => {
            el.style.backgroundColor = "rgba(255,255,255,0.06)";
            el.style.borderColor = "var(--accent, #3b82f6)";
            el.style.transform = "translateY(-2px)";
        };
        const hoverOut = (el: HTMLElement) => {
            el.style.backgroundColor = "rgba(255,255,255,0.02)";
            el.style.borderColor = "var(--border, rgba(255, 255, 255, 0.1))";
            el.style.transform = "translateY(0)";
        };

        const closeAndResolve = (val: "jre" | "jdk" | null) => {
            modal.style.opacity = "0";
            const inner = modal.querySelector("div") as HTMLElement | null;
            if (inner) inner.style.transform = "scale(0.95)";
            setTimeout(() => {
                if (document.body.contains(modal)) document.body.removeChild(modal);
                resolve(val);
            }, 200);
        };

        if (jreBox) {
            jreBox.onmouseover = () => hoverIn(jreBox);
            jreBox.onmouseout = () => hoverOut(jreBox);
            jreBox.onclick = () => closeAndResolve("jre");
        }
        if (jdkBox) {
            jdkBox.onmouseover = () => hoverIn(jdkBox);
            jdkBox.onmouseout = () => hoverOut(jdkBox);
            jdkBox.onclick = () => closeAndResolve("jdk");
        }
        if (cancelBtn) {
            cancelBtn.onclick = () => closeAndResolve(null);
        }
    });
}

/**
 * Affiche une modale invitant l'utilisateur à saisir sa clé de récupération E2E
 * lorsqu'une synchronisation rencontre E2E_KEY_REQUIRED ou E2E_KEY_MISMATCH.
 */
export function showE2EKeyPromptModal(
    reasonCode: string,
    t: (key: string, fallback?: string) => string = defaultT
): Promise<string | null> {
    return new Promise((resolve) => {
        const modal = document.createElement("div");
        modal.id = "modal-e2e-key-prompt";
        modal.className = "dynamic-modal-backdrop is-dark";

        const esc = escapeHTML;
        const title = esc(t("horizon_e2e_modal_title", "Clé de déchiffrement E2E requise"));
        const desc =
            reasonCode === "E2E_KEY_MISMATCH"
                ? esc(
                      t(
                          "horizon_e2e_modal_mismatch",
                          "La clé E2E enregistrée est incorrecte pour cette sauvegarde. Saisissez la clé de récupération valide :"
                      )
                  )
                : esc(
                      t(
                          "horizon_e2e_modal_required",
                          "Cette sauvegarde Cloud est chiffrée. Saisissez votre clé de récupération E2E (GH-...) pour synchroniser cette instance :"
                      )
                  );
        const placeholder = esc(t("horizon_e2e_modal_placeholder", "GH-XXXX-XXXX-XXXX-XXXX"));
        const confirmLbl = esc(t("horizon_e2e_modal_confirm", "Enregistrer et synchroniser"));
        const cancelLbl = esc(t("btn_cancel", "Annuler"));

        modal.innerHTML = `
            <div class="u-s252">
                <h3 class="u-s253">${title}</h3>
                <p class="u-s254">${desc}</p>
                <input id="modal-e2e-input" type="password" class="form-input u-s016" placeholder="${placeholder}" autocomplete="off" />
                <div class="u-s259">
                    <button id="modal-e2e-cancel" class="btn-secondary u-s260">${cancelLbl}</button>
                    <button id="modal-e2e-confirm" class="btn-primary">${confirmLbl}</button>
                </div>
            </div>
        `;
        document.body.appendChild(modal);

        const input = modal.querySelector("#modal-e2e-input") as HTMLInputElement | null;
        const cancelBtn = modal.querySelector("#modal-e2e-cancel") as HTMLElement | null;
        const confirmBtn = modal.querySelector("#modal-e2e-confirm") as HTMLElement | null;

        requestAnimationFrame(() => {
            modal.style.opacity = "1";
            input?.focus();
        });

        const closeAndResolve = (val: string | null) => {
            modal.style.opacity = "0";
            setTimeout(() => {
                if (document.body.contains(modal)) document.body.removeChild(modal);
                resolve(val);
            }, 200);
        };

        cancelBtn?.addEventListener("click", () => closeAndResolve(null));
        confirmBtn?.addEventListener("click", () => {
            const v = (input?.value || "").trim();
            if (v.length >= 4) closeAndResolve(v);
            else input?.focus();
        });
        input?.addEventListener("keydown", (e) => {
            if (e.key === "Enter") confirmBtn?.click();
            else if (e.key === "Escape") closeAndResolve(null);
        });
    });
}

const _modalStack: string[] = [];
let _escapeBound = false;

export function getActiveManagedModal(): string | null {
    return _modalStack.length > 0 ? _modalStack[_modalStack.length - 1] : null;
}

export function openManagedModal(
    modalId: string,
    displayMode: "block" | "flex" = "flex",
    options?: { replaceTop?: boolean },
): void {
    const top = getActiveManagedModal();
    if (options?.replaceTop && top && top !== modalId) {
        closeManagedModal(top);
    }
    const modal = document.getElementById(modalId);
    if (modal) {
        modal.style.display = displayMode;
        const existingIdx = _modalStack.indexOf(modalId);
        if (existingIdx !== -1) _modalStack.splice(existingIdx, 1);
        _modalStack.push(modalId);
    }
    if (!_escapeBound && typeof document !== "undefined") {
        _escapeBound = true;
        document.addEventListener("keydown", (e) => {
            if (e.key === "Escape") {
                const active = getActiveManagedModal();
                if (active) closeManagedModal(active);
            }
        });
    }
}

export function closeManagedModal(modalId = ""): void {
    const id = modalId || getActiveManagedModal();
    if (!id) return;
    const modal = document.getElementById(id);
    if (modal) {
        modal.style.display = "none";
    }
    const idx = _modalStack.lastIndexOf(id);
    if (idx !== -1) {
        _modalStack.splice(idx, 1);
    }
}
