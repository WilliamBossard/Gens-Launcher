export interface ParsedSemver {
    major: number;
    minor: number;
    patch: number;
    pre: string;
}

export interface ModCompatEntry {
    file?: string;
    id: string;
    version: string;
    depends?: Record<string, any>;
    breaks?: Record<string, any>;
    conflicts?: Record<string, any>;
}

export interface ModCompatIssue {
    message: string;
    existingId: string;
    existingFile?: string;
}

/**
 * Extrait la partie semver d'un numéro de version Modrinth (ex: "mc26.3-0.9.3-fabric" -> "0.9.3").
 */
export function normalizeModVersionString(raw: string): string {
    let s = String(raw || "").trim().replace(/^v/i, "");
    s = s.replace(/^(?:mc\d+(?:\.\d+)*[-_+]|(?:fabric|forge|neoforge|quilt)[-_+])+/i, "");
    s = s.replace(/[-_+](?:fabric|forge|neoforge|quilt)(?=$|\+)/i, "");
    return s;
}

/**
 * Normalise une version Fabric/Maven en { major, minor, patch, pre }.
 */
export function parseModSemver(raw: string): ParsedSemver {
    const clean = normalizeModVersionString(raw).split("+")[0];
    const dashIdx = clean.indexOf("-");
    const core = dashIdx >= 0 ? clean.slice(0, dashIdx) : clean;
    const pre = dashIdx >= 0 ? clean.slice(dashIdx + 1) || "\x00" : "";
    const parts = core.split(".").map((n) => parseInt(n, 10));
    return {
        major: Number.isFinite(parts[0]) ? parts[0] : 0,
        minor: Number.isFinite(parts[1]) ? parts[1] : 0,
        patch: Number.isFinite(parts[2]) ? parts[2] : 0,
        pre,
    };
}

/**
 * Compare deux versions semver (-1, 0, +1). Une pre-release est < à la release correspondante.
 */
export function compareModSemver(a: string, b: string): number {
    const pa = parseModSemver(a);
    const pb = parseModSemver(b);
    if (pa.major !== pb.major) return pa.major - pb.major;
    if (pa.minor !== pb.minor) return pa.minor - pb.minor;
    if (pa.patch !== pb.patch) return pa.patch - pb.patch;
    if (!pa.pre && pb.pre) return 1;
    if (pa.pre && !pb.pre) return -1;
    if (pa.pre === pb.pre) return 0;
    return pa.pre < pb.pre ? -1 : 1;
}

/**
 * Évalue un prédicat simple Fabric/npm (>=, <=, >, <, =, ^, ~, wildcard).
 */
function matchSinglePredicate(version: string, token: string): boolean {
    const tok = token.trim();
    if (!tok || tok === "*" || tok.toLowerCase() === "x") return true;
    const v = parseModSemver(version);

    if (tok.startsWith(">=")) return compareModSemver(version, tok.slice(2)) >= 0;
    if (tok.startsWith("<=")) return compareModSemver(version, tok.slice(2)) <= 0;
    if (tok.startsWith(">")) return compareModSemver(version, tok.slice(1)) > 0;
    if (tok.startsWith("<")) return compareModSemver(version, tok.slice(1)) < 0;
    if (tok.startsWith("=")) return compareModSemver(version, tok.slice(1)) === 0;
    if (tok.startsWith("^")) {
        const base = tok.slice(1);
        const pb = parseModSemver(base);
        if (compareModSemver(version, base) < 0) return false;
        if (pb.major > 0) return v.major === pb.major;
        if (pb.minor > 0) return v.major === 0 && v.minor === pb.minor;
        return v.major === 0 && v.minor === 0 && v.patch === pb.patch;
    }
    if (tok.startsWith("~")) {
        const base = tok.slice(1);
        const pb = parseModSemver(base);
        if (compareModSemver(version, base) < 0) return false;
        return v.major === pb.major && v.minor === pb.minor;
    }
    if (/\.x$/i.test(tok) || /\.\*$/.test(tok)) {
        const prefix = tok.replace(/\.[x*]$/i, "").split(".").map((n) => parseInt(n, 10));
        if (prefix.length === 1) return v.major === prefix[0];
        if (prefix.length >= 2) return v.major === prefix[0] && v.minor === prefix[1];
    }
    return compareModSemver(version, tok) === 0;
}

/**
 * Vérifie si `version` satisfait une contrainte Fabric/Quilt (chaîne ou tableau de chaînes).
 */
