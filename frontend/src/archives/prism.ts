import { store } from "../store.js";
import { existsSafe, hideLoading, isValidVersionId, nextAvailableInstanceName, safeDir, safeWriteJSONAsync, showLoading, showToast, sysLog, t, yieldUI } from "../utils";
import { fsUtils, ipcInvoke, pathUtils } from "../tauri/client";
import { renderUI } from "../ui/InstancesUI";
import { writeInstanceMetaForCloud } from "../launch/launchUI";

let _handlePrismImport: (...args: any[]) => any = () => {};
export function handlePrismImport(...args: any[]): any {
    return _handlePrismImport(...args);
}


const fs = ({ promises: fsUtils });
const path = pathUtils;

export type PrismLoader = "vanilla" | "fabric" | "forge" | "neoforge" | "quilt";

export interface PrismPackMetadata {
    name: string;
    version: string;
    loader: PrismLoader;
    loaderVersion: string;
    ram: string;
}

/**
 * Parse les métadonnées d'une archive Prism Launcher / MultiMC (`mmc-pack.json` + `instance.cfg`).
 */
export function parsePrismPackMetadata(mmcPackText: string, instanceCfgText: string | null = null): PrismPackMetadata {
    let parsed: any;
    try {
        parsed = JSON.parse(mmcPackText);
    } catch (_) {
        throw new Error("mmc-pack.json invalide.");
    }
    const components = Array.isArray(parsed?.components) ? parsed.components : [];
    let version = "1.20.4";
    let loader: PrismLoader = "vanilla";
    let loaderVersion = "";

    for (const comp of components) {
        if (!comp || typeof comp !== "object") continue;
        const uid = String(comp.uid || "");
        const ver = typeof comp.version === "string" ? comp.version.trim() : "";
        if (uid === "net.minecraft" && ver) {
            version = ver;
        } else if (uid === "net.fabricmc.fabric-loader" && ver) {
            loader = "fabric";
            loaderVersion = ver;
        } else if (uid === "net.minecraftforge" && ver) {
            loader = "forge";
            loaderVersion = ver;
        } else if (uid === "net.neoforged" && ver) {
            loader = "neoforge";
            loaderVersion = ver;
        } else if (uid === "org.quiltmc.quilt-loader" && ver) {
            loader = "quilt";
            loaderVersion = ver;
        }
    }

    let name = "Instance Prism";
    let ram = "4096";
    if (typeof instanceCfgText === "string" && instanceCfgText.trim()) {
        for (const rawLine of instanceCfgText.split(/\r?\n/)) {
            const line = rawLine.trim();
            if (!line || line.startsWith("#")) continue;
            const eqIdx = line.indexOf("=");
            if (eqIdx <= 0) continue;
            const key = line.slice(0, eqIdx).trim();
            const val = line.slice(eqIdx + 1).trim();
            if (key === "name" && val) name = val.substring(0, 128);
            if (key === "MaxMemAlloc" && /^\d+$/.test(val)) {
                ram = String(Math.max(1024, Math.min(65536, parseInt(val, 10))));
            }
        }
    }

    return { name, version, loader, loaderVersion, ram };
}

export function setup(): void {
    const translate = (k: string, fallback = ""): string => (t ? t(k, fallback) : fallback || k);

    _handlePrismImport = async (zipPath: string, mmcPackText: string | null = null) => {
        sysLog(`[IMPORT PRISM] Démarrage import Prism/MultiMC : ${zipPath}`);
        showLoading(translate("msg_extract", "Extraction..."), 0);
        await yieldUI();
        const tempExtractDir = path.join(store.dataDir, "temp_prism_import_" + Date.now());
        try {
            const exRes = await ipcInvoke("extract-zip", { zipPath, destDir: tempExtractDir });
            if (exRes && !exRes.success) throw new Error(exRes.error || "Erreur extraction archive Prism.");

            let extractRoot = tempExtractDir;
            if (!(await existsSafe(path.join(extractRoot, "mmc-pack.json")))) {
                const items = await fs.promises.readdir(tempExtractDir);
                if (items.length === 1) {
                    const sub = path.join(tempExtractDir, items[0]);
                    const st = await fs.promises.stat(sub);
                    const isDir = typeof st.isDirectory === "function" ? st.isDirectory() : Boolean(st.isDirectory);
                    if (isDir && (await existsSafe(path.join(sub, "mmc-pack.json")))) {
                        extractRoot = sub;
                    }
                }
            }

            const packRaw = mmcPackText || (await fs.promises.readFile(path.join(extractRoot, "mmc-pack.json"), "utf8"));
            const cfgPath = path.join(extractRoot, "instance.cfg");
            const cfgRaw = (await existsSafe(cfgPath)) ? await fs.promises.readFile(cfgPath, "utf8") : null;
            const meta = parsePrismPackMetadata(packRaw, cfgRaw);

            const finalName = nextAvailableInstanceName(meta.name);
            const instDir = path.join(store.instancesRoot, safeDir(finalName));
            await fs.promises.mkdir(instDir, { recursive: true });

            const mcSubCandidates = [path.join(extractRoot, ".minecraft"), path.join(extractRoot, "minecraft")];
            let contentSrc = extractRoot;
            for (const cand of mcSubCandidates) {
                if (await existsSafe(cand)) {
                    contentSrc = cand;
                    break;
                }
            }

            const BLOCKED_ITEMS = ["mmc-pack.json", "instance.cfg", ".packignore", "instance.json", "instance.lock", "gens", "saves", "resourcepacks"];
            await ipcInvoke("copy-filtered-overrides", {
                srcDir: contentSrc,
                destDir: instDir,
                blockedNames: BLOCKED_ITEMS,
            });

            const instData: any = {
                name: finalName,
                version: isValidVersionId(meta.version) ? meta.version : "1.20.4",
                loader: meta.loader,
                loaderVersion: meta.loaderVersion && isValidVersionId(meta.loaderVersion) ? meta.loaderVersion : "",
                ram: meta.ram,
                javaPath: "",
                jvmArgs: "",
                playTime: 0,
                launchCount: 0,
                icon: store.defaultIcons[meta.loader] || store.defaultIcons.vanilla,
                _localConfigUpdatedAt: Date.now(),
            };
            await fs.promises.writeFile(path.join(instDir, "instance.json"), JSON.stringify(instData, null, 2));
            store.allInstances.push(instData);
            await safeWriteJSONAsync(store.instanceFile, store.allInstances);
            await writeInstanceMetaForCloud(instData, { preserveTimestamp: true });
            store.selectedInstanceIdx = store.allInstances.length - 1;
            showToast(translate("msg_prism_imported", "Instance Prism/MultiMC importée avec succès !"), "success");
        } catch (err: any) {
            showToast(translate("msg_err_import_invalid", "Erreur import Prism/MultiMC : ") + (err?.message || err), "error");
        } finally {
            try {
                if (await existsSafe(tempExtractDir)) await fs.promises.rm(tempExtractDir, { recursive: true, force: true });
            } catch (_) {}
            hideLoading();
            renderUI();
        }
    };
}
