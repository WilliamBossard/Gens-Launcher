import { store } from "../store";
import { openExternalUrl } from "../tauri/client";

export let _newsLoaded = false;

export function setupNews(): void {
    window.loadNews = async (forceFetch = false) => {
        if (_newsLoaded && !forceFetch) return;
        if (store.globalSettings.offlineMode || !window.isTrulyOnline) return;

        const container = document.getElementById("news-container");
        if (!container) return;

        if (store.globalSettings.enableNewsBanner === false) {
            container.style.display = "none";
            return;
        }
        const isCollapsed = store.globalSettings.newsCollapsed;

        if (isCollapsed && !forceFetch) {
            container.style.display = "block";
            const toggleText = window.escapeHTML(store.currentLangObj?.btn_show || "Afficher");
            container.innerHTML = `
            <div class="u-s289">
                <div class="u-s090">${window.escapeHTML(window.t("lbl_news", "Actualités Minecraft"))}</div>
                <button class="btn-secondary u-s050" id="btn-toggle-news">${toggleText}</button>
            </div>
            <div id="news-content-wrapper" class="is-hidden"></div>`;
            container
                .querySelector("#btn-toggle-news")
                ?.addEventListener("click", () => window.toggleNews());
            return;
        }

        try {
            const btn = document.getElementById("btn-toggle-news") as HTMLButtonElement | null;
            if (btn) btn.textContent = "...";

            const newsController = new AbortController();
            const newsTimeout = setTimeout(() => newsController.abort(new Error("Timeout")), 5000);
            const res = await fetch("https://launchercontent.mojang.com/v2/news.json", {
                signal: newsController.signal,
            });
            clearTimeout(newsTimeout);
            if (!res.ok) throw new Error(`News HTTP ${res.status}`);
            const data = await res.json();

            if (!data || !Array.isArray(data.entries)) return;
            container.style.display = "block";

            const toggleText = window.escapeHTML(
                store.globalSettings.newsCollapsed
                    ? store.currentLangObj?.btn_show || "Afficher"
                    : store.currentLangObj?.btn_hide || "Masquer"
            );
            let html = `
            <div class="u-s289">
                <div class="u-s090">${window.escapeHTML(window.t("lbl_news", "Actualités Minecraft"))}</div>
                <button class="btn-secondary u-s050" id="btn-toggle-news">${toggleText}</button>
            </div>
            <div id="news-content-wrapper" class="${store.globalSettings.newsCollapsed ? "is-hidden" : ""}">`;

            data.entries.slice(0, 6).forEach((news: any) => {
                const rawImgUrl =
                    typeof news.playPageImage?.url === "string"
                        ? news.playPageImage.url.trim()
                        : "";
                const candidateImgUrl = rawImgUrl.startsWith("/")
                    ? `https://launchercontent.mojang.com${rawImgUrl}`
                    : rawImgUrl;
                const imgUrl = /^https:\/\//i.test(candidateImgUrl) ? candidateImgUrl : "";
                const rawLink =
                    typeof (news.readMoreLink || news.link) === "string"
                        ? (news.readMoreLink || news.link).trim()
                        : "";
                let link = "https://minecraft.net";
                if (/^https:\/\//i.test(rawLink)) {
                    link = rawLink;
                } else if (/^http:\/\//i.test(rawLink)) {
                    link = rawLink.replace(/^http:\/\//i, "https://");
                } else if (rawLink.startsWith("/")) {
                    link = `https://minecraft.net${rawLink}`;
                }
                const safeTitle = window.escapeHTML(news.title || "");
                const safeCategory = window.escapeHTML(news.category || "");
                const safeLink = window.escapeHTML(link);
                const safeImgUrl = window.escapeHTML(imgUrl);
                html += `
                <div class="news-card" data-link="${safeLink}">
                    ${safeImgUrl ? `<img src="${safeImgUrl}" class="news-img">` : ""}
                    <div class="news-content">
                        <div class="u-s290">${safeTitle}</div>
                        <div class="u-s291">${safeCategory}</div>
                    </div>
                </div>`;
            });
            html += "</div>";
            container.innerHTML = html;

            container
                .querySelector("#btn-toggle-news")
                ?.addEventListener("click", () => window.toggleNews());
            container.querySelectorAll(".news-card[data-link]").forEach((card) => {
                const htmlCard = card as HTMLElement;
                htmlCard.addEventListener("click", () => {
                    if (htmlCard.dataset.link) openExternalUrl(htmlCard.dataset.link);
                });
            });
            _newsLoaded = true;
        } catch (e: any) {
            if (
                e.name === "AbortError" ||
                e.message === "Timeout" ||
                e.message?.includes("aborted")
            ) {
                console.warn("[News] Mojang API unreachable or timed out.");
            } else {
                console.warn("[News] loadNews failed:", e.message);
            }
            const btn = document.getElementById("btn-toggle-news") as HTMLButtonElement | null;
            if (btn) btn.textContent = store.currentLangObj?.btn_show || "Afficher";
        }
    };

    window.toggleNews = () => {
        store.globalSettings.newsCollapsed = !store.globalSettings.newsCollapsed;
        window.safeWriteJSONAsync(store.settingsFile, store.globalSettings);

        if (!store.globalSettings.newsCollapsed && !_newsLoaded) {
            window.loadNews(true);
            return;
        }

        const wrapper = document.getElementById("news-content-wrapper");
        const btn = document.getElementById("btn-toggle-news") as HTMLButtonElement | null;
        if (store.globalSettings.newsCollapsed) {
            if (wrapper) wrapper.style.display = "none";
            if (btn) btn.textContent = store.currentLangObj?.btn_show || "Afficher";
        } else {
            if (wrapper) wrapper.style.display = "block";
            if (btn) btn.textContent = store.currentLangObj?.btn_hide || "Masquer";
        }
    };
}