export function satisfiesFabricRange(version: string, rangeSpec: string | string[] | null | undefined): boolean {
    if (!rangeSpec || !version) return true;
    const ranges = Array.isArray(rangeSpec) ? rangeSpec : [rangeSpec];
    if (ranges.length === 0) return true;
    return ranges.some((orGroup) => {
        const branches = String(orGroup).split("||");
        return branches.some((branch) => {
            const preds = branch.trim().split(/\s+/).filter(Boolean);
            if (preds.length === 0) return true;
            return preds.every((pred) => matchSinglePredicate(version, pred));
        });
    });
}

/**
 * Détecte les conflits bloquants (dépendances et breaks) entre un mod candidat
 * et la liste des mods déjà installés, avec l'identifiant du mod en conflit.
 */
export function findModCompatibilityIssues(
    candidate: ModCompatEntry,
    installedMods: ModCompatEntry[],
): ModCompatIssue[] {
    const issues: ModCompatIssue[] = [];
    if (!candidate || !candidate.id || !candidate.version || !Array.isArray(installedMods)) return issues;
    const candId = candidate.id.toLowerCase();
    const tr = (k: string, fb: string): string =>
        typeof globalThis !== "undefined" && (globalThis as any).window?.t
            ? (globalThis as any).window.t(k, fb)
            : fb;

    for (const existing of installedMods) {
        if (!existing || !existing.id || !existing.version) continue;
        const exId = existing.id.toLowerCase();
        if (exId === candId) continue;

        // 1. Le mod déjà installé déclare `depends` sur le nouveau mod
        if (existing.depends && typeof existing.depends === "object") {
            for (const [depId, range] of Object.entries(existing.depends)) {
                if (depId.toLowerCase() === candId && !satisfiesFabricRange(candidate.version, range)) {
                    const msg = tr("msg_compat_requires", "{mod} ({ver}) requiert {dep} {range}, mais la version candidate est {candVer}")
                        .replace("{mod}", existing.id)
                        .replace("{ver}", existing.version)
                        .replace("{dep}", candidate.id)
                        .replace("{range}", String(Array.isArray(range) ? range.join(" | ") : range))
                        .replace("{candVer}", candidate.version);
                    issues.push({ message: msg, existingId: existing.id, existingFile: existing.file });
                }
            }
        }

        // 2. Le nouveau mod déclare `depends` sur un mod déjà installé
        if (candidate.depends && typeof candidate.depends === "object") {
            for (const [depId, range] of Object.entries(candidate.depends)) {
                if (depId.toLowerCase() === exId && !satisfiesFabricRange(existing.version, range)) {
                    const msg = tr("msg_compat_requires", "{mod} ({ver}) requiert {dep} {range}, mais la version candidate est {candVer}")
                        .replace("{mod}", candidate.id)
                        .replace("{ver}", candidate.version)
                        .replace("{dep}", existing.id)
                        .replace("{range}", String(Array.isArray(range) ? range.join(" | ") : range))
                        .replace("{candVer}", existing.version);
                    issues.push({ message: msg, existingId: existing.id, existingFile: existing.file });
                }
            }
        }

        // 3. `breaks` dans un sens ou l'autre (on ignore `conflicts` qui est purement consultatif dans Fabric)
        const checkBreakMap = (
            map: Record<string, any> | undefined,
            sourceId: string,
            sourceVer: string,
            targetId: string,
            targetVer: string,
        ) => {
            if (!map || typeof map !== "object") return;
            for (const [bId, range] of Object.entries(map)) {
                if (bId.toLowerCase() === targetId && satisfiesFabricRange(targetVer, range)) {
                    const rangeLabel = Array.isArray(range) ? range.join(" | ") : String(range || "*");
                    const msg = tr("msg_compat_breaks", "{mod} ({ver}) est incompatible avec {other} ({otherVer})")
                        .replace("{mod}", sourceId)
                        .replace("{ver}", sourceVer)
                        .replace("{other}", targetId)
                        .replace("{otherVer}", `${targetVer} [${rangeLabel}]`);
                    issues.push({ message: msg, existingId: existing.id, existingFile: existing.file });
                }
            }
        };
        checkBreakMap(existing.breaks, existing.id, existing.version, candId, candidate.version);
        checkBreakMap(candidate.breaks, candidate.id, candidate.version, exId, existing.version);
    }

    return issues;
}

/**
 * Détecte les conflits entre un mod candidat (`id`, `version`, `depends`, `breaks`)
 * et la liste des mods déjà installés.
 */
export function detectModCompatibilityConflicts(
    candidate: ModCompatEntry,
    installedMods: ModCompatEntry[],
): string[] {
    return findModCompatibilityIssues(candidate, installedMods).map((i) => i.message);
}
