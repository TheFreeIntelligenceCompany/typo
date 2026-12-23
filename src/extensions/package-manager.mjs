// Public DefaultPackageManager API for extensions. Ported from Pi 1.0.0 and
// backed by the same on-disk layout and npm/Git commands as the CLI.
import {spawn, spawnSync} from "node:child_process";
import {chmodSync, existsSync, globSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, statSync, writeFileSync} from "node:fs";
import {createHash} from "node:crypto";
import {homedir} from "node:os";
import {basename, dirname, isAbsolute, join, posix, relative, resolve, sep} from "node:path";
import {fileURLToPath} from "node:url";

const CONFIG_DIR_NAME = ".pi";
const NETWORK_TIMEOUT_MS = 10000;
const UPDATE_CHECK_CONCURRENCY = 4;
const GIT_UPDATE_CONCURRENCY = 4;
const RESOURCE_TYPES = ["extensions", "skills", "prompts", "themes"];
const IGNORE_FILE_NAMES = [".gitignore", ".ignore", ".fdignore"];

function toPosixPath(value) {
    return value.split(sep).join("/");
}

function getHomeDir() {
    return process.env.HOME || homedir();
}

function isRecord(value) {
    return typeof value === "object" && value !== null && !Array.isArray(value);
}

function stripBom(value) {
    return value.replace(/^\uFEFF/, "");
}

function isOfflineModeEnabled() {
    const value = process.env.PI_OFFLINE;
    if (!value) return false;
    return value === "1" || value.toLowerCase() === "true" || value.toLowerCase() === "yes";
}

function resolveInput(input, baseDir = process.cwd()) {
    let value = String(input).trim();
    if (value === "~") value = homedir();
    else if (value.startsWith("~/")) value = join(homedir(), value.slice(2));
    if (value.startsWith("file://")) value = fileURLToPath(value);
    return isAbsolute(value) ? resolve(value) : resolve(baseDir, value);
}

function resolveManagedPath(root, ...parts) {
    const resolvedRoot = resolve(root);
    const resolvedPath = resolve(resolvedRoot, ...parts);
    if (resolvedPath !== resolvedRoot && !resolvedPath.startsWith(`${resolvedRoot}${sep}`)) {
        throw new Error(`Refusing to use path outside package install root: ${resolvedPath}`);
    }
    return resolvedPath;
}

function getTemporaryDir(agentDir, prefix, suffix = "", ref) {
    const root = resolve(agentDir, "tmp", "extensions");
    mkdirSync(root, {recursive: true, mode: 0o700});
    try {
        chmodSync(root, 0o700);
    } catch {
        // Best-effort on platforms without POSIX modes.
    }
    const key = `${prefix}-${suffix}${ref ? `@${ref}` : ""}`;
    const hash = createHash("sha256").update(key).digest("hex").slice(0, 8);
    return resolveManagedPath(resolve(root, prefix), hash, suffix);
}

function safeStat(path) {
    try {
        return statSync(path);
    } catch {
        return undefined;
    }
}

function validSegment(value) {
    return Boolean(value) && value !== "." && value !== ".." && !value.startsWith("-")
        && !value.includes("/") && !value.includes("\\") && !value.includes(":") && !value.includes("\0");
}

function splitGitRef(value) {
    let firstPath;
    const scheme = value.indexOf("://");
    if (scheme !== -1) firstPath = value.indexOf("/", scheme + 3);
    else if (value.startsWith("git@")) firstPath = value.indexOf(":");
    else firstPath = value.indexOf("/");
    if (firstPath === -1) return {url: value, ref: undefined};
    const at = value.indexOf("@", firstPath + 1);
    if (at === -1) return {url: value, ref: undefined};
    const ref = value.slice(at + 1);
    if (!ref || ref.startsWith("/") || ref.includes(":") || ref.includes("\\")) return {url: value, ref: undefined};
    return {url: value.slice(0, at), ref};
}

function splitUrlRef(value) {
    const hash = value.indexOf("#");
    if (hash !== -1) {
        const ref = value.slice(hash + 1);
        return {url: value.slice(0, hash), ref: ref || undefined};
    }
    return splitGitRef(value);
}

function normalizeGitUrl(value) {
    let url = value;
    let host;
    let path;
    if (/^(https?|ssh|git):\/\//.test(url)) {
        const parsed = new URL(url);
        host = parsed.hostname;
        path = parsed.pathname.replace(/^\/+/, "");
    } else {
        const scp = url.match(/^(?:[^@/]+@)?([^:/]+):(.+)$/);
        if (scp) {
            host = scp[1];
            path = scp[2];
        } else {
            const slash = url.indexOf("/");
            if (slash <= 0) return undefined;
            host = url.slice(0, slash);
            path = url.slice(slash + 1);
            if (!host.includes(".") && host !== "localhost") return undefined;
        }
    }
    path = path.replace(/^\/+|\/+$/g, "").replace(/\.git$/, "");
    if (!host || !path) return undefined;
    const segments = path.split("/");
    if (segments.length < 2 || !segments.every(validSegment)) return undefined;
    if (!validSegment(host)) return undefined;
    return {host, path: segments.join("/")};
}

