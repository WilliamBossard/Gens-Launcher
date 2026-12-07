import type { MinecraftInstance } from "../../types/models";
import { fsUtils, pathUtils } from "../../tauri/client";
import { safeDir } from "../../utils";

const fs = ({ promises: fsUtils });
const path = pathUtils;

const _screenshotCache = new Map<string, { dir: string; file: string | null; ts: number }>();
const SCREENSHOT_CACHE_TTL = 86_400_000;

export async function getCachedScreenshot(
    inst: Pick<MinecraftInstance, "name">,
    instancesRoot: string
): Promise<string | null> {
    const screenshotsDir = path.join(instancesRoot, safeDir(inst.name), "screenshots");
    const cached = _screenshotCache.get(inst.name);
    if (cached && cached.dir === screenshotsDir && Date.now() - cached.ts < SCREENSHOT_CACHE_TTL) {
        return cached.file;
    }
    let file: string | null = null;
    try {
        if (await fs.promises.exists(screenshotsDir)) {
            const files = (await fs.promises.readdir(screenshotsDir)).filter(
                (f: string) => f.endsWith(".png") || f.endsWith(".jpg")
            );
            if (files.length > 0) {
                file = path.join(screenshotsDir, files[Math.floor(Math.random() * files.length)]);
            }
        }
    } catch (e: any) {
        if (e && e.code !== "ENOENT") console.warn("Ignored error in InstanceHelpers.ts:", e);
    }
    _screenshotCache.set(inst.name, { dir: screenshotsDir, file, ts: Date.now() });
    return file;
}

export function invalidateScreenshotCache(instName: string): void {
    _screenshotCache.delete(instName);
}

export function sortSemverDesc(a: string, b: string): number {
    const [mainA, ...restA] = a.split("-");
    const [mainB, ...restB] = b.split("-");
    const preA = restA.join("-");
    const preB = restB.join("-");

    const pa = mainA.split(".").map(Number);
    const pb = mainB.split(".").map(Number);
    for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
        const na = pa[i] || 0;
        const nb = pb[i] || 0;
        if (na !== nb) return nb - na;
    }
    if (!preA && preB) return -1;
    if (preA && !preB) return 1;
    return preB.localeCompare(preA);
}