function parseGitSource(source) {
    const trimmed = source.trim();
    let candidate;
    if (trimmed.startsWith("git:") && !trimmed.startsWith("git://")) candidate = trimmed.slice("git:".length);
    else if (/^(https?|ssh|git):\/\//.test(trimmed)) candidate = trimmed;
    else return undefined;
    const {url, ref} = splitUrlRef(candidate);
    const normalized = normalizeGitUrl(url);
    if (!normalized) return undefined;
    const repo = /^(https?|ssh|git):\/\//.test(url) || url.startsWith("git@") ? url : `https://${url}`;
    return {type: "git", repo, host: normalized.host, path: normalized.path, ref, pinned: Boolean(ref)};
}

// A git hook or alias exports these, and they would point package commands at
// the user's repository instead of the package checkout.
const GIT_REPOSITORY_ENV = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_NAMESPACE"];

function commandEnv(command, extra) {
    const env = {...process.env, ...extra};
    if (command === "git") for (const name of GIT_REPOSITORY_ENV) delete env[name];
    return env;
}

function parseNpmSpec(spec) {
    const match = spec.match(/^(@?[^@]+(?:\/[^@]+)?)(?:@(.+))?$/);
    if (!match) return {name: spec};
    return {name: match[1] ?? spec, version: match[2]};
}

function parseVersion(value) {
    if (typeof value !== "string") return undefined;
    const match = value.trim().match(/^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/);
    if (!match) return undefined;
    return {
        major: Number(match[1]),
        minor: Number(match[2]),
        patch: Number(match[3]),
        prerelease: match[4] ? match[4].split(".") : [],
    };
}

function validVersion(value) {
    return parseVersion(value) ? String(value).trim() : null;
}

function compareIdentifiers(left, right) {
    const leftNumber = /^\d+$/.test(left);
    const rightNumber = /^\d+$/.test(right);
    if (leftNumber && rightNumber) return Number(left) - Number(right);
    if (leftNumber) return -1;
    if (rightNumber) return 1;
    return left < right ? -1 : left > right ? 1 : 0;
}

function compareVersions(left, right) {
    const a = typeof left === "string" ? parseVersion(left) : left;
    const b = typeof right === "string" ? parseVersion(right) : right;
    if (!a || !b) return 0;
    for (const key of ["major", "minor", "patch"]) {
        if (a[key] !== b[key]) return a[key] < b[key] ? -1 : 1;
    }
    if (a.prerelease.length === 0 && b.prerelease.length === 0) return 0;
    if (a.prerelease.length === 0) return 1;
    if (b.prerelease.length === 0) return -1;
    const count = Math.max(a.prerelease.length, b.prerelease.length);
    for (let index = 0; index < count; index += 1) {
        const one = a.prerelease[index];
        const two = b.prerelease[index];
        if (one === undefined) return -1;
        if (two === undefined) return 1;
        const compared = compareIdentifiers(one, two);
        if (compared !== 0) return compared < 0 ? -1 : 1;
    }
    return 0;
}

function versionAt(major, minor = 0, patch = 0) {
    return `${major}.${minor}.${patch}`;
}

function comparatorPredicate(token) {
    const text = token.trim();
    if (!text || text === "*" || text === "x" || text === "X") return () => true;
    const match = text.match(/^(\^|~|>=|<=|>|<|=)?\s*(.+)$/);
    const operator = match?.[1] ?? "=";
    let rest = (match?.[2] ?? text).trim();
    if (rest.startsWith("v")) rest = rest.slice(1);
    if (rest === "*" || rest === "x" || rest === "X") return () => true;
    const parts = rest.split(".");
    if (parts.length > 3) return undefined;
    const numbers = [];
    let wildcard = false;
    for (const part of parts) {
        if (/^\d+$/.test(part)) numbers.push(Number(part));
        else if (/^[xX*]$/.test(part)) {
            wildcard = true;
            break;
        } else return undefined;
    }
    if (operator === "^") {
        if (numbers.length === 0) return () => true;
        const lower = versionAt(numbers[0], numbers[1] ?? 0, numbers[2] ?? 0);
        let upper;
        if (numbers[0] > 0) upper = versionAt(numbers[0] + 1, 0, 0);
        else if ((numbers[1] ?? 0) > 0) upper = versionAt(0, (numbers[1] ?? 0) + 1, 0);
        else upper = versionAt(0, 0, (numbers[2] ?? 0) + 1);
        return (version) => compareVersions(version, lower) >= 0 && compareVersions(version, upper) < 0;
    }
    if (operator === "~") {
        if (numbers.length === 0) return () => true;
        const lower = versionAt(numbers[0], numbers[1] ?? 0, numbers[2] ?? 0);
        const upper = numbers.length === 1
            ? versionAt(numbers[0] + 1, 0, 0)
            : versionAt(numbers[0], (numbers[1] ?? 0) + 1, 0);
        return (version) => compareVersions(version, lower) >= 0 && compareVersions(version, upper) < 0;
    }
    if (wildcard || numbers.length < 3) {
        if (numbers.length === 0) return () => true;
        const lower = versionAt(numbers[0], numbers[1] ?? 0, numbers[2] ?? 0);
        const upper = numbers.length === 1
            ? versionAt(numbers[0] + 1, 0, 0)
            : versionAt(numbers[0], (numbers[1] ?? 0) + 1, 0);
        if (operator === ">=") return (version) => compareVersions(version, lower) >= 0;
        if (operator === ">") return (version) => compareVersions(version, upper) >= 0;
        if (operator === "<") return (version) => compareVersions(version, lower) < 0;
        if (operator === "<=") return (version) => compareVersions(version, upper) < 0;
        if (operator !== "=") return undefined;
        return (version) => compareVersions(version, lower) >= 0 && compareVersions(version, upper) < 0;
    }
    const target = versionAt(numbers[0], numbers[1], numbers[2]);
    if (operator === "=") return (version) => compareVersions(version, target) === 0;
    if (operator === ">") return (version) => compareVersions(version, target) > 0;
    if (operator === ">=") return (version) => compareVersions(version, target) >= 0;
    if (operator === "<") return (version) => compareVersions(version, target) < 0;
    if (operator === "<=") return (version) => compareVersions(version, target) <= 0;
    return undefined;
}

function parseRange(range) {
    if (typeof range !== "string") return undefined;
    const alternatives = [];
    for (const branch of range.split("||")) {
        const trimmed = branch.trim();
        if (!trimmed) {
            alternatives.push([]);
            continue;
        }
        const hyphen = trimmed.match(/^(\S+)\s+-\s+(\S+)$/);
        if (hyphen) {
            const left = comparatorPredicate(hyphen[1]);
            if (!left) return undefined;
            const predicates = [left];
            const rightParts = hyphen[2].split(".");
            if (rightParts.length < 3) {
                const numbers = rightParts.map(Number);
                const upper = numbers.length === 1
                    ? versionAt(numbers[0] + 1, 0, 0)
                    : versionAt(numbers[0], (numbers[1] ?? 0) + 1, 0);
                predicates.push((version) => compareVersions(version, upper) < 0);
            } else {
                const right = comparatorPredicate(`<=${hyphen[2]}`);
                if (!right) return undefined;
                predicates.push(right);
            }
            alternatives.push(predicates);
            continue;
        }
        const predicates = [];
        for (const token of trimmed.split(/\s+/)) {
            const predicate = comparatorPredicate(token);
            if (!predicate) return undefined;
            predicates.push(predicate);
        }
        alternatives.push(predicates);
    }
    return alternatives;
}

function validRange(range) {
    return parseRange(range) ? range : null;
}

function satisfies(version, range) {
    const parsed = parseVersion(version);
    const alternatives = parseRange(range);
    if (!parsed || !alternatives) return false;
    return alternatives.some((predicates) => predicates.every((predicate) => predicate(parsed)));
}

function maxSatisfying(versions, range) {
    return versions.filter((version) => validVersion(version) && satisfies(version, range))
        .sort((left, right) => compareVersions(left, right))
        .pop();
}

function hasGlobPattern(value) {
    return value.includes("*") || value.includes("?");
}

function isOverridePattern(value) {
    return value.startsWith("!") || value.startsWith("+") || value.startsWith("-");
}

function expandGlob(pattern, root) {
    return globSync(pattern, {cwd: root})
        .map(match => resolve(root, match))
        .filter(path => relative(root, path).split(sep)
            .every(segment => segment === ".." || !segment.startsWith(".")))
        .sort();
}

function parseIgnoreRule(line, base) {
    const rawLine = String(line ?? "").replace(/\r$/, "");
    if (!rawLine.trim()) return null;
    if (rawLine.startsWith("#") && !rawLine.startsWith("\\#")) return null;
    let pattern = rawLine;
    let negated = false;
    if (pattern.startsWith("!")) {
        negated = true;
        pattern = pattern.slice(1);
    } else if (pattern.startsWith("\\!")) {
        pattern = pattern.slice(1);
    } else if (pattern.startsWith("\\#")) {
        pattern = pattern.slice(1);
    }
    if (!pattern) return null;
    let directoryOnly = false;
    if (pattern.endsWith("/")) {
        directoryOnly = true;
        pattern = pattern.slice(0, -1);
    }
    let anchored = false;
    if (pattern.startsWith("/")) {
        anchored = true;
        pattern = pattern.slice(1);
    }
    if (pattern.includes("/")) anchored = true;
    if (!pattern) return null;
    const body = ignoreGlobToSource(pattern);
    const source = anchored ? `^${body}$` : `(?:^|/)${body}$`;
    try {
        return {base, negated, directoryOnly, regex: new RegExp(source)};
    } catch {
        // A range such as [z-a] matches nothing, so the rule is dropped.
        return null;
    }
}

function ignoreGlobToSource(pattern) {
    let source = "";
    for (let index = 0; index < pattern.length; index += 1) {
        const character = pattern[index];
        if (character === "\\") {
            const next = pattern[index + 1];
            if (next === undefined) {
                source += "\\\\";
                continue;
            }
            source += next.replace(/[|\\{}()[\]^$+.*?]/g, "\\$&");
            index += 1;
            continue;
        }
        if (character === "*") {
            if (pattern[index + 1] === "*") {
                const previous = pattern[index - 1];
                const next = pattern[index + 2];
                if ((previous === undefined || previous === "/") && next === "/") {
                    source += "(?:.*/)?";
                    index += 2;
                } else {
                    source += ".*";
                    index += 1;
                }
            } else source += "[^/]*";
        } else if (character === "?") source += "[^/]";
        else if (character === "[") {
            const end = pattern.indexOf("]", index + 1);
            if (end === -1) source += "\\[";
            else {
                let cls = pattern.slice(index + 1, end);
                if (cls.startsWith("!")) cls = "^" + cls.slice(1);
                source += `[${cls}]`;
                index = end;
            }
        } else source += character.replace(/[|\\{}()[\]^$+.]/g, "\\$&");
    }
    return source;
}

export function createIgnoreMatcher() {
    return {rules: []};
}

export function addIgnoreRules(ig, dir, rootDir) {
    const relativeDir = toPosixPath(relative(rootDir, dir));
    for (const filename of IGNORE_FILE_NAMES) {
        const ignorePath = join(dir, filename);
        if (!existsSync(ignorePath)) continue;
        let content;
        try {
            content = readFileSync(ignorePath, "utf8");
        } catch {
            continue;
        }
        for (const line of content.split(/\r?\n/)) {
            const rule = parseIgnoreRule(line, relativeDir);
            if (rule) ig.rules.push(rule);
        }
    }
}

export function ignoreMatches(ig, relPath, isDirectory) {
    const posixPath = toPosixPath(relPath);
    let ignored = false;
    for (const rule of ig.rules) {
        if (rule.directoryOnly && !isDirectory) continue;
        let candidate = posixPath;
        if (rule.base) {
            if (!posixPath.startsWith(`${rule.base}/`)) continue;
            candidate = posixPath.slice(rule.base.length + 1);
        }
        if (rule.regex.test(candidate)) ignored = !rule.negated;
    }
    return ignored;
}

function collectFiles(dir, pattern, skipNodeModules = true, ignoreMatcher, rootDir) {
    const files = [];
    if (!existsSync(dir)) return files;
    const root = rootDir ?? dir;
    const ig = ignoreMatcher ?? createIgnoreMatcher();
    addIgnoreRules(ig, dir, root);

    let entries;
    try {
        entries = readdirSync(dir, {withFileTypes: true});
    } catch {
        return files;
    }
    for (const entry of entries) {
        if (entry.name.startsWith(".")) continue;
        if (skipNodeModules && entry.name === "node_modules") continue;
        const path = join(dir, entry.name);
        let isDirectory = entry.isDirectory();
        let isFile = entry.isFile();
        if (entry.isSymbolicLink()) {
            try {
                const stats = statSync(path);
                isDirectory = stats.isDirectory();
                isFile = stats.isFile();
            } catch {
                continue;
            }
        }
        const relPath = toPosixPath(relative(root, path));
        if (ignoreMatches(ig, relPath, isDirectory)) continue;
        if (isDirectory) files.push(...collectFiles(path, pattern, skipNodeModules, ig, root));
        else if (isFile && pattern.test(entry.name)) files.push(path);
    }
    return files;
}

function resolveExtensionEntries(dir) {
    const packageJsonPath = join(dir, "package.json");
    if (existsSync(packageJsonPath)) {
        const manifest = readManifest(packageJsonPath);
        if (manifest?.extensions?.length) {
            const entries = manifest.extensions.map((entry) => resolve(dir, entry)).filter((entry) => existsSync(entry));
            if (entries.length > 0) return entries;
        }
    }
    for (const name of ["index.ts", "index.js"]) {
        const path = join(dir, name);
        if (existsSync(path)) return [path];
    }
    return undefined;
}

function collectAutoExtensionEntries(dir, ignoreMatcher, rootDir) {
    const entries = [];
    if (!existsSync(dir)) return entries;
    const rootEntries = resolveExtensionEntries(dir);
    if (rootEntries) return rootEntries;
    const root = rootDir ?? dir;
    const ig = ignoreMatcher ?? createIgnoreMatcher();
    addIgnoreRules(ig, dir, root);
    let dirEntries;
    try {
        dirEntries = readdirSync(dir, {withFileTypes: true});
    } catch {
        return entries;
    }
    for (const entry of dirEntries) {
        if (entry.name.startsWith(".") || entry.name === "node_modules") continue;
        const path = join(dir, entry.name);
        let isDirectory = entry.isDirectory();
        let isFile = entry.isFile();
        if (entry.isSymbolicLink()) {
            try {
                const stats = statSync(path);
                isDirectory = stats.isDirectory();
                isFile = stats.isFile();
            } catch {
                continue;
            }
        }
        const relPath = toPosixPath(relative(root, path));
        if (ignoreMatches(ig, relPath, isDirectory)) continue;
        if (isFile && (entry.name.endsWith(".ts") || entry.name.endsWith(".js"))) entries.push(path);
        else if (isDirectory) {
            const resolved = resolveExtensionEntries(path);
            if (resolved) entries.push(...resolved);
        }
    }
    return entries;
}

function collectSkillEntries(dir, mode = "pi", ignoreMatcher, rootDir) {
    const entries = [];
    if (!existsSync(dir)) return entries;
    const root = rootDir ?? dir;
    const ig = ignoreMatcher ?? createIgnoreMatcher();
    addIgnoreRules(ig, dir, root);
    let dirEntries;
    try {
        dirEntries = readdirSync(dir, {withFileTypes: true});
    } catch {
        return entries;
    }
    for (const entry of dirEntries) {
        if (entry.name !== "SKILL.md") continue;
        const path = join(dir, entry.name);
        let isFile = entry.isFile();
        if (entry.isSymbolicLink()) {
            try {
                isFile = statSync(path).isFile();
            } catch {
                continue;
            }
        }
        const relPath = toPosixPath(relative(root, path));
        if (isFile && !ignoreMatches(ig, relPath, false)) {
            entries.push(path);
            return entries;
        }
    }
    for (const entry of dirEntries) {
        if (entry.name.startsWith(".") || entry.name === "node_modules") continue;
        const path = join(dir, entry.name);
        let isDirectory = entry.isDirectory();
        let isFile = entry.isFile();
        if (entry.isSymbolicLink()) {
            try {
                const stats = statSync(path);
                isDirectory = stats.isDirectory();
                isFile = stats.isFile();
            } catch {
                continue;
            }
        }
        const relPath = toPosixPath(relative(root, path));
        const isMarkdown = isFile && entry.name.endsWith(".md") && !ignoreMatches(ig, relPath, false)
            && ((mode === "pi" && dir === root) || (mode === "agents" && dir !== root));
        if (isMarkdown) {
            entries.push(path);
            continue;
        }
        if (!isDirectory) continue;
        if (ignoreMatches(ig, relPath, true)) continue;
        entries.push(...collectSkillEntries(path, mode, ig, root));
    }
    return entries;
}

function collectResourceFiles(dir, resourceType) {
    if (resourceType === "extensions") return collectAutoExtensionEntries(dir);
    if (resourceType === "skills") return collectSkillEntries(dir, "pi");
    return collectFiles(dir, resourceType === "themes" ? /\.json$/ : /\.md$/);
}

function readManifest(packageJsonPath) {
    try {
        const pkg = JSON.parse(stripBom(readFileSync(packageJsonPath, "utf8")));
        if (!isRecord(pkg) || !isRecord(pkg.pi)) return null;
        const manifest = {};
        for (const field of RESOURCE_TYPES) {
            const entries = pkg.pi[field];
            if (Array.isArray(entries) && entries.every((entry) => typeof entry === "string")) manifest[field] = entries;
        }
        return manifest;
    } catch {
        return null;
    }
}

function collectFilesFromPaths(paths, resourceType) {
    const files = [];
    for (const path of paths) {
        const stats = safeStat(path);
        if (!stats) continue;
        if (stats.isFile()) files.push(path);
        else if (stats.isDirectory()) files.push(...collectResourceFiles(path, resourceType));
    }
    return files;
}

function collectFilesFromManifestEntries(entries, root, resourceType) {
    const sourceEntries = entries.filter((entry) => !isOverridePattern(entry));
    const resolved = sourceEntries.flatMap((entry) =>
        hasGlobPattern(entry) ? expandGlob(entry, root) : [resolve(root, entry)]);
    return [...new Set(collectFilesFromPaths(resolved, resourceType))];
}

function collectManifestFiles(packageRoot, resourceType) {
    const manifest = readManifest(join(packageRoot, "package.json"));
    const entries = manifest?.[resourceType];
    if (entries && entries.length > 0) {
        const files = collectFilesFromManifestEntries(entries, packageRoot, resourceType);
        const patterns = entries.filter(isOverridePattern);
        return patterns.length > 0 ? [...applyPatterns(files, patterns, packageRoot)] : files;
    }
    const convention = join(packageRoot, resourceType);
    return existsSync(convention) ? collectResourceFiles(convention, resourceType) : [];
}

function matchesPattern(filePath, pattern, baseDir) {
    const rel = toPosixPath(relative(baseDir, filePath));
    const name = basename(filePath);
    const filePathPosix = toPosixPath(filePath);
    const isSkillFile = name === "SKILL.md";
    const parentDir = isSkillFile ? dirname(filePath) : undefined;
    const parentRel = isSkillFile ? toPosixPath(relative(baseDir, parentDir)) : undefined;
    const parentName = isSkillFile ? basename(parentDir) : undefined;
    const parentDirPosix = isSkillFile ? toPosixPath(parentDir) : undefined;
    const normalizedPattern = toPosixPath(pattern);
    const matches = candidate => posix.matchesGlob(candidate, normalizedPattern);
    if (matches(rel) || matches(name) || matches(filePathPosix)) return true;
    if (!isSkillFile) return false;
    return matches(parentRel) || matches(parentName) || matches(parentDirPosix);
}

function normalizeExactPattern(pattern) {
    const normalized = pattern.startsWith("./") || pattern.startsWith(".\\") ? pattern.slice(2) : pattern;
    return toPosixPath(normalized);
}

function matchesExactPattern(filePath, patterns, baseDir) {
    if (patterns.length === 0) return false;
    const rel = toPosixPath(relative(baseDir, filePath));
    const filePathPosix = toPosixPath(filePath);
    const isSkillFile = basename(filePath) === "SKILL.md";
    const parentDir = isSkillFile ? dirname(filePath) : undefined;
    const parentRel = isSkillFile ? toPosixPath(relative(baseDir, parentDir)) : undefined;
    const parentDirPosix = isSkillFile ? toPosixPath(parentDir) : undefined;
    return patterns.some((pattern) => {
        const normalized = normalizeExactPattern(pattern);
        if (normalized === rel || normalized === filePathPosix) return true;
        if (!isSkillFile) return false;
        return normalized === parentRel || normalized === parentDirPosix;
    });
}

function applyPatterns(paths, patterns, baseDir) {
    const includes = [];
    const excludes = [];
    const forceIncludes = [];
    const forceExcludes = [];
    for (const pattern of patterns) {
        if (pattern.startsWith("+")) forceIncludes.push(pattern.slice(1));
        else if (pattern.startsWith("-")) forceExcludes.push(pattern.slice(1));
        else if (pattern.startsWith("!")) excludes.push(pattern.slice(1));
        else includes.push(pattern);
    }
    let result = includes.length === 0
        ? [...paths]
        : paths.filter((path) => includes.some((pattern) => matchesPattern(path, pattern, baseDir)));
    if (excludes.length > 0) {
        result = result.filter((path) => !excludes.some((pattern) => matchesPattern(path, pattern, baseDir)));
    }
    if (forceIncludes.length > 0) {
        for (const path of paths) {
            if (!result.includes(path) && matchesExactPattern(path, forceIncludes, baseDir)) result.push(path);
        }
    }
    if (forceExcludes.length > 0) {
        result = result.filter((path) => !matchesExactPattern(path, forceExcludes, baseDir));
    }
    return new Set(result);
}
function findGitRepoRoot(startDir) {
    let dir = resolve(startDir);
    while (true) {
        if (existsSync(join(dir, ".git"))) return dir;
        const parent = dirname(dir);
        if (parent === dir) return null;
        dir = parent;
    }
}

function collectAncestorAgentsSkillDirs(startDir) {
    const skillDirs = [];
    const resolvedStart = resolve(startDir);
    const gitRepoRoot = findGitRepoRoot(resolvedStart);
    let dir = resolvedStart;
    while (true) {
        skillDirs.push(join(dir, ".agents", "skills"));
        if (gitRepoRoot && dir === gitRepoRoot) break;
        const parent = dirname(dir);
        if (parent === dir) break;
        dir = parent;
    }
    return skillDirs;
}

function getOverridePatterns(entries) {
    return entries.filter((pattern) => pattern.startsWith("!") || pattern.startsWith("+") || pattern.startsWith("-"));
}

function resourcePrecedenceRank(metadata) {
    if (metadata.source === "builtin") return 5;
    if (metadata.origin === "package") return 4;
    const base = metadata.scope === "project" ? 0 : 2;
    return base + (metadata.source === "local" ? 0 : 1);
}

export class DefaultPackageManager {
    constructor(options) {
        this.cwd = resolveInput(options.cwd);
        this.agentDir = resolveInput(options.agentDir);
        this.settingsManager = options.settingsManager;
        this.builtinExtensions = options.builtinExtensions ?? [];
        this.globalNpmRoot = undefined;
        this.globalNpmRootCommandKey = undefined;
        this.progressCallback = undefined;
    }

    setProgressCallback(callback) {
        this.progressCallback = callback;
    }

    emitProgress(event) {
        this.progressCallback?.(event);
    }

    async withProgress(action, source, message, operation) {
        this.emitProgress({type: "start", action, source, message});
        try {
            await operation();
            this.emitProgress({type: "complete", action, source});
        } catch (error) {
            this.emitProgress({
                type: "error",
                action,
                source,
                message: error instanceof Error ? error.message : String(error),
            });
            throw error;
        }
    }

    globalSettings() {
        return this.settingsManager.getGlobalSettings() ?? {};
    }

    projectSettings() {
        return this.settingsManager.getProjectSettings() ?? {};
    }

    sourceString(pkg) {
        return typeof pkg === "string" ? pkg : pkg.source;
    }

    getBaseDirForScope(scope) {
        if (scope === "project") {
            this.assertProjectTrustedForScope(scope);
            return join(this.cwd, CONFIG_DIR_NAME);
        }
        if (scope === "user") return this.agentDir;
        return this.cwd;
    }

    assertProjectTrustedForScope(scope) {
        if (scope === "project" && !this.settingsManager.isProjectTrusted()) {
            throw new Error("Project is not trusted; refusing to access project package storage");
        }
    }

    parseSource(source) {
        if (source.startsWith("npm:")) {
            const spec = source.slice("npm:".length).trim();
            const {name, version} = parseNpmSpec(spec);
            return {
                type: "npm",
                spec,
                name,
                version,
                range: version ? validRange(version) ?? undefined : undefined,
                pinned: validVersion(version) !== null,
            };
        }
        const git = parseGitSource(source);
        if (git) return git;
        return {type: "local", path: source};
    }

    getPackageIdentity(source, scope) {
        const parsed = this.parseSource(source);
        if (parsed.type === "npm") return `npm:${parsed.name}`;
        if (parsed.type === "git") return `git:${parsed.host}/${parsed.path}`;
        if (scope) return `local:${this.resolvePathFromBase(parsed.path, this.getBaseDirForScope(scope))}`;
        return `local:${this.resolvePath(parsed.path)}`;
    }

    resolvePath(input) {
        return resolveInput(input, this.cwd);
    }

    resolvePathFromBase(input, baseDir) {
        return resolveInput(input, baseDir);
    }

    getNpmCommand() {
        const configured = this.settingsManager.getNpmCommand();
        if (!configured || configured.length === 0) return {command: "npm", args: []};
        const [command, ...args] = configured;
        if (!command) throw new Error("Invalid npmCommand: first array entry must be a non-empty command");
        return {command, args};
    }

    getPackageManagerName() {
        const npm = this.getNpmCommand();
        const normalize = (command) => basename(command).replace(/\.(cmd|exe)$/i, "");
        const supported = new Set(["npm", "pnpm", "bun"]);
        const direct = normalize(npm.command);
        const separator = npm.args.lastIndexOf("--");
        if (separator >= 0) {
            const wrapped = npm.args[separator + 1];
            return wrapped ? normalize(wrapped) : direct;
        }
        if (supported.has(direct)) return direct;
        const wrapped = [...new Set(npm.args.map(normalize).filter((command) => supported.has(command)))];
        if (wrapped.length > 1) throw new Error(`Ambiguous npmCommand package managers: ${wrapped.join(", ")}`);
        return wrapped[0] ?? direct;
    }

    getGitDependencyInstallArgs() {
        switch (this.getPackageManagerName()) {
            case "bun": return ["install", "--omit=dev", "--omit=peer"];
            case "pnpm": return ["install", "--prod", "--config.auto-install-peers=false",
                "--config.strict-peer-dependencies=false", "--config.strict-dep-builds=false"];
            case "npm": return ["install", "--omit=dev", "--legacy-peer-deps"];
            default: return ["install"];
        }
    }

    getNpmInstallArgs(specs, installRoot) {
        switch (this.getPackageManagerName()) {
            case "bun": return ["install", ...specs, "--cwd", installRoot, "--omit=peer"];
            case "pnpm": return ["install", ...specs, "--prefix", installRoot,
                "--config.auto-install-peers=false", "--config.strict-peer-dependencies=false",
                "--config.strict-dep-builds=false"];
            default: return ["install", ...specs, "--prefix", installRoot, "--legacy-peer-deps"];
        }
    }

    runCommand(command, args, options = {}) {
        return new Promise((resolvePromise, reject) => {
            let child;
            try {
                child = spawn(command, args, {
                    cwd: options.cwd ?? this.cwd,
                    env: commandEnv(command, options.env),
                    stdio: ["ignore", "pipe", "pipe"],
                });
            } catch (error) {
                reject(error);
                return;
            }
            let settled = false;
            const finish = (error) => {
                if (settled) return;
                settled = true;
                if (error) reject(error);
                else resolvePromise();
            };
            child.stdout?.resume();
            child.stderr?.resume();
            child.on("error", (error) => finish(error));
            child.on("exit", (code, signal) => {
                if (code === 0) finish();
                else if (signal) finish(new Error(`${command} ${args.join(" ")} terminated with signal ${signal}`));
                else finish(new Error(`${command} ${args.join(" ")} failed with code ${code ?? 1}`));
            });
        });
    }

    runCommandCapture(command, args, options = {}) {
        return new Promise((resolvePromise, reject) => {
            let child;
            try {
                child = spawn(command, args, {
                    cwd: options.cwd ?? this.cwd,
                    env: commandEnv(command, options.env),
                    stdio: ["ignore", "pipe", "pipe"],
                });
            } catch (error) {
                reject(error);
                return;
            }
            let settled = false;
            let stdout = "";
            let stderr = "";
            let timeout;
            const finish = (error, value) => {
                if (settled) return;
                settled = true;
                if (timeout) clearTimeout(timeout);
                if (error) reject(error);
                else resolvePromise(value);
            };
            child.stdout?.on("data", (chunk) => {
                stdout += chunk.toString();
            });
            child.stderr?.on("data", (chunk) => {
                stderr += chunk.toString();
            });
            child.on("error", (error) => finish(error));
            if (options.timeoutMs) {
                timeout = setTimeout(() => {
                    child.kill("SIGTERM");
                    finish(new Error(`${command} ${args.join(" ")} timed out after ${options.timeoutMs}ms`));
                }, options.timeoutMs);
            }
            // Resolve only after the stream closes; "exit" may fire while a
            // grandchild still holds the inherited stdout pipe open.
            child.on("close", (code, signal) => {
                if (code === 0) return finish(undefined, stdout);
                const detail = (stderr || stdout).trim();
                if (signal) return finish(new Error(`${command} ${args.join(" ")} terminated with signal ${signal}`));
                return finish(new Error(`${command} ${args.join(" ")} failed with code ${code ?? 1}${detail ? `: ${detail}` : ""}`));
            });
        });
    }

    runCommandSync(command, args, options = {}) {
        const result = spawnSync(command, args, {
            cwd: options.cwd ?? this.cwd,
            env: commandEnv(command, options.env),
            encoding: "utf8",
            stdio: ["ignore", "pipe", "pipe"],
        });
        if (result.error) throw result.error;
        if (result.status !== 0) {
            const detail = (result.stderr || result.stdout || "").trim();
            throw new Error(`Failed to run ${command} ${args.join(" ")}: ${detail || `code ${result.status}`}`);
        }
        return (result.stdout || result.stderr || "").trim();
    }

    async runNpmCommand(args, options) {
        const npm = this.getNpmCommand();
        await this.runCommand(npm.command, [...npm.args, ...args], options);
    }

    runNpmCommandSync(args) {
        const npm = this.getNpmCommand();
        return this.runCommandSync(npm.command, [...npm.args, ...args]);
    }

    ensureGitIgnore(dir) {
        mkdirSync(dir, {recursive: true});
        const ignorePath = join(dir, ".gitignore");
        if (!existsSync(ignorePath)) writeFileSync(ignorePath, "*\n!.gitignore\n", "utf8");
    }

    ensureNpmProject(installRoot) {
        mkdirSync(installRoot, {recursive: true});
        this.ensureGitIgnore(installRoot);
        const packageJsonPath = join(installRoot, "package.json");
        if (!existsSync(packageJsonPath)) {
            writeFileSync(packageJsonPath, JSON.stringify({name: "pi-extensions", private: true}, null, 2), "utf8");
        }
    }

    getTemporaryDir(prefix, suffix, ref) {
        return getTemporaryDir(this.agentDir, prefix, suffix, ref);
    }

    getNpmInstallRoot(scope, temporary) {
        if (temporary) return this.getTemporaryDir("npm");
        if (scope === "project") {
            this.assertProjectTrustedForScope(scope);
            return join(this.cwd, CONFIG_DIR_NAME, "npm");
        }
        return join(this.agentDir, "npm");
    }

    getManagedNpmInstallPath(source, scope) {
        if (scope === "temporary") return join(this.getTemporaryDir("npm"), "node_modules", source.name);
        if (scope === "project") {
            this.assertProjectTrustedForScope(scope);
            return join(this.cwd, CONFIG_DIR_NAME, "npm", "node_modules", source.name);
        }
        return join(this.agentDir, "npm", "node_modules", source.name);
    }

    getGlobalNpmRoot() {
        const npm = this.getNpmCommand();
        const commandKey = [npm.command, ...npm.args].join("\0");
        if (this.globalNpmRoot && this.globalNpmRootCommandKey === commandKey) return this.globalNpmRoot;
        if (this.getPackageManagerName() === "bun") {
            const binDir = this.runNpmCommandSync(["pm", "bin", "-g"]).trim();
            this.globalNpmRoot = join(dirname(binDir), "install", "global", "node_modules");
        } else {
            this.globalNpmRoot = this.runNpmCommandSync(["root", "-g"]).trim();
        }
        this.globalNpmRootCommandKey = commandKey;
        return this.globalNpmRoot;
    }

    getPnpmGlobalPackagePath(packageName) {
        if (this.getPackageManagerName() !== "pnpm") return undefined;
        const output = this.runNpmCommandSync(["list", "-g", "--depth", "0", "--json"]);
        const entries = JSON.parse(output);
        for (const entry of entries) {
            const path = entry.dependencies?.[packageName]?.path;
            if (path) return path;
        }
        return undefined;
    }

    getLegacyGlobalNpmInstallPath(source) {
        try {
            return this.getPnpmGlobalPackagePath(source.name) ?? join(this.getGlobalNpmRoot(), source.name);
        } catch {
            return undefined;
        }
    }

    getNpmInstallPath(source, scope) {
        const managed = this.getManagedNpmInstallPath(source, scope);
        if (scope !== "user" || existsSync(managed)) return managed;
        const legacy = this.getLegacyGlobalNpmInstallPath(source);
        return legacy && existsSync(legacy) ? legacy : managed;
    }

    getGitInstallRoot(scope) {
        if (scope === "temporary") return undefined;
        if (scope === "project") {
            this.assertProjectTrustedForScope(scope);
            return join(this.cwd, CONFIG_DIR_NAME, "git");
        }
        return join(this.agentDir, "git");
    }

    getGitInstallPath(source, scope) {
        if (scope === "temporary") return this.getTemporaryDir(`git-${source.host}`, source.path, source.ref);
        const root = this.getGitInstallRoot(scope);
        if (!root) throw new Error("Missing git install root");
        return resolveManagedPath(root, source.host, source.path);
    }

    getInstalledPath(source, scope = "user") {
        const parsed = this.parseSource(source);
        if (parsed.type === "npm") {
            const path = this.getNpmInstallPath(parsed, scope);
            return existsSync(path) ? path : undefined;
        }
        if (parsed.type === "git") {
            const path = this.getGitInstallPath(parsed, scope);
            return existsSync(path) ? path : undefined;
        }
        if (parsed.type === "local") {
            const path = this.resolvePathFromBase(parsed.path, this.getBaseDirForScope(scope));
            return existsSync(path) ? path : undefined;
        }
        return undefined;
    }

    normalizePackageSourceForSettings(source, scope) {
        const parsed = this.parseSource(source);
        if (parsed.type !== "local") return source;
        const baseDir = this.getBaseDirForScope(scope);
        const resolved = this.resolvePath(parsed.path);
        return relative(baseDir, resolved) || ".";
    }

    getSourceMatchKeyForInput(source) {
        const parsed = this.parseSource(source);
        if (parsed.type === "npm") return `npm:${parsed.name}`;
        if (parsed.type === "git") return `git:${parsed.host}/${parsed.path}`;
        return `local:${this.resolvePath(parsed.path)}`;
    }

    getSourceMatchKeyForSettings(source, scope) {
        const parsed = this.parseSource(source);
        if (parsed.type === "npm") return `npm:${parsed.name}`;
        if (parsed.type === "git") return `git:${parsed.host}/${parsed.path}`;
        return `local:${this.resolvePathFromBase(parsed.path, this.getBaseDirForScope(scope))}`;
    }

    packageSourcesMatch(existing, inputSource, scope) {
        return this.getSourceMatchKeyForSettings(this.sourceString(existing), scope)
            === this.getSourceMatchKeyForInput(inputSource);
    }

    addSourceToSettings(source, options = {}) {
        const scope = options.local ? "project" : "user";
        const current = scope === "project" ? this.projectSettings() : this.globalSettings();
        const packages = current.packages ?? [];
        const normalized = this.normalizePackageSourceForSettings(source, scope);
        const index = packages.findIndex((existing) => this.packageSourcesMatch(existing, source, scope));
        if (index !== -1) {
            const existing = packages[index];
            if (this.sourceString(existing) === normalized) return false;
            const next = [...packages];
            next[index] = typeof existing === "string" ? normalized : {...existing, source: normalized};
            if (scope === "project") this.settingsManager.setProjectPackages(next);
            else this.settingsManager.setPackages(next);
            return true;
        }
        const next = [...packages, normalized];
        if (scope === "project") this.settingsManager.setProjectPackages(next);
        else this.settingsManager.setPackages(next);
        return true;
    }

    removeSourceFromSettings(source, options = {}) {
        const scope = options.local ? "project" : "user";
        const current = scope === "project" ? this.projectSettings() : this.globalSettings();
        const packages = current.packages ?? [];
        const next = packages.filter((existing) => !this.packageSourcesMatch(existing, source, scope));
        if (next.length === packages.length) return false;
        if (scope === "project") this.settingsManager.setProjectPackages(next);
        else this.settingsManager.setPackages(next);
        return true;
    }

    listConfiguredPackages() {
        const configured = [];
        for (const pkg of this.globalSettings().packages ?? []) {
            const source = this.sourceString(pkg);
            configured.push({source, scope: "user", filtered: typeof pkg === "object",
                installedPath: this.getInstalledPath(source, "user")});
        }
        for (const pkg of this.projectSettings().packages ?? []) {
            const source = this.sourceString(pkg);
            configured.push({source, scope: "project", filtered: typeof pkg === "object",
                installedPath: this.getInstalledPath(source, "project")});
        }
        return configured;
    }

    async installNpm(source, scope, temporary) {
        const root = this.getNpmInstallRoot(scope, temporary);
        this.ensureNpmProject(root);
        await this.runNpmCommand(this.getNpmInstallArgs([source.spec], root));
    }

    async uninstallNpm(source, scope) {
        const root = this.getNpmInstallRoot(scope, false);
        if (!existsSync(root)) return;
        const name = this.getPackageManagerName();
        if (name === "bun") {
            await this.runNpmCommand(["uninstall", source.name, "--cwd", root]);
            return;
        }
        const args = ["uninstall", source.name, "--prefix", root];
        if (name !== "pnpm") args.push("--legacy-peer-deps");
        await this.runNpmCommand(args);
    }

    gitUpdateMarkerPath(targetDir) {
        return join(dirname(targetDir), `.${basename(targetDir)}.pi-update-incomplete`);
    }

    hasMissingGitDependencies(targetDir) {
        const packageJsonPath = join(targetDir, "package.json");
        if (!existsSync(packageJsonPath)) return false;
        try {
            const manifest = JSON.parse(stripBom(readFileSync(packageJsonPath, "utf8")));
            if (!isRecord(manifest.dependencies)) return false;
            const nodeModules = resolve(targetDir, "node_modules");
            return Object.keys(manifest.dependencies).some((name) => {
                const dependency = resolve(nodeModules, name);
                if (!dependency.startsWith(`${nodeModules}${sep}`)) return false;
                return !existsSync(dependency);
            });
        } catch {
            return false;
        }
    }

    async repairMissingGitDependencies(targetDir) {
        if (!this.hasMissingGitDependencies(targetDir)) return;
        await this.runNpmCommand(this.getGitDependencyInstallArgs(), {cwd: targetDir});
    }

    async cleanAndInstallGitDependencies(targetDir, markerPath) {
        try {
            await this.runCommand("git", ["clean", "-fdx"], {cwd: targetDir});
        } catch (error) {
            await this.repairMissingGitDependencies(targetDir).catch(() => {});
            throw error;
        }
        if (existsSync(join(targetDir, "package.json"))) {
            await this.runNpmCommand(this.getGitDependencyInstallArgs(), {cwd: targetDir});
        }
        rmSync(markerPath, {force: true});
    }

    // Without its own `.git`, git would act on whatever repository contains the
    // directory and reset the user's work.
    assertGitCheckout(targetDir) {
        if (!existsSync(join(targetDir, ".git"))) {
            throw new Error(`Expected a managed Git checkout: ${targetDir}`);
        }
    }

    async ensureGitRef(targetDir, fetchArgs, ref) {
        await this.runCommand("git", fetchArgs, {cwd: targetDir});
        const localHead = await this.runCommandCapture("git", ["rev-parse", "HEAD"],
            {cwd: targetDir, timeoutMs: NETWORK_TIMEOUT_MS});
        const commitRef = `${ref}^{commit}`;
        const targetHead = await this.runCommandCapture("git", ["rev-parse", commitRef],
            {cwd: targetDir, timeoutMs: NETWORK_TIMEOUT_MS});
        const marker = this.gitUpdateMarkerPath(targetDir);
        if (localHead.trim() === targetHead.trim()) {
            if (existsSync(marker)) await this.cleanAndInstallGitDependencies(targetDir, marker);
            else await this.repairMissingGitDependencies(targetDir);
            return;
        }
        writeFileSync(marker, "", "utf8");
        await this.runCommand("git", ["reset", "--hard", commitRef], {cwd: targetDir});
        await this.cleanAndInstallGitDependencies(targetDir, marker);
    }

    async installGit(source, scope) {
        const targetDir = this.getGitInstallPath(source, scope);
        if (existsSync(targetDir)) {
            this.assertGitCheckout(targetDir);
            if (source.ref) {
                await this.ensureGitRef(targetDir, ["fetch", "origin", source.ref], "FETCH_HEAD");
                return;
            }
            const target = await this.getLocalGitUpdateTarget(targetDir);
            await this.ensureGitRef(targetDir, target.fetchArgs, target.ref);
            return;
        }
        const gitRoot = this.getGitInstallRoot(scope);
        if (gitRoot) this.ensureGitIgnore(gitRoot);
        mkdirSync(dirname(targetDir), {recursive: true});
        rmSync(this.gitUpdateMarkerPath(targetDir), {force: true});
        try {
            await this.runCommand("git", ["clone", source.repo, targetDir]);
            if (source.ref) await this.runCommand("git", ["checkout", source.ref], {cwd: targetDir});
            if (existsSync(join(targetDir, "package.json"))) {
                await this.runNpmCommand(this.getGitDependencyInstallArgs(), {cwd: targetDir});
            }
        } catch (error) {
            rmSync(targetDir, {recursive: true, force: true});
            this.pruneEmptyGitParents(targetDir, gitRoot);
            throw error;
        }
    }

    async updateGit(source, scope) {
        const targetDir = this.getGitInstallPath(source, scope);
        if (!existsSync(targetDir)) {
            await this.installGit(source, scope);
            return;
        }
        this.assertGitCheckout(targetDir);
        if (source.ref) {
            await this.ensureGitRef(targetDir, ["fetch", "origin", source.ref], "FETCH_HEAD");
            return;
        }
        const target = await this.getLocalGitUpdateTarget(targetDir);
        await this.ensureGitRef(targetDir, target.fetchArgs, target.ref);
    }

    removeGit(source, scope) {
        const targetDir = this.getGitInstallPath(source, scope);
        rmSync(targetDir, {recursive: true, force: true});
        rmSync(this.gitUpdateMarkerPath(targetDir), {force: true});
        this.pruneEmptyGitParents(targetDir, this.getGitInstallRoot(scope));
    }

    pruneEmptyGitParents(targetDir, installRoot) {
        if (!installRoot) return;
        const root = resolve(installRoot);
        let current = dirname(targetDir);
        while (current.startsWith(root) && current !== root) {
            if (!existsSync(current)) {
                current = dirname(current);
                continue;
            }
            try {
                if (readdirSync(current).length > 0) break;
                rmSync(current, {recursive: true, force: true});
            } catch {
                break;
            }
            current = dirname(current);
        }
    }

    async getLocalGitUpdateTarget(installedPath) {
        try {
            const upstream = await this.runCommandCapture("git", ["rev-parse", "--abbrev-ref", "@{upstream}"],
                {cwd: installedPath, timeoutMs: NETWORK_TIMEOUT_MS});
            const trimmed = upstream.trim();
            if (!trimmed.startsWith("origin/")) throw new Error(`Unsupported upstream remote: ${trimmed}`);
            const branch = trimmed.slice("origin/".length);
            if (!branch) throw new Error("Missing upstream branch name");
            const head = await this.runCommandCapture("git", ["rev-parse", "@{upstream}"],
                {cwd: installedPath, timeoutMs: NETWORK_TIMEOUT_MS});
            return {ref: "@{upstream}", head, fetchArgs: ["fetch", "--prune", "--no-tags", "origin",
                `+refs/heads/${branch}:refs/remotes/origin/${branch}`]};
        } catch {
            await this.runCommand("git", ["remote", "set-head", "origin", "-a"], {cwd: installedPath}).catch(() => {});
            const head = await this.runCommandCapture("git", ["rev-parse", "origin/HEAD"],
                {cwd: installedPath, timeoutMs: NETWORK_TIMEOUT_MS});
            const originHeadRef = await this.runCommandCapture("git", ["symbolic-ref", "refs/remotes/origin/HEAD"],
                {cwd: installedPath, timeoutMs: NETWORK_TIMEOUT_MS}).catch(() => "");
            const branch = originHeadRef.trim().replace(/^refs\/remotes\/origin\//, "");
            if (branch) {
                return {ref: "origin/HEAD", head, fetchArgs: ["fetch", "--prune", "--no-tags", "origin",
                    `+refs/heads/${branch}:refs/remotes/origin/${branch}`]};
            }
            return {ref: "origin/HEAD", head, fetchArgs: ["fetch", "--prune", "--no-tags", "origin",
                "+HEAD:refs/remotes/origin/HEAD"]};
        }
    }

    async getGitUpstreamRef(installedPath) {
        try {
            const upstream = await this.runCommandCapture("git", ["rev-parse", "--abbrev-ref", "@{upstream}"],
                {cwd: installedPath, timeoutMs: NETWORK_TIMEOUT_MS});
            const trimmed = upstream.trim();
            if (!trimmed.startsWith("origin/")) return undefined;
            const branch = trimmed.slice("origin/".length);
            return branch ? `refs/heads/${branch}` : undefined;
        } catch {
            return undefined;
        }
    }

    runGitRemoteCommand(installedPath, args) {
        return this.runCommandCapture("git", args, {cwd: installedPath, timeoutMs: NETWORK_TIMEOUT_MS,
            env: {GIT_TERMINAL_PROMPT: "0"}});
    }

    async getRemoteGitHead(installedPath) {
        const upstreamRef = await this.getGitUpstreamRef(installedPath);
        if (upstreamRef) {
            const remoteHead = await this.runGitRemoteCommand(installedPath, ["ls-remote", "origin", upstreamRef]);
            const match = remoteHead.match(/^([0-9a-f]{40})\s+/m);
            if (match?.[1]) return match[1];
        }
        const remoteHead = await this.runGitRemoteCommand(installedPath, ["ls-remote", "origin", "HEAD"]);
        const match = remoteHead.match(/^([0-9a-f]{40})\s+HEAD$/m);
        if (!match?.[1]) throw new Error("Failed to determine remote HEAD");
        return match[1];
    }

    async gitHasAvailableUpdate(installedPath) {
        if (isOfflineModeEnabled()) return false;
        try {
            const localHead = await this.runCommandCapture("git", ["rev-parse", "HEAD"],
                {cwd: installedPath, timeoutMs: NETWORK_TIMEOUT_MS});
            const remoteHead = await this.getRemoteGitHead(installedPath);
            return localHead.trim() !== remoteHead.trim();
        } catch {
            return false;
        }
    }

    getInstalledNpmVersion(installedPath) {
        const packageJsonPath = join(installedPath, "package.json");
        if (!existsSync(packageJsonPath)) return undefined;
        try {
            return JSON.parse(stripBom(readFileSync(packageJsonPath, "utf8"))).version;
        } catch {
            return undefined;
        }
    }

    async installedNpmMatchesConfiguredVersion(source, installedPath) {
        const installedVersion = this.getInstalledNpmVersion(installedPath);
        if (!installedVersion) return false;
        return source.range ? satisfies(installedVersion, source.range) : true;
    }

    async getLatestNpmVersion(packageSpec, range) {
        const npm = this.getNpmCommand();
        const stdout = await this.runCommandCapture(npm.command,
            [...npm.args, "view", packageSpec, "version", "--json"],
            {cwd: this.cwd, timeoutMs: NETWORK_TIMEOUT_MS});
        const raw = stdout.trim();
        if (!raw) throw new Error("Empty response from npm view");
        const parsed = JSON.parse(raw);
        if (typeof parsed === "string") return parsed;
        if (Array.isArray(parsed)) {
            const versions = parsed.filter((value) => typeof value === "string" && value.length > 0);
            const latest = range ? maxSatisfying(versions, range)
                : [...versions].sort((left, right) => compareVersions(right, left))[0];
            if (latest) return latest;
        }
        throw new Error("Unexpected response from npm view");
    }

    async npmHasAvailableUpdate(source, installedPath) {
        if (isOfflineModeEnabled()) return false;
        const installedVersion = this.getInstalledNpmVersion(installedPath);
        if (!installedVersion) return false;
        try {
            const target = await this.getLatestNpmVersion(source.version ? source.spec : source.name, source.range);
            return compareVersions(target, installedVersion) > 0;
        } catch {
            return false;
        }
    }

    async shouldUpdateNpmSource(source, scope) {
        const installedPath = this.getManagedNpmInstallPath(source, scope);
        const installedVersion = existsSync(installedPath) ? this.getInstalledNpmVersion(installedPath) : undefined;
        if (!installedVersion) return true;
        try {
            const target = await this.getLatestNpmVersion(source.version ? source.spec : source.name, source.range);
            return compareVersions(target, installedVersion) > 0;
        } catch {
            return true;
        }
    }

    async runWithConcurrency(tasks, limit) {
        if (tasks.length === 0) return [];
        const results = new Array(tasks.length);
        let next = 0;
        const workers = Array.from({length: Math.max(1, Math.min(limit, tasks.length))}, async () => {
            while (true) {
                const index = next;
                next += 1;
                if (index >= tasks.length) return;
                results[index] = await tasks[index]();
            }
        });
        await Promise.all(workers);
        return results;
    }

    async updateNpmBatch(sources, scope) {
        if (sources.length === 0) return;
        const specs = sources.map((entry) => entry.parsed.version
            ? entry.parsed.spec : `${entry.parsed.name}@latest`);
        const sourceLabel = sources.length === 1 ? sources[0].source : `${scope} npm packages`;
        const message = sources.length === 1
            ? `Updating ${sources[0].source}...` : `Updating ${scope} npm packages...`;
        await this.withProgress("update", sourceLabel, message, async () => {
            const root = this.getNpmInstallRoot(scope, false);
            this.ensureNpmProject(root);
            await this.runNpmCommand(this.getNpmInstallArgs(specs, root));
        });
    }

    async updateConfiguredSources(sources) {
        if (isOfflineModeEnabled() || sources.length === 0) return;
        const npmCandidates = [];
        const gitCandidates = [];
        for (const entry of sources) {
            const parsed = this.parseSource(entry.source);
            if (parsed.type === "npm") {
                if (!parsed.pinned) npmCandidates.push({...entry, parsed});
            } else if (parsed.type === "git") {
                gitCandidates.push({...entry, parsed});
            }
        }
        const checks = await this.runWithConcurrency(npmCandidates.map((entry) => async () => ({
            entry, shouldUpdate: await this.shouldUpdateNpmSource(entry.parsed, entry.scope),
        })), UPDATE_CHECK_CONCURRENCY);
        const user = [];
        const project = [];
        for (const result of checks) {
            if (!result.shouldUpdate) continue;
            (result.entry.scope === "user" ? user : project).push(result.entry);
        }
        const tasks = [];
        if (user.length > 0) tasks.push(this.updateNpmBatch(user, "user"));
        if (project.length > 0) tasks.push(this.updateNpmBatch(project, "project"));
        if (gitCandidates.length > 0) {
            tasks.push(this.runWithConcurrency(gitCandidates.map((entry) => async () =>
                this.withProgress("update", entry.source, `Updating ${entry.source}...`, async () => {
                    await this.updateGit(entry.parsed, entry.scope);
                })), GIT_UPDATE_CONCURRENCY).then(() => {}));
        }
        await Promise.all(tasks);
    }

    findSuggestedConfiguredSource(source, configuredPackages) {
        const trimmed = source.trim();
        const suggestions = new Set();
        for (const pkg of configuredPackages) {
            const sourceString = this.sourceString(pkg);
            const parsed = this.parseSource(sourceString);
            if (parsed.type === "npm") {
                if (trimmed === parsed.name || trimmed === parsed.spec) suggestions.add(sourceString);
            } else if (parsed.type === "git") {
                const shorthand = `${parsed.host}/${parsed.path}`;
                const withRef = parsed.ref ? `${shorthand}@${parsed.ref}` : undefined;
                if (trimmed === shorthand || (withRef && trimmed === withRef)) suggestions.add(sourceString);
            }
        }
        return suggestions.values().next().value;
    }

    dedupePackages(packages) {
        const result = [];
        const seen = new Map();
        for (const entry of packages) {
            const identity = this.getPackageIdentity(this.sourceString(entry.pkg), entry.scope);
            const index = seen.get(identity);
            if (index === undefined) {
                seen.set(identity, result.length);
                result.push(entry);
                continue;
            }
            const existing = result[index];
            if (existing?.scope === "project" && entry.scope === "user") {
                if (typeof existing.pkg === "object" && existing.pkg.autoload === false) result.push(entry);
            } else if (entry.scope === "project") {
                result[index] = entry;
            }
        }
        return result;
    }

    async checkForAvailableUpdates() {
        if (isOfflineModeEnabled()) return [];
        const all = [];
        for (const pkg of this.projectSettings().packages ?? []) all.push({pkg, scope: "project"});
        for (const pkg of this.globalSettings().packages ?? []) all.push({pkg, scope: "user"});
        const checks = this.dedupePackages(all)
            .filter((entry) => entry.scope !== "temporary")
            .map((entry) => async () => {
                const source = this.sourceString(entry.pkg);
                const parsed = this.parseSource(source);
                if (parsed.type === "local" || parsed.pinned) return undefined;
                if (parsed.type === "npm") {
                    const installedPath = this.getNpmInstallPath(parsed, entry.scope);
                    if (!existsSync(installedPath)) return undefined;
                    if (!(await this.npmHasAvailableUpdate(parsed, installedPath))) return undefined;
                    return {source, displayName: parsed.name, type: "npm", scope: entry.scope};
                }
                const installedPath = this.getGitInstallPath(parsed, entry.scope);
                if (!existsSync(installedPath)) return undefined;
                if (!(await this.gitHasAvailableUpdate(installedPath))) return undefined;
                return {source, displayName: `${parsed.host}/${parsed.path}`, type: "git", scope: entry.scope};
            });
        const results = await this.runWithConcurrency(checks, UPDATE_CHECK_CONCURRENCY);
        return results.filter((result) => result !== undefined);
    }

    async install(source, options = {}) {
        const parsed = this.parseSource(source);
        const scope = options.local ? "project" : "user";
        this.assertProjectTrustedForScope(scope);
        await this.withProgress("install", source, `Installing ${source}...`, async () => {
            if (parsed.type === "npm") return this.installNpm(parsed, scope, false);
            if (parsed.type === "git") return this.installGit(parsed, scope);
            if (parsed.type === "local") {
                const resolved = this.resolvePath(parsed.path);
                if (!existsSync(resolved)) throw new Error(`Path does not exist: ${resolved}`);
                return undefined;
            }
            throw new Error(`Unsupported install source: ${source}`);
        });
    }

    async installAndPersist(source, options = {}) {
        await this.install(source, options);
        this.addSourceToSettings(source, options);
    }

    async remove(source, options = {}) {
        const parsed = this.parseSource(source);
        const scope = options.local ? "project" : "user";
        this.assertProjectTrustedForScope(scope);
        await this.withProgress("remove", source, `Removing ${source}...`, async () => {
            if (parsed.type === "npm") return this.uninstallNpm(parsed, scope);
            if (parsed.type === "git") return this.removeGit(parsed, scope);
            if (parsed.type === "local") return undefined;
            throw new Error(`Unsupported remove source: ${source}`);
        });
    }

    async removeAndPersist(source, options = {}) {
        await this.remove(source, options);
        return this.removeSourceFromSettings(source, options);
    }

    async update(source) {
        const identity = source ? this.getPackageIdentity(source) : undefined;
        let matched = false;
        const updateSources = [];
        for (const pkg of this.globalSettings().packages ?? []) {
            const sourceString = this.sourceString(pkg);
            if (identity && this.getPackageIdentity(sourceString, "user") !== identity) continue;
            matched = true;
            updateSources.push({source: sourceString, scope: "user"});
        }
        for (const pkg of this.projectSettings().packages ?? []) {
            const sourceString = this.sourceString(pkg);
            if (identity && this.getPackageIdentity(sourceString, "project") !== identity) continue;
            matched = true;
            updateSources.push({source: sourceString, scope: "project"});
        }
        if (source && !matched) {
            const suggestion = this.findSuggestedConfiguredSource(source,
                [...(this.globalSettings().packages ?? []), ...(this.projectSettings().packages ?? [])]);
            throw new Error(suggestion
                ? `No matching package found for ${source}. Did you mean ${suggestion}?`
                : `No matching package found for ${source}`);
        }
        await this.updateConfiguredSources(updateSources);
    }

    createAccumulator() {
        return {extensions: new Map(), skills: new Map(), prompts: new Map(), themes: new Map()};
    }

    getTargetMap(accumulator, resourceType) {
        const target = accumulator[resourceType];
        if (!target) throw new Error(`Unknown resource type: ${resourceType}`);
        return target;
    }

    addResource(map, path, metadata, enabled) {
        if (!path || map.has(path)) return;
        map.set(path, {metadata, enabled});
    }

    addManifestEntries(entries, root, resourceType, target, metadata) {
        if (!entries) return;
        const files = collectFilesFromManifestEntries(entries, root, resourceType);
        const patterns = entries.filter(isOverridePattern);
        const enabled = applyPatterns(files, patterns, root);
        for (const file of files) {
            if (enabled.has(file)) this.addResource(target, file, metadata, true);
        }
    }

    applyPackageFilter(packageRoot, userPatterns, resourceType, target, metadata) {
        const files = collectManifestFiles(packageRoot, resourceType);
        if (userPatterns.length === 0) {
            for (const file of files) this.addResource(target, file, metadata, false);
            return;
        }
        const enabled = applyPatterns(files, userPatterns, packageRoot);
        for (const file of files) this.addResource(target, file, metadata, enabled.has(file));
    }

    applyPackageDeltaFilter(packageRoot, userPatterns, resourceType, target, metadata) {
        if (userPatterns.length === 0) return;
        const files = collectManifestFiles(packageRoot, resourceType);
        const enabled = new Map();
        for (const pattern of userPatterns) {
            const targetPattern = pattern.slice(
                pattern.startsWith("+") || pattern.startsWith("-") || pattern.startsWith("!") ? 1 : 0);
            const isEnabled = !pattern.startsWith("-") && !pattern.startsWith("!");
            const exact = pattern.startsWith("+") || pattern.startsWith("-");
            for (const file of files) {
                const matches = exact
                    ? matchesExactPattern(file, [targetPattern], packageRoot)
                    : matchesPattern(file, targetPattern, packageRoot);
                if (matches) enabled.set(file, isEnabled);
            }
        }
        for (const [file, isEnabled] of enabled) this.addResource(target, file, metadata, isEnabled);
    }

    collectDefaultResources(packageRoot, resourceType, target, metadata) {
        const manifest = readManifest(join(packageRoot, "package.json"));
        const entries = manifest?.[resourceType];
        if (entries) {
            this.addManifestEntries(entries, packageRoot, resourceType, target, metadata);
            return;
        }
        const dir = join(packageRoot, resourceType);
        if (!existsSync(dir)) return;
        for (const file of collectResourceFiles(dir, resourceType)) this.addResource(target, file, metadata, true);
    }

    collectPackageResources(packageRoot, accumulator, filter, metadata) {
        if (filter) {
            for (const resourceType of RESOURCE_TYPES) {
                const target = this.getTargetMap(accumulator, resourceType);
                const patterns = filter[resourceType];
                if (filter.autoload === false) {
                    this.applyPackageDeltaFilter(packageRoot, patterns ?? [], resourceType, target, metadata);
                } else if (patterns !== undefined) {
                    this.applyPackageFilter(packageRoot, patterns, resourceType, target, metadata);
                } else {
                    this.collectDefaultResources(packageRoot, resourceType, target, metadata);
                }
            }
            return true;
        }
        const manifest = readManifest(join(packageRoot, "package.json"));
        if (manifest) {
            for (const resourceType of RESOURCE_TYPES) {
                this.addManifestEntries(manifest[resourceType], packageRoot, resourceType,
                    this.getTargetMap(accumulator, resourceType), metadata);
            }
            return true;
        }
        let hasAnyDir = false;
        for (const resourceType of RESOURCE_TYPES) {
            const dir = join(packageRoot, resourceType);
            if (!existsSync(dir)) continue;
            for (const file of collectResourceFiles(dir, resourceType)) {
                this.addResource(this.getTargetMap(accumulator, resourceType), file, metadata, true);
            }
            hasAnyDir = true;
        }
        return hasAnyDir;
    }

    resolveLocalExtensionSource(source, accumulator, filter, metadata, baseDir) {
        const resolved = this.resolvePathFromBase(source.path, baseDir);
        const stats = safeStat(resolved);
        if (!stats) return;
        try {
            if (stats.isFile()) {
                metadata.baseDir = dirname(resolved);
                this.addResource(accumulator.extensions, resolved, metadata, true);
                return;
            }
            if (stats.isDirectory()) {
                metadata.baseDir = resolved;
                metadata.packageRoot = resolved;
                if (!this.collectPackageResources(resolved, accumulator, filter, metadata)) {
                    this.addResource(accumulator.extensions, resolved, metadata, true);
                }
            }
        } catch {
            // Ignore unreadable local sources.
        }
    }

    resolveLocalEntries(entries, resourceType, target, metadata, baseDir) {
        if (entries.length === 0) return;
        const plain = entries.filter((entry) => !isOverridePattern(entry));
        const patterns = entries.filter(isOverridePattern);
        const paths = plain.map((entry) => this.resolvePathFromBase(entry, baseDir));
        const files = collectFilesFromPaths(paths, resourceType);
        const enabled = applyPatterns(files, patterns, baseDir);
        for (const file of files) this.addResource(target, file, metadata, enabled.has(file));
    }

    isEnabledByOverrides(path, overrides, baseDir) {
        const patterns = getOverridePatterns(overrides);
        if (patterns.length === 0) return true;
        const enabled = applyPatterns([path], patterns, baseDir);
        return enabled.has(path);
    }

    overrideState(path, overrides, baseDir) {
        let state;
        for (const pattern of getOverridePatterns(overrides)) {
            const exact = pattern.startsWith("+") || pattern.startsWith("-");
            const target = pattern.slice(1);
            const enabled = !pattern.startsWith("-") && !pattern.startsWith("!");
            if (exact ? matchesExactPattern(path, [target], baseDir) : matchesPattern(path, target, baseDir)) {
                state = enabled;
            }
        }
        return state;
    }

    addAutoDiscoveredResources(accumulator, globalSettings, projectSettings, globalBaseDir, projectBaseDir) {
        const userMetadata = {source: "auto", scope: "user", origin: "top-level", baseDir: globalBaseDir};
        const projectMetadata = {source: "auto", scope: "project", origin: "top-level", baseDir: projectBaseDir};
        const dirs = (baseDir) => ({
            extensions: join(baseDir, "extensions"),
            skills: join(baseDir, "skills"),
            prompts: join(baseDir, "prompts"),
            themes: join(baseDir, "themes"),
        });
        const userDirs = dirs(globalBaseDir);
        const projectDirs = dirs(projectBaseDir);
        const add = (resourceType, paths, metadata, overrides, baseDir) => {
            const target = this.getTargetMap(accumulator, resourceType);
            for (const path of paths) this.addResource(target, path, metadata,
                this.isEnabledByOverrides(path, overrides, baseDir));
        };
        const userOverrides = (type) => globalSettings[type] ?? [];
        const projectOverrides = (type) => projectSettings[type] ?? [];
        const userAgentsSkillsDir = join(getHomeDir(), ".agents", "skills");
        const projectTrusted = this.settingsManager.isProjectTrusted();
        const projectAgentsSkillDirs = projectTrusted
            ? collectAncestorAgentsSkillDirs(this.cwd)
                .filter((dir) => resolve(dir) !== resolve(userAgentsSkillsDir))
            : [];
        if (projectTrusted) {
            add("extensions", collectAutoExtensionEntries(projectDirs.extensions), projectMetadata,
                projectOverrides("extensions"), projectBaseDir);
            add("skills", collectSkillEntries(projectDirs.skills, "pi"), projectMetadata,
                projectOverrides("skills"), projectBaseDir);
        }
        for (const agentsSkillsDir of projectAgentsSkillDirs) {
            const agentsBaseDir = dirname(agentsSkillsDir);
            add("skills", collectSkillEntries(agentsSkillsDir, "agents"),
                {...projectMetadata, baseDir: agentsBaseDir},
                projectOverrides("skills"), agentsBaseDir);
        }
        if (projectTrusted) {
            add("prompts", collectFiles(projectDirs.prompts, /\.md$/), projectMetadata,
                projectOverrides("prompts"), projectBaseDir);
            add("themes", collectFiles(projectDirs.themes, /\.json$/), projectMetadata,
                projectOverrides("themes"), projectBaseDir);
        }
        add("extensions", collectAutoExtensionEntries(userDirs.extensions), userMetadata,
            userOverrides("extensions"), globalBaseDir);
        add("skills", collectSkillEntries(userDirs.skills, "pi"), userMetadata,
            userOverrides("skills"), globalBaseDir);
        const userAgentsBaseDir = dirname(userAgentsSkillsDir);
        add("skills", collectSkillEntries(userAgentsSkillsDir, "agents"),
            {...userMetadata, baseDir: userAgentsBaseDir},
            userOverrides("skills"), userAgentsBaseDir);
        add("prompts", collectFiles(userDirs.prompts, /\.md$/), userMetadata,
            userOverrides("prompts"), globalBaseDir);
        add("themes", collectFiles(userDirs.themes, /\.json$/), userMetadata,
            userOverrides("themes"), globalBaseDir);
    }

    findAutoloadDeltaBase(pkg, scope, sources) {
        if (scope !== "project" || typeof pkg !== "object" || pkg.autoload !== false) return undefined;
        const identity = this.getPackageIdentity(pkg.source, scope);
        const userEntry = sources.find((entry) => entry.scope === "user"
            && this.getPackageIdentity(this.sourceString(entry.pkg), "user") === identity);
        return userEntry ? {source: this.sourceString(userEntry.pkg), scope: "user"} : undefined;
    }

    async resolvePackageSources(sources, accumulator, onMissing) {
        for (const entry of sources) {
            const sourceString = this.sourceString(entry.pkg);
            const filter = typeof entry.pkg === "object" ? entry.pkg : undefined;
            const delta = this.findAutoloadDeltaBase(entry.pkg, entry.scope, sources);
            const resolvedSource = delta?.source ?? sourceString;
            const resolvedScope = delta?.scope ?? entry.scope;
            const parsed = this.parseSource(resolvedSource);
            const metadata = {source: sourceString, scope: entry.scope, origin: "package"};

            if (parsed.type === "local") {
                this.resolveLocalExtensionSource(parsed, accumulator, filter, metadata,
                    this.getBaseDirForScope(resolvedScope));
                continue;
            }

            const installMissing = async () => {
                if (isOfflineModeEnabled()) return false;
                if (!onMissing) {
                    await this.installParsedSource(parsed, resolvedScope);
                    return true;
                }
                const action = await onMissing(resolvedSource);
                if (action === "skip") return false;
                if (action === "error") throw new Error(`Missing source: ${resolvedSource}`);
                await this.installParsedSource(parsed, resolvedScope);
                return true;
            };

            if (parsed.type === "npm") {
                let installedPath = this.getNpmInstallPath(parsed, resolvedScope);
                const needsInstall = !existsSync(installedPath)
                    || !(await this.installedNpmMatchesConfiguredVersion(parsed, installedPath));
                if (needsInstall) {
                    if (!(await installMissing())) continue;
                    installedPath = this.getNpmInstallPath(parsed, resolvedScope);
                }
                metadata.baseDir = installedPath;
                metadata.packageRoot = installedPath;
                this.collectPackageResources(installedPath, accumulator, filter, metadata);
                continue;
            }

            if (parsed.type === "git") {
                const installedPath = this.getGitInstallPath(parsed, resolvedScope);
                if (!existsSync(installedPath)) {
                    if (!(await installMissing())) continue;
                } else if (resolvedScope === "temporary" && !parsed.pinned && !isOfflineModeEnabled()) {
                    try {
                        await this.updateGit(parsed, resolvedScope);
                    } catch {
                        // Keep the cached checkout when a refresh fails.
                    }
                }
                metadata.baseDir = installedPath;
                metadata.packageRoot = installedPath;
                this.collectPackageResources(installedPath, accumulator, filter, metadata);
            }
        }
    }

    async installParsedSource(parsed, scope) {
        if (parsed.type === "npm") return this.installNpm(parsed, scope, scope === "temporary");
        if (parsed.type === "git") return this.installGit(parsed, scope);
        return undefined;
    }

    toResolvedPaths(accumulator) {
        const mapToResolved = (entries) => {
            const resolved = Array.from(entries.entries()).map(([path, value]) => ({
                path, enabled: value.enabled, metadata: value.metadata,
            }));
            resolved.sort((left, right) => resourcePrecedenceRank(left.metadata) - resourcePrecedenceRank(right.metadata));
            const seen = new Set();
            return resolved.filter((entry) => {
                let canonicalPath = entry.path;
                try {
                    canonicalPath = realpathSync(entry.path);
                } catch {
                    // Keep the unresolved path.
                }
                if (seen.has(canonicalPath)) return false;
                seen.add(canonicalPath);
                return true;
            });
        };
        return {
            extensions: mapToResolved(accumulator.extensions),
            skills: mapToResolved(accumulator.skills),
            prompts: mapToResolved(accumulator.prompts),
            themes: mapToResolved(accumulator.themes),
        };
    }

    async resolve(onMissing) {
        const accumulator = this.createAccumulator();
        const globalSettings = this.globalSettings();
        const projectSettings = this.projectSettings();
        const allPackages = [];
        for (const pkg of projectSettings.packages ?? []) allPackages.push({pkg, scope: "project"});
        for (const pkg of globalSettings.packages ?? []) allPackages.push({pkg, scope: "user"});
        await this.resolvePackageSources(this.dedupePackages(allPackages), accumulator, onMissing);
        const globalBaseDir = this.agentDir;
        const projectBaseDir = join(this.cwd, CONFIG_DIR_NAME);
        for (const resourceType of RESOURCE_TYPES) {
            const target = this.getTargetMap(accumulator, resourceType);
            this.resolveLocalEntries(projectSettings[resourceType] ?? [], resourceType, target,
                {source: "local", scope: "project", origin: "top-level"}, projectBaseDir);
            this.resolveLocalEntries(globalSettings[resourceType] ?? [], resourceType, target,
                {source: "local", scope: "user", origin: "top-level"}, globalBaseDir);
        }
        this.addAutoDiscoveredResources(accumulator, globalSettings, projectSettings, globalBaseDir, projectBaseDir);
        const builtinPrefix = "builtin:";
        for (const name of this.builtinExtensions) {
            const path = `${builtinPrefix}${name}`;
            const projectEnabled = this.overrideState(path, projectSettings.extensions ?? [], projectBaseDir);
            this.addResource(accumulator.extensions, path,
                {source: "builtin", scope: projectEnabled === undefined ? "user" : "project", origin: "top-level"},
                projectEnabled ?? this.isEnabledByOverrides(path, globalSettings.extensions ?? [], globalBaseDir));
        }
        return this.toResolvedPaths(accumulator);
    }

    async resolveExtensionSources(sources, options = {}) {
        const accumulator = this.createAccumulator();
        const scope = options.temporary ? "temporary" : options.local ? "project" : "user";
        const builtinPrefix = "builtin:";
        for (const source of sources.filter((value) => value.startsWith(builtinPrefix))) {
            this.addResource(accumulator.extensions, source, {source: "builtin", scope, origin: "top-level"}, true);
        }
        const packageSources = sources.filter((source) => !source.startsWith(builtinPrefix))
            .map((source) => ({pkg: source, scope}));
        await this.resolvePackageSources(packageSources, accumulator);
        return this.toResolvedPaths(accumulator);
    }
}
