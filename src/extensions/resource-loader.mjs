// Public DefaultResourceLoader / SettingsManager / ExtensionRunner surface for
// extensions. Ported from Pi 1.0.0 core/resource-loader.ts and its surrounding
// modules. Resource discovery and package resolution use the production
// DefaultPackageManager port in package-manager.mjs.
import {existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, statSync, writeFileSync} from "node:fs";
import {homedir} from "node:os";
import {basename, dirname, isAbsolute, join, resolve as nodeResolve, sep} from "node:path";
import {fileURLToPath, pathToFileURL} from "node:url";

const CONFIG_DIR_NAME = ".pi";
const BUILTIN_PATH_PREFIX = "builtin:";
const UNICODE_SPACES = /[\u00A0\u2000-\u200A\u202F\u205F\u3000]/g;

const packageManagerModule = globalThis[Symbol.for("pi-port.package-manager")];
const DefaultPackageManager = packageManagerModule?.DefaultPackageManager;
const createIgnoreMatcher = packageManagerModule?.createIgnoreMatcher;
const addIgnoreRules = packageManagerModule?.addIgnoreRules;
const ignoreMatches = packageManagerModule?.ignoreMatches;

function normalizePath(input, options = {}) {
    let normalized = options.trim ? String(input).trim() : String(input);
    if (options.normalizeUnicodeSpaces) normalized = normalized.replace(UNICODE_SPACES, " ");
    if (options.expandTilde ?? true) {
        const home = options.homeDir ?? homedir();
        if (normalized === "~") return home;
        if (normalized.startsWith("~/")) return join(home, normalized.slice(2));
    }
    if (/^file:\/\//.test(normalized)) return fileURLToPath(normalized);
    return normalized;
}

function resolvePath(input, baseDir = process.cwd(), options = {}) {
    const normalized = normalizePath(input, options);
    const normalizedBaseDir = normalizePath(baseDir);
    return isAbsolute(normalized) ? nodeResolve(normalized) : nodeResolve(normalizedBaseDir, normalized);
}

function canonicalizePath(path) {
    try {
        return realpathSync(path);
    } catch {
        return path;
    }
}

function stripBom(content) {
    return content.startsWith("\uFEFF") ? content.slice(1) : content;
}

function toPosixPath(path) {
    return path.split(sep).join("/");
}

function isUnderPath(target, root) {
    const normalizedRoot = nodeResolve(root);
    if (nodeResolve(target) === normalizedRoot) return true;
    const prefix = normalizedRoot.endsWith(sep) ? normalizedRoot : `${normalizedRoot}${sep}`;
    return nodeResolve(target).startsWith(prefix);
}

function pathRelative(root, path) {
    const prefix = root.endsWith(sep) ? root : `${root}${sep}`;
    return path.startsWith(prefix) ? path.slice(prefix.length) : path;
}

function getSyntheticPathSource(path) {
    if (path.startsWith(BUILTIN_PATH_PREFIX)) return "builtin";
    if (path.startsWith("<") && path.endsWith(">")) return path.slice(1, -1).split(":")[0] || "temporary";
    return undefined;
}

function isSyntheticPath(path) {
    return path.startsWith(BUILTIN_PATH_PREFIX) || path.startsWith("<");
}

function createSourceInfo(path, metadata) {
    return {
        path,
        source: metadata.source,
        scope: metadata.scope,
        origin: metadata.origin,
        baseDir: metadata.baseDir,
    };
}

function createSyntheticSourceInfo(path, options) {
    return {
        path,
        source: options.source,
        scope: options.scope ?? "temporary",
        origin: options.origin ?? "top-level",
        baseDir: options.baseDir,
    };
}

function isLocalPath(value) {
    const trimmed = String(value).trim();
    return !(
        trimmed.startsWith("npm:") ||
        trimmed.startsWith("git:") ||
        trimmed.startsWith("github:") ||
        trimmed.startsWith("http:") ||
        trimmed.startsWith("https:") ||
        trimmed.startsWith("ssh:") ||
        trimmed.startsWith("builtin:")
    );
}

function findGitPaths(cwd) {
    let dir = cwd;
    while (true) {
        const gitPath = join(dir, ".git");
        if (existsSync(gitPath)) {
            try {
                const stat = statSync(gitPath);
                if (stat.isFile()) {
                    const content = readFileSync(gitPath, "utf8").trim();
                    if (content.startsWith("gitdir: ")) {
                        const gitDir = nodeResolve(dir, content.slice(8).trim());
                        const headPath = join(gitDir, "HEAD");
                        if (!existsSync(headPath)) return null;
                        const commonDirPath = join(gitDir, "commondir");
                        const commonGitDir = existsSync(commonDirPath)
                            ? nodeResolve(gitDir, readFileSync(commonDirPath, "utf8").trim())
                            : gitDir;
                        return {repoDir: dir, commonGitDir, headPath};
                    }
                } else if (stat.isDirectory()) {
                    const headPath = join(gitPath, "HEAD");
                    if (!existsSync(headPath)) return null;
                    return {repoDir: dir, commonGitDir: gitPath, headPath};
                }
            } catch {
                return null;
            }
        }
        const parent = dirname(dir);
        if (parent === dir) return null;
        dir = parent;
    }
}

// ---------------------------------------------------------------------------
// Frontmatter (YAML subset matching the shapes Pi resources use).
// ---------------------------------------------------------------------------

function yamlError(message, line, column, source) {
    const location = `at line ${line}, column ${column}`;
    const marker = `${String(source).split("\n")[line - 1] ?? ""}\n${" ".repeat(Math.max(0, column - 1))}^`;
    return new Error(`YAMLParseError: ${message} ${location}:\n\n${marker}\n`);
}

function parseYamlScalar(raw, lineNumber, source) {
    const value = raw.trim();
    if (value === "") return undefined;
    if (value.startsWith("\"")) {
        try {
            return JSON.parse(value);
        } catch {
            throw yamlError("Unterminated double quoted string", lineNumber, 1, source);
        }
    }
    if (value.startsWith("'") && value.endsWith("'")) return value.slice(1, -1).replaceAll("''", "'");
    if (value === "true") return true;
    if (value === "false") return false;
    if (value === "null" || value === "~") return null;
    if (/^-?\d+(?:\.\d+)?$/.test(value)) return Number(value);
    const colon = value.indexOf(": ");
    if (colon >= 0) {
        const column = (String(source).split("\n")[lineNumber - 1] ?? "").indexOf(value) + 1;
        throw yamlError("Nested mappings are not allowed in compact mappings", lineNumber, column, source);
    }
    const comment = value.indexOf(" #");
    return (comment >= 0 ? value.slice(0, comment) : value).trim();
}

function parseYamlMapping(text) {
    const normalized = String(text).replace(/\r\n/g, "\n").replace(/\r/g, "\n");
    const result = {};
    const lines = normalized.split("\n");
    for (let index = 0; index < lines.length; index += 1) {
        const line = lines[index];
        if (!line.trim() || line.trimStart().startsWith("#")) continue;
        if (/^\s/.test(line)) continue;
        const match = /^([^:#][^:]*):(?:[ \t]*(.*))?$/.exec(line);
        if (!match) {
            throw yamlError("Implicit keys need to be on a single line", index + 1, 1, normalized);
        }
        const key = match[1].trim();
        const raw = match[2] ?? "";
        result[key] = parseYamlScalar(raw, index + 1, normalized);
    }
    return result;
}

function parseFrontmatter(content) {
    const normalized = String(content).replace(/\r\n/g, "\n").replace(/\r/g, "\n");
    const clean = stripBom(normalized);
    if (!clean.startsWith("---")) return {frontmatter: {}, body: clean};
    const endIndex = clean.indexOf("\n---", 3);
    if (endIndex === -1) return {frontmatter: {}, body: clean};
    const yamlString = clean.slice(4, endIndex);
    return {
        frontmatter: parseYamlMapping(yamlString) ?? {},
        body: clean.slice(endIndex + 4).trim(),
    };
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

function deepMergeSettings(base, override) {
    const result = {...base};
    for (const [key, value] of Object.entries(override ?? {})) {
        const existing = result[key];
        if (
            value && typeof value === "object" && !Array.isArray(value) &&
            existing && typeof existing === "object" && !Array.isArray(existing)
        ) {
            result[key] = deepMergeSettings(existing, value);
        } else {
            result[key] = value;
        }
    }
    return result;
}

function readSettingsFile(path) {
    if (!existsSync(path)) return {};
    const content = readFileSync(path, "utf8");
    const parsed = JSON.parse(stripBom(content));
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed : {};
}

class SettingsManager {
    constructor(options) {
        this.cwd = options.cwd;
        this.agentDir = options.agentDir;
        this.globalPath = options.globalPath;
        this.projectPath = options.projectPath;
        this.inMemory = options.inMemory === true;
        this.projectTrusted = options.projectTrusted ?? true;
        this.globalSettings = options.globalSettings ?? {};
        this.projectSettings = options.projectSettings ?? {};
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
    }

    static create(cwd, agentDir = join(homedir(), CONFIG_DIR_NAME), options = {}) {
        const resolvedCwd = resolvePath(cwd);
        const resolvedAgentDir = resolvePath(agentDir);
        const projectTrusted = options.projectTrusted ?? true;
        const globalPath = join(resolvedAgentDir, "settings.json");
        const projectPath = join(resolvedCwd, CONFIG_DIR_NAME, "settings.json");
        let globalSettings = {};
        let projectSettings = {};
        try {
            globalSettings = readSettingsFile(globalPath);
        } catch {}
        if (projectTrusted) {
            try {
                projectSettings = readSettingsFile(projectPath);
            } catch {}
        }
        return new SettingsManager({
            cwd: resolvedCwd, agentDir: resolvedAgentDir, globalPath, projectPath,
            globalSettings, projectSettings, projectTrusted,
        });
    }

    static inMemory(settings = {}, options = {}) {
        return new SettingsManager({
            cwd: options.cwd ?? process.cwd(),
            agentDir: options.agentDir ?? join(homedir(), CONFIG_DIR_NAME),
            globalPath: undefined,
            projectPath: undefined,
            inMemory: true,
            projectTrusted: options.projectTrusted ?? true,
            globalSettings: structuredClone(settings),
            projectSettings: {},
        });
    }

    getSettings() {
        return structuredClone(this.settings);
    }

    getGlobalSettings() {
        return structuredClone(this.globalSettings);
    }

    getProjectSettings() {
        return structuredClone(this.projectSettings);
    }

    isProjectTrusted() {
        return this.projectTrusted;
    }

    setProjectTrusted(trusted) {
        if (this.projectTrusted === trusted) return;
        this.projectTrusted = trusted;
        if (!trusted) {
            this.projectSettings = {};
            this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
            return;
        }
        try {
            this.projectSettings = readSettingsFile(this.projectPath);
        } catch {
            this.projectSettings = {};
        }
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
    }

    async reload() {
        if (!this.inMemory) {
            try {
                this.globalSettings = readSettingsFile(this.globalPath);
            } catch {}
            if (this.projectTrusted) {
                try {
                    this.projectSettings = readSettingsFile(this.projectPath);
                } catch {
                    this.projectSettings = {};
                }
            } else {
                this.projectSettings = {};
            }
        }
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
    }

    save() {
        if (this.inMemory || !this.globalPath) return;
        mkdirSync(dirname(this.globalPath), {recursive: true});
        writeFileSync(this.globalPath, JSON.stringify(this.globalSettings, null, 2));
    }

    saveProject() {
        if (this.inMemory || !this.projectPath || !this.projectTrusted) return;
        mkdirSync(dirname(this.projectPath), {recursive: true});
        writeFileSync(this.projectPath, JSON.stringify(this.projectSettings, null, 2));
    }

    getNpmCommand() {
        return this.settings.npmCommand;
    }

    getPackages() {
        return [...(this.settings.packages ?? [])];
    }

    setPackages(packages) {
        this.globalSettings.packages = [...packages];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.save();
    }

    setProjectPackages(packages) {
        this.projectSettings.packages = [...packages];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.saveProject();
    }

    getExtensionPaths() {
        return [...(this.settings.extensions ?? [])];
    }

    setExtensionPaths(paths) {
        this.globalSettings.extensions = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.save();
    }

    setProjectExtensionPaths(paths) {
        this.projectSettings.extensions = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.saveProject();
    }

    getSkillPaths() {
        return [...(this.settings.skills ?? [])];
    }

    setSkillPaths(paths) {
        this.globalSettings.skills = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.save();
    }

    setProjectSkillPaths(paths) {
        this.projectSettings.skills = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.saveProject();
    }

    getPromptTemplatePaths() {
        return [...(this.settings.prompts ?? [])];
    }

    setPromptTemplatePaths(paths) {
        this.globalSettings.prompts = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.save();
    }

    setProjectPromptTemplatePaths(paths) {
        this.projectSettings.prompts = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.saveProject();
    }

    getThemePaths() {
        return [...(this.settings.themes ?? [])];
    }

    setThemePaths(paths) {
        this.globalSettings.themes = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.save();
    }

    setProjectThemePaths(paths) {
        this.projectSettings.themes = [...paths];
        this.settings = deepMergeSettings(this.globalSettings, this.projectSettings);
        this.saveProject();
    }

    getTerminalCapabilityOverrides() {
        return {};
    }
}

// ---------------------------------------------------------------------------
// Skills
// ---------------------------------------------------------------------------

function createSkillSourceInfo(filePath, baseDir, source) {
    switch (source) {
        case "user":
            return createSyntheticSourceInfo(filePath, {source: "local", scope: "user", baseDir});
        case "project":
            return createSyntheticSourceInfo(filePath, {source: "local", scope: "project", baseDir});
        case "path":
            return createSyntheticSourceInfo(filePath, {source: "local", baseDir});
        default:
            return createSyntheticSourceInfo(filePath, {source, baseDir});
    }
}

function validateSkillName(name) {
    const errors = [];
    if (name.length > 64) errors.push(`name exceeds 64 characters (${name.length})`);
    if (!/^[a-z0-9-]+$/.test(name)) errors.push("name contains invalid characters (must be lowercase a-z, 0-9, hyphens only)");
    if (name.startsWith("-") || name.endsWith("-")) errors.push("name must not start or end with a hyphen");
    if (name.includes("--")) errors.push("name must not contain consecutive hyphens");
    return errors;
}

function validateSkillDescription(description) {
    const errors = [];
    if (typeof description !== "string" || description.trim() === "") errors.push("description is required");
    else if (description.length > 1024) errors.push(`description exceeds 1024 characters (${description.length})`);
    return errors;
}

function loadSkillFromFile(filePath, source) {
    const diagnostics = [];
    const isDeclaredSkill = basename(filePath) === "SKILL.md";
    let rawContent;
    try {
        rawContent = readFileSync(filePath, "utf8");
    } catch (error) {
        diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to read skill file", path: filePath});
        return {skill: null, diagnostics};
    }
    let frontmatter;
    try {
        ({frontmatter} = parseFrontmatter(rawContent));
    } catch (error) {
        if (isDeclaredSkill) {
            diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to parse skill file", path: filePath});
        }
        return {skill: null, diagnostics};
    }
    const description = frontmatter.description;
    const hasDescription = typeof description === "string" && description.trim() !== "";
    if (!isDeclaredSkill && !hasDescription) return {skill: null, diagnostics};
    const skillDir = dirname(filePath);
    for (const error of validateSkillDescription(description)) diagnostics.push({type: "warning", message: error, path: filePath});
    const frontmatterName = typeof frontmatter.name === "string" ? frontmatter.name : undefined;
    const name = frontmatterName || basename(skillDir);
    for (const error of validateSkillName(name)) diagnostics.push({type: "warning", message: error, path: filePath});
    if (!hasDescription) return {skill: null, diagnostics};
    return {
        skill: {
            name,
            description,
            filePath,
            baseDir: skillDir,
            sourceInfo: createSkillSourceInfo(filePath, skillDir, source),
            disableModelInvocation: frontmatter["disable-model-invocation"] === true,
        },
        diagnostics,
    };
}

function loadSkillsFromDirInternal(dir, source, includeRootFiles, ignoreMatcher, rootDir) {
    const skills = [];
    const diagnostics = [];
    if (!existsSync(dir)) return {skills, diagnostics};
    const root = rootDir ?? dir;
    const ig = ignoreMatcher ?? (createIgnoreMatcher ? createIgnoreMatcher() : {rules: []});
    if (addIgnoreRules) addIgnoreRules(ig, dir, root);
    let entries;
    try {
        entries = readdirSync(dir, {withFileTypes: true});
    } catch {
        return {skills, diagnostics};
    }
    for (const entry of entries) {
        if (entry.name !== "SKILL.md") continue;
        const fullPath = join(dir, entry.name);
        let isFile = entry.isFile();
        if (entry.isSymbolicLink()) {
            try {
                isFile = statSync(fullPath).isFile();
            } catch {
                continue;
            }
        }
        const relPath = toPosixPath(pathRelative(root, fullPath));
        if (!isFile || (ignoreMatches && ignoreMatches(ig, relPath, false))) continue;
        const result = loadSkillFromFile(fullPath, source);
        if (result.skill) skills.push(result.skill);
        diagnostics.push(...result.diagnostics);
        return {skills, diagnostics};
    }
    for (const entry of entries) {
        if (entry.name.startsWith(".") || entry.name === "node_modules") continue;
        const fullPath = join(dir, entry.name);
        let isDirectory = entry.isDirectory();
        let isFile = entry.isFile();
        if (entry.isSymbolicLink()) {
            try {
                const stats = statSync(fullPath);
                isDirectory = stats.isDirectory();
                isFile = stats.isFile();
            } catch {
                continue;
            }
        }
        const relPath = toPosixPath(pathRelative(root, fullPath));
        if (ignoreMatches && ignoreMatches(ig, relPath, isDirectory)) continue;
        if (isDirectory) {
            const subResult = loadSkillsFromDirInternal(fullPath, source, false, ig, root);
            skills.push(...subResult.skills);
            diagnostics.push(...subResult.diagnostics);
            continue;
        }
        if (!isFile || !includeRootFiles || !entry.name.endsWith(".md")) continue;
        const result = loadSkillFromFile(fullPath, source);
        if (result.skill) skills.push(result.skill);
        diagnostics.push(...result.diagnostics);
    }
    return {skills, diagnostics};
}

function loadSkills(options) {
    const {agentDir, skillPaths, includeDefaults} = options;
    const resolvedCwd = resolvePath(options.cwd);
    const resolvedAgentDir = resolvePath(agentDir);
    const skillMap = new Map();
    const realPathSet = new Set();
    const allDiagnostics = [];
    const collisionDiagnostics = [];
    const addSkills = (result) => {
        allDiagnostics.push(...result.diagnostics);
        for (const skill of result.skills) {
            const realPath = canonicalizePath(skill.filePath);
            if (realPathSet.has(realPath)) continue;
            const existing = skillMap.get(skill.name);
            if (existing) {
                collisionDiagnostics.push({
                    type: "collision",
                    message: `name "${skill.name}" collision`,
                    path: skill.filePath,
                    collision: {
                        resourceType: "skill", name: skill.name,
                        winnerPath: existing.filePath, loserPath: skill.filePath,
                    },
                });
            } else {
                skillMap.set(skill.name, skill);
                realPathSet.add(realPath);
            }
        }
    };
    if (includeDefaults) {
        addSkills(loadSkillsFromDirInternal(join(resolvedAgentDir, "skills"), "user", true));
        addSkills(loadSkillsFromDirInternal(nodeResolve(resolvedCwd, CONFIG_DIR_NAME, "skills"), "project", true));
    }
    const userSkillsDir = join(resolvedAgentDir, "skills");
    const projectSkillsDir = nodeResolve(resolvedCwd, CONFIG_DIR_NAME, "skills");
    const getSource = (resolvedPath) => {
        if (!includeDefaults) {
            if (isUnderPath(resolvedPath, userSkillsDir)) return "user";
            if (isUnderPath(resolvedPath, projectSkillsDir)) return "project";
        }
        return "path";
    };
    for (const rawPath of skillPaths) {
        const resolvedPath = resolvePath(rawPath, resolvedCwd, {trim: true});
        if (!existsSync(resolvedPath)) {
            allDiagnostics.push({type: "warning", message: "skill path does not exist", path: resolvedPath});
            continue;
        }
        try {
            const stats = statSync(resolvedPath);
            const source = getSource(resolvedPath);
            if (stats.isDirectory()) {
                addSkills(loadSkillsFromDirInternal(resolvedPath, source, true));
            } else if (stats.isFile() && resolvedPath.endsWith(".md")) {
                const result = loadSkillFromFile(resolvedPath, source);
                if (result.skill) addSkills({skills: [result.skill], diagnostics: result.diagnostics});
                else allDiagnostics.push(...result.diagnostics);
            } else {
                allDiagnostics.push({type: "warning", message: "skill path is not a markdown file", path: resolvedPath});
            }
        } catch (error) {
            allDiagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to read skill path", path: resolvedPath});
        }
    }
    return {skills: Array.from(skillMap.values()), diagnostics: [...allDiagnostics, ...collisionDiagnostics]};
}

// ---------------------------------------------------------------------------
// Prompt templates
// ---------------------------------------------------------------------------

function loadTemplateFromFile(filePath, sourceInfo) {
    const diagnostics = [];
    let rawContent;
    try {
        rawContent = readFileSync(filePath, "utf8");
    } catch (error) {
        diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to read prompt template file", path: filePath});
        return {template: null, diagnostics};
    }
    let frontmatter;
    let body;
    try {
        ({frontmatter, body} = parseFrontmatter(rawContent));
    } catch (error) {
        diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to parse prompt template file", path: filePath});
        return {template: null, diagnostics};
    }
    const name = basename(filePath).replace(/\.md$/, "");
    let description = typeof frontmatter.description === "string" ? frontmatter.description : "";
    if (!description) {
        const firstLine = body.split("\n").find((line) => line.trim());
        if (firstLine) {
            description = firstLine.slice(0, 60);
            if (firstLine.length > 60) description += "...";
        }
    }
    const argumentHint = typeof frontmatter["argument-hint"] === "string" ? frontmatter["argument-hint"] : undefined;
    return {
        template: {
            name, description, ...(argumentHint && {argumentHint}), content: body, sourceInfo, filePath,
        },
        diagnostics,
    };
}

function loadTemplatesFromDir(dir, getSourceInfo) {
    const templates = [];
    const diagnostics = [];
    if (!existsSync(dir)) return {templates, diagnostics};
    let entries;
    try {
        entries = readdirSync(dir, {withFileTypes: true});
    } catch {
        return {templates, diagnostics};
    }
    for (const entry of entries) {
        const fullPath = join(dir, entry.name);
        let isFile = entry.isFile();
        if (entry.isSymbolicLink()) {
            try {
                isFile = statSync(fullPath).isFile();
            } catch {
                continue;
            }
        }
        if (isFile && entry.name.endsWith(".md")) {
            const result = loadTemplateFromFile(fullPath, getSourceInfo(fullPath));
            if (result.template) templates.push(result.template);
            diagnostics.push(...result.diagnostics);
        }
    }
    return {templates, diagnostics};
}

function loadPromptTemplates(options) {
    const resolvedCwd = resolvePath(options.cwd);
    const resolvedAgentDir = resolvePath(options.agentDir);
    const promptPaths = options.promptPaths;
    const includeDefaults = options.includeDefaults;
    const templates = [];
    const diagnostics = [];
    const addResult = (result) => {
        templates.push(...result.templates);
        diagnostics.push(...result.diagnostics);
    };
    const globalPromptsDir = join(resolvedAgentDir, "prompts");
    const projectPromptsDir = nodeResolve(resolvedCwd, CONFIG_DIR_NAME, "prompts");
    const getSourceInfo = (resolvedPath) => {
        if (isUnderPath(resolvedPath, globalPromptsDir)) {
            return createSyntheticSourceInfo(resolvedPath, {source: "local", scope: "user", baseDir: globalPromptsDir});
        }
        if (isUnderPath(resolvedPath, projectPromptsDir)) {
            return createSyntheticSourceInfo(resolvedPath, {source: "local", scope: "project", baseDir: projectPromptsDir});
        }
        return createSyntheticSourceInfo(resolvedPath, {
            source: "local",
            baseDir: statSync(resolvedPath).isDirectory() ? resolvedPath : dirname(resolvedPath),
        });
    };
    if (includeDefaults) {
        addResult(loadTemplatesFromDir(globalPromptsDir, getSourceInfo));
        addResult(loadTemplatesFromDir(projectPromptsDir, getSourceInfo));
    }
    for (const rawPath of promptPaths) {
        const resolvedPath = resolvePath(rawPath, resolvedCwd, {trim: true});
        if (!existsSync(resolvedPath)) continue;
        try {
            const stats = statSync(resolvedPath);
            if (stats.isDirectory()) {
                addResult(loadTemplatesFromDir(resolvedPath, getSourceInfo));
            } else if (stats.isFile() && resolvedPath.endsWith(".md")) {
                const result = loadTemplateFromFile(resolvedPath, getSourceInfo(resolvedPath));
                if (result.template) templates.push(result.template);
                diagnostics.push(...result.diagnostics);
            }
        } catch (error) {
            diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to read prompt template path", path: resolvedPath});
        }
    }
    return {templates, diagnostics};
}

// ---------------------------------------------------------------------------
// Themes
// ---------------------------------------------------------------------------

class Theme {
    constructor(colors, bgColors, colorMode, metadata = {}) {
        this.fgColors = colors;
        this.bgColors = bgColors;
        this.colorMode = colorMode;
        this.name = metadata.name;
        this.sourcePath = metadata.sourcePath;
        this.appearance = metadata.appearance;
        this.sourceInfo = undefined;
    }

    fg(_name, text) {
        return text;
    }

    bg(_name, text) {
        return text;
    }
}

function loadThemeFromPath(themePath) {
    const content = readFileSync(themePath, "utf8");
    let json;
    try {
        json = JSON.parse(stripBom(content));
    } catch (error) {
        throw new Error(`Failed to parse theme ${themePath}: ${error}`);
    }
    if (typeof json !== "object" || json === null || !("colors" in json)) {
        throw new Error(`Invalid theme "${themePath}": expected an object with a "colors" map.`);
    }
    return new Theme({}, {}, undefined, {name: json.name, sourcePath: themePath, appearance: json.appearance});
}

// ---------------------------------------------------------------------------
// Event bus
// ---------------------------------------------------------------------------

function createEventBus() {
    const listeners = new Map();
    return {
        on(channel, handler) {
            const list = listeners.get(channel) ?? [];
            list.push(handler);
            listeners.set(channel, list);
            return () => {
                const current = listeners.get(channel);
                if (!current) return;
                const index = current.indexOf(handler);
                if (index >= 0) current.splice(index, 1);
                if (current.length === 0) listeners.delete(channel);
            };
        },
        emit(channel, data) {
            for (const handler of listeners.get(channel) ?? []) handler(data);
        },
    };
}

// ---------------------------------------------------------------------------
// Extension loading
// ---------------------------------------------------------------------------

let extensionCacheGeneration = 0;
const extensionCache = new Map();

function clearExtensionCache() {
    extensionCache.clear();
    extensionCacheGeneration += 1;
}

function createExtensionRuntime() {
    const runtime = {
        sendMessage: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        sendUserMessage: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        appendEntry: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        setSessionName: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        getSessionName: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        setLabel: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        getActiveTools: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        getAllTools: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        getSettings: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        setActiveTools: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        refreshTools: () => {},
        getCommands: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        setModel: () => Promise.reject(new Error("Extension runtime not initialized")),
        getThinkingLevel: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        setThinkingLevel: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        flagValues: new Map(),
        pendingProviderRegistrations: [],
        pendingNativeProviderRegistrations: [],
        pendingVirtualModelRegistrations: [],
        createContext: () => {
            throw new Error("Extension runtime not initialized. Action methods cannot be called during extension loading.");
        },
        assertActive: () => {},
        invalidate: () => {},
        trackEventBusSubscription: (unsubscribe) => unsubscribe,
        registerProvider(name, config, extensionPath = "<unknown>") {
            runtime.pendingProviderRegistrations.push({name, config, extensionPath});
        },
        registerNativeProvider(provider, extensionPath = "<unknown>") {
            runtime.pendingNativeProviderRegistrations.push({provider, extensionPath});
        },
        unregisterProvider(name) {
            runtime.pendingProviderRegistrations = runtime.pendingProviderRegistrations.filter((registration) => registration.name !== name);
        },
        registerVirtualModel(definition, extensionPath = "<unknown>") {
            runtime.pendingVirtualModelRegistrations.push({definition, extensionPath});
        },
        unregisterVirtualModel(provider, id) {
            runtime.pendingVirtualModelRegistrations = runtime.pendingVirtualModelRegistrations.filter(
                ({definition}) => definition.provider !== provider || definition.id !== id,
            );
        },
    };
    return runtime;
}

function createExtension(extensionPath, resolvedPath) {
    const source = getSyntheticPathSource(extensionPath) ?? "local";
    const baseDir = isSyntheticPath(extensionPath) ? undefined : dirname(resolvedPath);
    return {
        path: extensionPath,
        resolvedPath,
        sourceInfo: createSyntheticSourceInfo(extensionPath, {source, baseDir}),
        handlers: new Map(),
        tools: new Map(),
        messageRenderers: new Map(),
        entryRenderers: new Map(),
        commands: new Map(),
        flags: new Map(),
        shortcuts: new Map(),
    };
}

function createExtensionAPI(extension, runtime, cwd, eventBus) {
    const pendingFlagValues = new Map();
    let state = "loading";
    const assertActive = () => {
        if (state === "failed") throw new Error(`Extension "${extension.path}" failed to load and its API is no longer active.`);
        runtime.assertActive?.();
    };
    const api = {
        on(event, handler) {
            assertActive();
            const handlers = extension.handlers.get(event) ?? [];
            handlers.push(handler);
            extension.handlers.set(event, handlers);
            return () => {
                const current = extension.handlers.get(event);
                if (!current) return;
                const index = current.indexOf(handler);
                if (index >= 0) current.splice(index, 1);
                if (current.length === 0) extension.handlers.delete(event);
            };
        },
        registerTool(tool) {
            assertActive();
            if (typeof tool.parameters !== "object" || tool.parameters === null || Array.isArray(tool.parameters)) {
                throw new Error(`Tool "${tool.name}" registered by extension "${extension.path}" must define an object parameter schema.`);
            }
            extension.tools.set(tool.name, {definition: tool, sourceInfo: extension.sourceInfo});
        },
        registerCommand(name, options) {
            assertActive();
            if (typeof name !== "string" || name.length === 0) {
                throw new Error(`Command registered by extension "${extension.path}" must have a non-empty string name. Use pi.registerCommand("name", { description, handler }).`);
            }
            if (typeof options?.handler !== "function") {
                throw new Error(`Command "/${name}" registered by extension "${extension.path}" must define handler().`);
            }
            extension.commands.set(name, {name, sourceInfo: extension.sourceInfo, ...options});
        },
        registerShortcut(shortcut, options) {
            assertActive();
            extension.shortcuts.set(shortcut, {shortcut, extensionPath: extension.path, ...options});
        },
        registerFlag(name, options) {
            assertActive();
            if (options.default !== undefined && typeof options.default !== options.type) {
                throw new Error(`Invalid default for flag "${name}": expected ${options.type}, got ${typeof options.default}`);
            }
            extension.flags.set(name, {name, extensionPath: extension.path, ...options});
            if (options.default !== undefined && !runtime.flagValues.has(name)) {
                if (state === "loading") {
                    if (!pendingFlagValues.has(name)) pendingFlagValues.set(name, options.default);
                } else {
                    runtime.flagValues.set(name, options.default);
                }
            }
        },
        registerMessageRenderer(customType, renderer) {
            assertActive();
            extension.messageRenderers.set(customType, renderer);
        },
        registerEntryRenderer(customType, renderer) {
            assertActive();
            extension.entryRenderers.set(customType, renderer);
        },
        registerMarkdownTransformer(transformer) {
            assertActive();
            extension.markdownTransformer = transformer;
        },
        getFlag(name) {
            assertActive();
            if (!extension.flags.has(name)) return undefined;
            return runtime.flagValues.has(name) ? runtime.flagValues.get(name) : pendingFlagValues.get(name);
        },
        sendMessage: (...args) => runtime.sendMessage(...args),
        sendUserMessage: (...args) => runtime.sendUserMessage(...args),
        appendEntry: (...args) => runtime.appendEntry(...args),
        setSessionName: (...args) => runtime.setSessionName(...args),
        getSessionName: (...args) => runtime.getSessionName(...args),
        setLabel: (...args) => runtime.setLabel(...args),
        getActiveTools: (...args) => runtime.getActiveTools(...args),
        getAllTools: (...args) => runtime.getAllTools(...args),
        getSettings: (...args) => runtime.getSettings(...args),
        setActiveTools: (...args) => runtime.setActiveTools(...args),
        getCommands: (...args) => runtime.getCommands(...args),
        setModel: (...args) => runtime.setModel(...args),
        getThinkingLevel: (...args) => runtime.getThinkingLevel(...args),
        setThinkingLevel: (...args) => runtime.setThinkingLevel(...args),
        registerProvider: (...args) => runtime.registerProvider(...args),
        unregisterProvider: (...args) => runtime.unregisterProvider(...args),
        registerVirtualModel: (...args) => runtime.registerVirtualModel(...args),
        unregisterVirtualModel: (...args) => runtime.unregisterVirtualModel(...args),
        events: {
            emit(channel, data) {
                assertActive();
                eventBus.emit(channel, data);
            },
            on(channel, handler) {
                assertActive();
                return eventBus.on(channel, handler);
            },
        },
    };
    return {
        api,
        commit: () => {
            if (state !== "loading") return;
            state = "active";
            for (const [name, value] of pendingFlagValues) {
                if (!runtime.flagValues.has(name)) runtime.flagValues.set(name, value);
            }
            pendingFlagValues.clear();
        },
        discard: () => {
            if (state === "loading") state = "failed";
        },
    };
}

async function loadExtensionModule(resolvedPath) {
    const cached = extensionCache.get(resolvedPath);
    if (cached !== undefined) return cached;
    const url = pathToFileURL(resolvedPath);
    url.search = `pi-resource-loader=${extensionCacheGeneration}`;
    const module = await import(url.href);
    const factory = module.default;
    if (typeof factory !== "function") return undefined;
    extensionCache.set(resolvedPath, factory);
    return factory;
}

async function initializeExtension(factory, extensionPath, resolvedPath, cwd, eventBus, runtime) {
    const extension = createExtension(extensionPath, resolvedPath);
    const load = createExtensionAPI(extension, runtime, cwd, eventBus);
    try {
        await factory(load.api);
        load.commit();
    } catch (error) {
        load.discard();
        throw error;
    }
    return extension;
}

async function loadExtension(extensionPath, cwd, eventBus, runtime) {
    const resolvedPath = resolvePath(extensionPath, cwd, {normalizeUnicodeSpaces: true});
    try {
        const factory = await loadExtensionModule(resolvedPath);
        if (!factory) return {extension: null, error: `Extension does not export a valid factory function: ${extensionPath}`};
        const extension = await initializeExtension(factory, extensionPath, resolvedPath, cwd, eventBus, runtime);
        return {extension, error: null};
    } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        return {extension: null, error: `Failed to load extension: ${message}`};
    }
}

async function loadExtensionFromFactory(factory, cwd, eventBus, runtime, extensionPath = "<inline>") {
    const resolvedCwd = resolvePath(cwd);
    return initializeExtension(factory, extensionPath, extensionPath, resolvedCwd, eventBus, runtime);
}

async function loadExtensionsInternal(paths, cwd, eventBus, runtime) {
    const extensions = [];
    const errors = [];
    const warnings = [];
    const resolvedEventBus = eventBus ?? createEventBus();
    const resolvedRuntime = runtime ?? createExtensionRuntime();
    const resolvedCwd = resolvePath(cwd);
    for (const extPath of paths) {
        const {extension, error} = await loadExtension(extPath, resolvedCwd, resolvedEventBus, resolvedRuntime);
        if (error) {
            errors.push({path: extPath, error});
            continue;
        }
        if (extension) extensions.push(extension);
    }
    return {extensions, errors, warnings, runtime: resolvedRuntime};
}

async function loadExtensions(paths, cwd, eventBus, runtime) {
    return loadExtensionsInternal(paths, cwd, eventBus, runtime);
}

async function loadExtensionsCached(paths, cwd, eventBus, runtime) {
    return loadExtensionsInternal(paths, cwd, eventBus, runtime);
}

function omitReplacedExtensions(extensions, warnings) {
    const names = (extension) => [
        ...[...extension.tools.keys()].map((name) => `tool:${name}`),
        ...[...extension.commands.keys()].map((name) => `command:${name}`),
        ...[...extension.flags.keys()].map((name) => `flag:${name}`),
    ];
    const taken = new Map(
        extensions
            .filter((extension) => !extension.replaceable)
            .flatMap((extension) => names(extension).map((name) => [name, extension])),
    );
    return extensions.filter((extension) => {
        if (!extension.replaceable) return true;
        const replacement = names(extension)
            .map((name) => ({name, extension: taken.get(name)}))
            .find((value) => value.extension !== undefined);
        if (!replacement) return true;
        if (extension.path.startsWith(BUILTIN_PATH_PREFIX)) {
            const builtinName = extension.path.slice(BUILTIN_PATH_PREFIX.length);
            const [kind, rawName] = replacement.name.split(":", 2);
            const registeredName = kind === "command" ? `/${rawName}` : kind === "flag" ? `--${rawName}` : rawName;
            warnings?.push({
                path: extension.path,
                warning: `Extension ${replacement.extension.path} registers ${kind} \`${registeredName}\`, so built-in extension \`${builtinName}\` was not loaded. To use \`${builtinName}\`, run \`pi config\` and make sure it is enabled under Built-in extensions, then disable or remove the existing extension. We recommend only having one or the other loaded at a time.`,
            });
        }
        return false;
    });
}

// ---------------------------------------------------------------------------
// ExtensionRunner (observation subset used by the public SDK suite)
// ---------------------------------------------------------------------------

class ExtensionRunner {
    constructor(extensions, runtime, cwd, sessionManager, modelRegistry) {
        this.extensions = extensions;
        this.runtime = runtime;
        this.cwd = cwd;
        this.sessionManager = sessionManager;
        this.modelRegistry = modelRegistry;
        this.commandDiagnostics = [];
    }

    getToolDefinition(toolName) {
        for (const extension of this.extensions) {
            const tool = extension.tools.get(toolName);
            if (tool) return tool.definition;
        }
        return undefined;
    }

    getFlags() {
        const allFlags = new Map();
        for (const extension of this.extensions) {
            for (const [name, flag] of extension.flags) if (!allFlags.has(name)) allFlags.set(name, flag);
        }
        return allFlags;
    }

    resolveRegisteredCommands() {
        const commands = [];
        const counts = new Map();
        for (const extension of this.extensions) {
            for (const command of extension.commands.values()) {
                commands.push(command);
                counts.set(command.name, (counts.get(command.name) ?? 0) + 1);
            }
        }
        const seen = new Map();
        const takenInvocationNames = new Set();
        return commands.map((command) => {
            const occurrence = (seen.get(command.name) ?? 0) + 1;
            seen.set(command.name, occurrence);
            let invocationName = (counts.get(command.name) ?? 0) > 1 ? `${command.name}:${occurrence}` : command.name;
            if (takenInvocationNames.has(invocationName)) {
                let suffix = occurrence;
                do {
                    suffix += 1;
                    invocationName = `${command.name}:${suffix}`;
                } while (takenInvocationNames.has(invocationName));
            }
            takenInvocationNames.add(invocationName);
            return {...command, invocationName};
        });
    }

    getRegisteredCommands() {
        this.commandDiagnostics = [];
        return this.resolveRegisteredCommands();
    }

    getCommandDiagnostics() {
        return this.commandDiagnostics;
    }

    getCommand(name) {
        return this.resolveRegisteredCommands().find((command) => command.invocationName === name);
    }

    getModelRegistry() {
        return this.modelRegistry;
    }
}

// ---------------------------------------------------------------------------
// Context files
// ---------------------------------------------------------------------------

function loadContextFileFromDir(dir) {
    const candidates = ["AGENTS.override.md", "AGENTS.md", "AGENTS.MD", "CLAUDE.md", "CLAUDE.MD"];
    for (const filename of candidates) {
        const filePath = join(dir, filename);
        if (!existsSync(filePath)) continue;
        try {
            if (!statSync(filePath).isFile()) continue;
            return {path: filePath, content: stripBom(readFileSync(filePath, "utf8"))};
        } catch (error) {
            console.error(`Warning: Could not read ${filePath}: ${error}`);
        }
    }
    return null;
}

function findShadowedContextFile(cwd) {
    const gitPaths = findGitPaths(cwd);
    if (!gitPaths) return undefined;
    const commonGitDir = canonicalizePath(gitPaths.commonGitDir);
    const worktreeRoot = canonicalizePath(gitPaths.repoDir);
    const mainRepoRoot = dirname(commonGitDir);
    if (!worktreeRoot.startsWith(`${mainRepoRoot}${sep}`)) return undefined;
    if (canonicalizePath(join(mainRepoRoot, ".git")) !== commonGitDir) return undefined;
    const worktreeContextFile = loadContextFileFromDir(worktreeRoot);
    return worktreeContextFile ? join(mainRepoRoot, basename(worktreeContextFile.path)) : undefined;
}

function loadProjectContextFiles(options) {
    const resolvedCwd = resolvePath(options.cwd);
    const resolvedAgentDir = resolvePath(options.agentDir);
    const contextFiles = [];
    const seenPaths = new Set();
    const globalContext = loadContextFileFromDir(resolvedAgentDir);
    if (globalContext) {
        contextFiles.push(globalContext);
        seenPaths.add(globalContext.path);
    }
    const ancestorContextFiles = [];
    const shadowedContextFile = findShadowedContextFile(resolvedCwd);
    let currentDir = resolvedCwd;
    while (true) {
        const contextFile = loadContextFileFromDir(currentDir);
        const isShadowed = shadowedContextFile !== undefined && canonicalizePath(contextFile?.path ?? "") === shadowedContextFile;
        if (contextFile && !isShadowed && !seenPaths.has(contextFile.path)) {
            ancestorContextFiles.unshift(contextFile);
            seenPaths.add(contextFile.path);
        }
        const parentDir = dirname(currentDir);
        if (parentDir === currentDir) break;
        currentDir = parentDir;
    }
    contextFiles.push(...ancestorContextFiles);
    return contextFiles;
}

// ---------------------------------------------------------------------------
// DefaultResourceLoader
// ---------------------------------------------------------------------------

const HOST_PROVIDED_EXTENSION_PACKAGES = new Set([
    "@earendil-works/pi-agent-core",
    "@earendil-works/pi-ai",
    "@earendil-works/pi-coding-agent",
    "@earendil-works/pi-tui",
    "@mariozechner/pi-agent-core",
    "@mariozechner/pi-ai",
    "@mariozechner/pi-coding-agent",
    "@mariozechner/pi-tui",
    "@sinclair/typebox",
    "typebox",
]);

function isBuiltinExtension(input) {
    return typeof input !== "function" && input.builtin === true;
}

function collectExtensionPackageWarnings(extensionPaths, metadataByPath) {
    const warnings = [];
    const packageRoots = new Set(
        extensionPaths
            .map((extensionPath) => metadataByPath.get(extensionPath)?.packageRoot)
            .filter((packageRoot) => packageRoot !== undefined),
    );
    for (const packageRoot of packageRoots) {
        const packageJsonPath = join(packageRoot, "package.json");
        if (!existsSync(packageJsonPath)) continue;
        const manifest = JSON.parse(stripBom(readFileSync(packageJsonPath, "utf8")));
        if (typeof manifest.dependencies !== "object" || manifest.dependencies === null || Array.isArray(manifest.dependencies)) {
            continue;
        }
        const hostDependencies = Object.keys(manifest.dependencies)
            .filter((name) => HOST_PROVIDED_EXTENSION_PACKAGES.has(name))
            .sort();
        if (hostDependencies.length === 0) continue;
        warnings.push({
            path: packageJsonPath,
            warning: `Host-provided extension packages must be declared in peerDependencies with a "*" range, not dependencies: ${hostDependencies.join(", ")}. Installed copies can bypass the extension loader and create duplicate runtime modules.`,
        });
    }
    return warnings;
}

function mergeExtensionWarnings(result, warnings) {
    result.warnings = [...new Map([...(result.warnings ?? []), ...warnings].map((warning) => [warning.path, warning])).values()];
}

function resolvePromptInput(input, description) {
    if (!input) return undefined;
    if (existsSync(input)) {
        try {
            return stripBom(readFileSync(input, "utf8"));
        } catch (error) {
            console.error(`Warning: Could not read ${description} file ${input}: ${error}`);
            return input;
        }
    }
    return input;
}

class DefaultResourceLoader {
    constructor(options) {
        if (!DefaultPackageManager) throw new Error("DefaultResourceLoader requires the DefaultPackageManager module");
        this.cwd = resolvePath(options.cwd);
        this.agentDir = resolvePath(options.agentDir);
        this.settingsManager = options.settingsManager ?? SettingsManager.create(this.cwd, this.agentDir);
        this.eventBus = options.eventBus ?? createEventBus();
        const factories = options.extensionFactories ?? [];
        this.extensionFactories = factories.filter((input) => !isBuiltinExtension(input));
        this.builtinExtensions = new Map(factories.filter(isBuiltinExtension).map((input) => [input.name, input]));
        this.packageManager = new DefaultPackageManager({
            cwd: this.cwd,
            agentDir: this.agentDir,
            settingsManager: this.settingsManager,
            builtinExtensions: [...this.builtinExtensions.keys()],
        });
        this.additionalExtensionPaths = options.additionalExtensionPaths ?? [];
        this.additionalSkillPaths = options.additionalSkillPaths ?? [];
        this.additionalPromptTemplatePaths = options.additionalPromptTemplatePaths ?? [];
        this.additionalThemePaths = options.additionalThemePaths ?? [];
        this.noExtensions = options.noExtensions ?? false;
        this.noSkills = options.noSkills ?? false;
        this.noPromptTemplates = options.noPromptTemplates ?? false;
        this.noThemes = options.noThemes ?? false;
        this.noContextFiles = options.noContextFiles ?? false;
        this.systemPromptSource = options.systemPrompt;
        this.appendSystemPromptSource = options.appendSystemPrompt;
        this.extensionsOverride = options.extensionsOverride;
        this.skillsOverride = options.skillsOverride;
        this.promptsOverride = options.promptsOverride;
        this.themesOverride = options.themesOverride;
        this.agentsFilesOverride = options.agentsFilesOverride;
        this.systemPromptOverride = options.systemPromptOverride;
        this.appendSystemPromptOverride = options.appendSystemPromptOverride;

        this.extensionsResult = {extensions: [], errors: [], runtime: createExtensionRuntime()};
        this.skills = [];
        this.skillDiagnostics = [];
        this.prompts = [];
        this.promptDiagnostics = [];
        this.themes = [];
        this.themeDiagnostics = [];
        this.agentsFiles = [];
        this.appendSystemPrompt = [];
        this.appendSystemPromptSourcePaths = [];
        this.lastSkillPaths = [];
        this.extensionSkillSourceInfos = new Map();
        this.extensionPromptSourceInfos = new Map();
        this.extensionThemeSourceInfos = new Map();
        this.resourceMetadataByPath = new Map();
        this.lastPromptPaths = [];
        this.lastThemePaths = [];
        this.loaded = false;
    }

    getExtensions() {
        return this.extensionsResult;
    }

    getSkills() {
        return {skills: this.skills, diagnostics: this.skillDiagnostics};
    }

    getPrompts() {
        return {prompts: this.prompts, diagnostics: this.promptDiagnostics};
    }

    getThemes() {
        return {themes: this.themes, diagnostics: this.themeDiagnostics};
    }

    getAgentsFiles() {
        return {agentsFiles: this.agentsFiles};
    }

    getSystemPrompt() {
        return this.systemPrompt;
    }

    getSystemPromptSource() {
        return this.systemPromptSourcePath ? {path: this.systemPromptSourcePath} : undefined;
    }

    getAppendSystemPrompt() {
        return this.appendSystemPrompt;
    }

    getAppendSystemPromptSources() {
        return this.appendSystemPromptSourcePaths.map((path) => ({path}));
    }

    extendResources(paths) {
        const skillPaths = this.normalizeExtensionPaths(paths.skillPaths ?? []);
        const promptPaths = this.normalizeExtensionPaths(paths.promptPaths ?? []);
        const themePaths = this.normalizeExtensionPaths(paths.themePaths ?? []);
        for (const entry of skillPaths) this.extensionSkillSourceInfos.set(entry.path, createSourceInfo(entry.path, entry.metadata));
        for (const entry of promptPaths) this.extensionPromptSourceInfos.set(entry.path, createSourceInfo(entry.path, entry.metadata));
        for (const entry of themePaths) this.extensionThemeSourceInfos.set(entry.path, createSourceInfo(entry.path, entry.metadata));
        if (skillPaths.length > 0) {
            this.lastSkillPaths = this.mergePaths(this.lastSkillPaths, skillPaths.map((entry) => entry.path));
            this.updateSkillsFromPaths(this.lastSkillPaths, this.resourceMetadataByPath);
        }
        if (promptPaths.length > 0) {
            this.lastPromptPaths = this.mergePaths(this.lastPromptPaths, promptPaths.map((entry) => entry.path));
            this.updatePromptsFromPaths(this.lastPromptPaths, this.resourceMetadataByPath);
        }
        if (themePaths.length > 0) {
            this.lastThemePaths = this.mergePaths(this.lastThemePaths, themePaths.map((entry) => entry.path));
            this.updateThemesFromPaths(this.lastThemePaths, this.resourceMetadataByPath);
        }
    }

    async loadProjectTrustExtensions() {
        this.settingsManager.setProjectTrusted(false);
        await this.settingsManager.reload();
        return this.loadCurrentExtensionSet({includeInlineFactories: true});
    }

    async reload(options) {
        if (this.loaded) clearExtensionCache();
        let preTrustExtensions;
        if (options?.resolveProjectTrust) {
            preTrustExtensions = await this.loadProjectTrustExtensions();
            const projectTrusted = await options.resolveProjectTrust({extensionsResult: preTrustExtensions});
            this.settingsManager.setProjectTrusted(projectTrusted);
        }
        await this.settingsManager.reload();
        const resolvedPaths = await this.packageManager.resolve();
        const cliExtensionPaths = await this.packageManager.resolveExtensionSources(this.additionalExtensionPaths, {temporary: true});
        this.resourceMetadataByPath = new Map();
        const metadataByPath = this.resourceMetadataByPath;
        this.extensionSkillSourceInfos = new Map();
        this.extensionPromptSourceInfos = new Map();
        this.extensionThemeSourceInfos = new Map();
        const getEnabledResources = (resources) => {
            for (const resource of resources) if (!metadataByPath.has(resource.path)) metadataByPath.set(resource.path, resource.metadata);
            return resources.filter((resource) => resource.enabled);
        };
        const getEnabledPaths = (resources) => getEnabledResources(resources).map((resource) => resource.path);
        const enabledExtensions = getEnabledPaths(resolvedPaths.extensions);
        const enabledSkillResources = getEnabledResources(resolvedPaths.skills);
        const enabledPrompts = getEnabledPaths(resolvedPaths.prompts);
        const enabledThemes = getEnabledPaths(resolvedPaths.themes);
        const enabledSkills = enabledSkillResources.map((resource) => this.mapSkillPath(resource, metadataByPath));
        for (const resource of cliExtensionPaths.extensions) {
            if (!metadataByPath.has(resource.path)) metadataByPath.set(resource.path, {source: "cli", scope: "temporary", origin: "top-level"});
        }
        for (const resource of cliExtensionPaths.skills) {
            if (!metadataByPath.has(resource.path)) metadataByPath.set(resource.path, {source: "cli", scope: "temporary", origin: "top-level"});
        }
        const cliEnabledExtensions = getEnabledPaths(cliExtensionPaths.extensions);
        const cliEnabledSkills = getEnabledPaths(cliExtensionPaths.skills);
        const cliEnabledPrompts = getEnabledPaths(cliExtensionPaths.prompts);
        const cliEnabledThemes = getEnabledPaths(cliExtensionPaths.themes);
        const extensionPaths = this.noExtensions
            ? cliEnabledExtensions
            : this.mergePaths(cliEnabledExtensions, enabledExtensions);
        const packageWarnings = collectExtensionPackageWarnings(extensionPaths, metadataByPath);
        const extensionsResult = await this.loadFinalExtensionSet(extensionPaths, preTrustExtensions);
        mergeExtensionWarnings(extensionsResult, packageWarnings);
        for (const path of this.additionalExtensionPaths) {
            if (isLocalPath(path)) {
                const resolved = this.resolveResourcePath(path);
                if (!existsSync(resolved)) extensionsResult.errors.push({path: resolved, error: `Extension path does not exist: ${resolved}`});
            }
        }
        this.extensionsResult = this.extensionsOverride ? this.extensionsOverride(extensionsResult) : extensionsResult;
        this.applyExtensionSourceInfo(this.extensionsResult.extensions, metadataByPath);

        const skillPaths = this.noSkills
            ? this.mergePaths(cliEnabledSkills, this.additionalSkillPaths)
            : this.mergePaths([...cliEnabledSkills, ...enabledSkills], this.additionalSkillPaths);
        this.lastSkillPaths = skillPaths;
        this.updateSkillsFromPaths(skillPaths, metadataByPath);
        for (const path of this.additionalSkillPaths) {
            if (isLocalPath(path)) {
                const resolved = this.resolveResourcePath(path);
                if (!existsSync(resolved) && !this.skillDiagnostics.some((diagnostic) => diagnostic.path === resolved)) {
                    this.skillDiagnostics.push({type: "error", message: "Skill path does not exist", path: resolved});
                }
            }
        }

        const promptPaths = this.noPromptTemplates
            ? this.mergePaths(cliEnabledPrompts, this.additionalPromptTemplatePaths)
            : this.mergePaths([...cliEnabledPrompts, ...enabledPrompts], this.additionalPromptTemplatePaths);
        this.lastPromptPaths = promptPaths;
        this.updatePromptsFromPaths(promptPaths, metadataByPath);
        for (const path of this.additionalPromptTemplatePaths) {
            if (isLocalPath(path)) {
                const resolved = this.resolveResourcePath(path);
                if (!existsSync(resolved) && !this.promptDiagnostics.some((diagnostic) => diagnostic.path === resolved)) {
                    this.promptDiagnostics.push({type: "error", message: "Prompt template path does not exist", path: resolved});
                }
            }
        }

        const themePaths = this.noThemes
            ? this.mergePaths(cliEnabledThemes, this.additionalThemePaths)
            : this.mergePaths([...cliEnabledThemes, ...enabledThemes], this.additionalThemePaths);
        this.lastThemePaths = themePaths;
        this.updateThemesFromPaths(themePaths, metadataByPath);
        for (const path of this.additionalThemePaths) {
            const resolved = this.resolveResourcePath(path);
            if (!existsSync(resolved) && !this.themeDiagnostics.some((diagnostic) => diagnostic.path === resolved)) {
                this.themeDiagnostics.push({type: "error", message: "Theme path does not exist", path: resolved});
            }
        }

        const agentsFiles = {
            agentsFiles: this.noContextFiles ? [] : loadProjectContextFiles({cwd: this.cwd, agentDir: this.agentDir}),
        };
        const resolvedAgentsFiles = this.agentsFilesOverride ? this.agentsFilesOverride(agentsFiles) : agentsFiles;
        this.agentsFiles = resolvedAgentsFiles.agentsFiles;

        const systemPromptSource = this.systemPromptSource ?? this.discoverSystemPromptFile();
        const baseSystemPrompt = resolvePromptInput(systemPromptSource, "system prompt");
        this.systemPrompt = this.systemPromptOverride ? this.systemPromptOverride(baseSystemPrompt) : baseSystemPrompt;
        this.systemPromptSourcePath = systemPromptSource && existsSync(systemPromptSource) ? resolvePath(systemPromptSource) : undefined;

        let appendSources = this.appendSystemPromptSource;
        if (!appendSources) {
            const discoveredAppendSystemPromptFile = this.discoverAppendSystemPromptFile();
            appendSources = discoveredAppendSystemPromptFile ? [discoveredAppendSystemPromptFile] : [];
        }
        const baseAppend = appendSources
            .map((source) => resolvePromptInput(source, "append system prompt"))
            .filter((source) => source !== undefined);
        this.appendSystemPrompt = this.appendSystemPromptOverride ? this.appendSystemPromptOverride(baseAppend) : baseAppend;
        this.appendSystemPromptSourcePaths = appendSources
            .filter((source) => existsSync(source))
            .map((source) => resolvePath(source));
        this.loaded = true;
    }

    async loadCurrentExtensionSet(options) {
        const resolvedPaths = await this.packageManager.resolve();
        const cliExtensionPaths = await this.packageManager.resolveExtensionSources(this.additionalExtensionPaths, {temporary: true});
        const enabledExtensions = resolvedPaths.extensions.filter((resource) => resource.enabled).map((resource) => resource.path);
        const cliEnabledExtensions = cliExtensionPaths.extensions.filter((resource) => resource.enabled).map((resource) => resource.path);
        const extensionPaths = (
            this.noExtensions ? cliEnabledExtensions : this.mergePaths(cliEnabledExtensions, enabledExtensions)
        ).filter((path) => !path.startsWith(BUILTIN_PATH_PREFIX));
        const metadataByPath = new Map(
            [...resolvedPaths.extensions, ...cliExtensionPaths.extensions].map((resource) => [resource.path, resource.metadata]),
        );
        const packageWarnings = collectExtensionPackageWarnings(extensionPaths, metadataByPath);
        const extensionsResult = await loadExtensionsCached(extensionPaths, this.cwd, this.eventBus);
        mergeExtensionWarnings(extensionsResult, packageWarnings);
        if (!options.includeInlineFactories) return extensionsResult;
        const inlineExtensions = await this.loadExtensionFactories(extensionsResult.runtime);
        extensionsResult.extensions.push(...inlineExtensions.extensions);
        extensionsResult.errors.push(...inlineExtensions.errors);
        const replacementWarnings = [];
        extensionsResult.extensions = omitReplacedExtensions(extensionsResult.extensions, replacementWarnings);
        mergeExtensionWarnings(extensionsResult, replacementWarnings);
        return extensionsResult;
    }

    resolveExtensionLoadPath(path) {
        return isSyntheticPath(path) ? path : resolvePath(path, this.cwd, {normalizeUnicodeSpaces: true});
    }

    async loadExtensionPaths(paths, runtime) {
        const isBuiltinPath = (path) => path.startsWith(BUILTIN_PATH_PREFIX);
        const result = await loadExtensionsCached(
            paths.filter((path) => !isBuiltinPath(path)),
            this.cwd,
            this.eventBus,
            runtime,
        );
        for (const path of paths.filter(isBuiltinPath)) {
            const builtin = this.builtinExtensions.get(path.slice(BUILTIN_PATH_PREFIX.length));
            if (!builtin) {
                result.errors.push({path, error: `Unknown built-in extension: ${path}`});
                continue;
            }
            try {
                const extension = await loadExtensionFromFactory(builtin.factory, this.cwd, this.eventBus, result.runtime, path);
                extension.hidden = true;
                extension.replaceable = builtin.replaceable === true;
                result.extensions.push(extension);
            } catch (error) {
                result.errors.push({path, error: error instanceof Error ? error.message : "failed to load extension"});
            }
        }
        return result;
    }

    async loadFinalExtensionSet(extensionPaths, preTrustExtensions) {
        const preloaded = preTrustExtensions?.extensions ?? [];
        const preloadedByPath = new Map(
            preloaded
                .filter((extension) => !extension.path.startsWith("<inline:"))
                .map((extension) => [extension.resolvedPath, extension]),
        );
        const failedPreloadPaths = new Set(
            (preTrustExtensions?.errors ?? []).map((error) => this.resolveExtensionLoadPath(error.path)),
        );
        const remainingPaths = extensionPaths.filter((path) => {
            const resolvedPath = this.resolveExtensionLoadPath(path);
            return !preloadedByPath.has(resolvedPath) && !failedPreloadPaths.has(resolvedPath);
        });
        const remainingExtensions = await this.loadExtensionPaths(remainingPaths, preTrustExtensions?.runtime);
        const loadedByPath = new Map(preloadedByPath);
        for (const extension of remainingExtensions.extensions) loadedByPath.set(extension.resolvedPath, extension);
        const inlineExtensions = preTrustExtensions
            ? {extensions: preloaded.filter((extension) => extension.path.startsWith("<inline:")), errors: []}
            : await this.loadExtensionFactories(remainingExtensions.runtime);
        const orderedExtensions = extensionPaths
            .map((path) => loadedByPath.get(this.resolveExtensionLoadPath(path)))
            .filter((extension) => extension !== undefined);
        orderedExtensions.push(...inlineExtensions.extensions);
        const replacementWarnings = [];
        const extensionsResult = {
            extensions: omitReplacedExtensions(orderedExtensions, replacementWarnings),
            errors: [...(preTrustExtensions?.errors ?? []), ...remainingExtensions.errors, ...inlineExtensions.errors],
            warnings: [...(preTrustExtensions?.warnings ?? []), ...(remainingExtensions.warnings ?? [])],
            runtime: remainingExtensions.runtime,
        };
        mergeExtensionWarnings(extensionsResult, replacementWarnings);
        this.addExtensionConflictDiagnostics(extensionsResult);
        return extensionsResult;
    }

    addExtensionConflictDiagnostics(extensionsResult) {
        for (const conflict of this.detectExtensionConflicts(extensionsResult.extensions)) {
            extensionsResult.errors.push({path: conflict.path, error: conflict.message});
        }
    }

    mapSkillPath(resource, metadataByPath) {
        if (resource.metadata.source !== "auto" && resource.metadata.origin !== "package") return resource.path;
        try {
            if (!statSync(resource.path).isDirectory()) return resource.path;
        } catch {
            return resource.path;
        }
        const skillFile = join(resource.path, "SKILL.md");
        if (existsSync(skillFile)) {
            if (!metadataByPath.has(skillFile)) metadataByPath.set(skillFile, resource.metadata);
            return skillFile;
        }
        return resource.path;
    }

    normalizeExtensionPaths(entries) {
        return entries.map((entry) => {
            const metadata = entry.metadata.baseDir
                ? {...entry.metadata, baseDir: this.resolveResourcePath(entry.metadata.baseDir)}
                : entry.metadata;
            return {path: this.resolveResourcePath(entry.path), metadata};
        });
    }

    updateSkillsFromPaths(skillPaths, metadataByPath) {
        let skillsResult;
        if (this.noSkills && skillPaths.length === 0) {
            skillsResult = {skills: [], diagnostics: []};
        } else {
            skillsResult = loadSkills({cwd: this.cwd, agentDir: this.agentDir, skillPaths, includeDefaults: false});
        }
        const resolvedSkills = this.skillsOverride ? this.skillsOverride(skillsResult) : skillsResult;
        this.skills = resolvedSkills.skills.map((skill) => ({
            ...skill,
            sourceInfo:
                this.findSourceInfoForPath(skill.filePath, this.extensionSkillSourceInfos, metadataByPath) ??
                skill.sourceInfo ??
                this.getDefaultSourceInfoForPath(skill.filePath),
        }));
        this.skillDiagnostics = resolvedSkills.diagnostics;
    }

    updatePromptsFromPaths(promptPaths, metadataByPath) {
        let promptsResult;
        if (this.noPromptTemplates && promptPaths.length === 0) {
            promptsResult = {prompts: [], diagnostics: []};
        } else {
            const loaded = loadPromptTemplates({cwd: this.cwd, agentDir: this.agentDir, promptPaths, includeDefaults: false});
            const deduped = this.dedupePrompts(loaded.templates);
            promptsResult = {prompts: deduped.prompts, diagnostics: [...loaded.diagnostics, ...deduped.diagnostics]};
        }
        const resolvedPrompts = this.promptsOverride ? this.promptsOverride(promptsResult) : promptsResult;
        this.prompts = resolvedPrompts.prompts.map((prompt) => ({
            ...prompt,
            sourceInfo:
                this.findSourceInfoForPath(prompt.filePath, this.extensionPromptSourceInfos, metadataByPath) ??
                prompt.sourceInfo ??
                this.getDefaultSourceInfoForPath(prompt.filePath),
        }));
        this.promptDiagnostics = resolvedPrompts.diagnostics;
    }

    updateThemesFromPaths(themePaths, metadataByPath) {
        let themesResult;
        if (this.noThemes && themePaths.length === 0) {
            themesResult = {themes: [], diagnostics: []};
        } else {
            const loaded = this.loadThemes(themePaths, false);
            const deduped = this.dedupeThemes(loaded.themes);
            themesResult = {themes: deduped.themes, diagnostics: [...loaded.diagnostics, ...deduped.diagnostics]};
        }
        const resolvedThemes = this.themesOverride ? this.themesOverride(themesResult) : themesResult;
        this.themes = resolvedThemes.themes.map((theme) => {
            const sourcePath = theme.sourcePath;
            theme.sourceInfo = sourcePath
                ? (this.findSourceInfoForPath(sourcePath, this.extensionThemeSourceInfos, metadataByPath) ??
                    theme.sourceInfo ??
                    this.getDefaultSourceInfoForPath(sourcePath))
                : theme.sourceInfo;
            return theme;
        });
        this.themeDiagnostics = resolvedThemes.diagnostics;
    }

    applyExtensionSourceInfo(extensions, metadataByPath) {
        for (const extension of extensions) {
            extension.sourceInfo =
                this.findSourceInfoForPath(extension.path, undefined, metadataByPath) ??
                this.getDefaultSourceInfoForPath(extension.path);
            for (const command of extension.commands.values()) command.sourceInfo = extension.sourceInfo;
            for (const tool of extension.tools.values()) tool.sourceInfo = extension.sourceInfo;
        }
    }

    findSourceInfoForPath(resourcePath, extraSourceInfos, metadataByPath) {
        if (!resourcePath) return undefined;
        if (isSyntheticPath(resourcePath)) return this.getDefaultSourceInfoForPath(resourcePath);
        const normalizedResourcePath = nodeResolve(resourcePath);
        if (extraSourceInfos) {
            for (const [sourcePath, sourceInfo] of extraSourceInfos.entries()) {
                const normalizedSourcePath = nodeResolve(sourcePath);
                if (
                    normalizedResourcePath === normalizedSourcePath ||
                    normalizedResourcePath.startsWith(`${normalizedSourcePath}${sep}`)
                ) {
                    return {...sourceInfo, path: resourcePath};
                }
            }
        }
        if (metadataByPath) {
            const exact = metadataByPath.get(normalizedResourcePath) ?? metadataByPath.get(resourcePath);
            if (exact) return createSourceInfo(resourcePath, exact);
            for (const [sourcePath, metadata] of metadataByPath.entries()) {
                const normalizedSourcePath = nodeResolve(sourcePath);
                if (
                    normalizedResourcePath === normalizedSourcePath ||
                    normalizedResourcePath.startsWith(`${normalizedSourcePath}${sep}`)
                ) {
                    return createSourceInfo(resourcePath, metadata);
                }
            }
        }
        return undefined;
    }

    getDefaultSourceInfoForPath(filePath) {
        const syntheticSource = getSyntheticPathSource(filePath);
        if (syntheticSource) {
            return {path: filePath, source: syntheticSource, scope: "temporary", origin: "top-level"};
        }
        const normalizedPath = nodeResolve(filePath);
        const agentRoots = [
            join(this.agentDir, "skills"),
            join(this.agentDir, "prompts"),
            join(this.agentDir, "themes"),
            join(this.agentDir, "extensions"),
        ];
        const projectRoots = [
            join(this.cwd, CONFIG_DIR_NAME, "skills"),
            join(this.cwd, CONFIG_DIR_NAME, "prompts"),
            join(this.cwd, CONFIG_DIR_NAME, "themes"),
            join(this.cwd, CONFIG_DIR_NAME, "extensions"),
        ];
        for (const root of agentRoots) {
            if (isUnderPath(normalizedPath, root)) {
                return {path: filePath, source: "local", scope: "user", origin: "top-level", baseDir: root};
            }
        }
        for (const root of projectRoots) {
            if (isUnderPath(normalizedPath, root)) {
                return {path: filePath, source: "local", scope: "project", origin: "top-level", baseDir: root};
            }
        }
        return {
            path: filePath,
            source: "local",
            scope: "temporary",
            origin: "top-level",
            baseDir: statSync(normalizedPath).isDirectory() ? normalizedPath : nodeResolve(normalizedPath, ".."),
        };
    }

    mergePaths(primary, additional) {
        const merged = [];
        const seen = new Set();
        for (const path of [...primary, ...additional]) {
            const resolved = this.resolveResourcePath(path);
            const canonicalPath = canonicalizePath(resolved);
            if (seen.has(canonicalPath)) continue;
            seen.add(canonicalPath);
            merged.push(resolved);
        }
        return merged;
    }

    resolveResourcePath(path) {
        return isSyntheticPath(path) ? path : resolvePath(path, this.cwd, {trim: true});
    }

    loadThemes(paths, includeDefaults) {
        const themes = [];
        const diagnostics = [];
        if (includeDefaults) {
            for (const dir of [join(this.agentDir, "themes"), join(this.cwd, CONFIG_DIR_NAME, "themes")]) {
                this.loadThemesFromDir(dir, themes, diagnostics);
            }
        }
        for (const path of paths) {
            const resolved = this.resolveResourcePath(path);
            if (!existsSync(resolved)) {
                diagnostics.push({type: "warning", message: "theme path does not exist", path: resolved});
                continue;
            }
            try {
                const stats = statSync(resolved);
                if (stats.isDirectory()) this.loadThemesFromDir(resolved, themes, diagnostics);
                else if (stats.isFile() && resolved.endsWith(".json")) this.loadThemeFromFile(resolved, themes, diagnostics);
                else diagnostics.push({type: "warning", message: "theme path is not a json file", path: resolved});
            } catch (error) {
                diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to read theme path", path: resolved});
            }
        }
        return {themes, diagnostics};
    }

    loadThemesFromDir(dir, themes, diagnostics) {
        if (!existsSync(dir)) return;
        try {
            for (const entry of readdirSync(dir, {withFileTypes: true})) {
                let isFile = entry.isFile();
                if (entry.isSymbolicLink()) {
                    try {
                        isFile = statSync(join(dir, entry.name)).isFile();
                    } catch {
                        continue;
                    }
                }
                if (isFile && entry.name.endsWith(".json")) this.loadThemeFromFile(join(dir, entry.name), themes, diagnostics);
            }
        } catch (error) {
            diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to read theme directory", path: dir});
        }
    }

    loadThemeFromFile(filePath, themes, diagnostics) {
        try {
            themes.push(loadThemeFromPath(filePath));
        } catch (error) {
            diagnostics.push({type: "warning", message: error instanceof Error ? error.message : "failed to load theme", path: filePath});
        }
    }

    async loadExtensionFactories(runtime) {
        const extensions = [];
        const errors = [];
        for (const [index, input] of this.extensionFactories.entries()) {
            const isNamed = typeof input !== "function";
            const factory = isNamed ? input.factory : input;
            const extensionPath = `<inline:${isNamed ? input.name : index + 1}>`;
            try {
                const extension = await loadExtensionFromFactory(factory, this.cwd, this.eventBus, runtime, extensionPath);
                extension.hidden = isNamed && input.hidden;
                extension.replaceable = isNamed && input.replaceable === true;
                extensions.push(extension);
            } catch (error) {
                errors.push({path: extensionPath, error: error instanceof Error ? error.message : "failed to load extension"});
            }
        }
        return {extensions, errors};
    }

    dedupePrompts(prompts) {
        const seen = new Map();
        const diagnostics = [];
        for (const prompt of prompts) {
            const existing = seen.get(prompt.name);
            if (existing) {
                diagnostics.push({
                    type: "collision",
                    message: `name "/${prompt.name}" collision`,
                    path: prompt.filePath,
                    collision: {resourceType: "prompt", name: prompt.name, winnerPath: existing.filePath, loserPath: prompt.filePath},
                });
            } else {
                seen.set(prompt.name, prompt);
            }
        }
        return {prompts: Array.from(seen.values()), diagnostics};
    }

    dedupeThemes(themes) {
        const seen = new Map();
        const diagnostics = [];
        for (const theme of themes) {
            const name = theme.name ?? "unnamed";
            const existing = seen.get(name);
            if (existing) {
                diagnostics.push({
                    type: "collision",
                    message: `name "${name}" collision`,
                    path: theme.sourcePath,
                    collision: {
                        resourceType: "theme", name,
                        winnerPath: existing.sourcePath ?? "<builtin>", loserPath: theme.sourcePath ?? "<builtin>",
                    },
                });
            } else {
                seen.set(name, theme);
            }
        }
        return {themes: Array.from(seen.values()), diagnostics};
    }

    discoverSystemPromptFile() {
        const projectPath = join(this.cwd, CONFIG_DIR_NAME, "SYSTEM.md");
        if (this.settingsManager.isProjectTrusted() && existsSync(projectPath)) return projectPath;
        const globalPath = join(this.agentDir, "SYSTEM.md");
        return existsSync(globalPath) ? globalPath : undefined;
    }

    discoverAppendSystemPromptFile() {
        const projectPath = join(this.cwd, CONFIG_DIR_NAME, "APPEND_SYSTEM.md");
        if (this.settingsManager.isProjectTrusted() && existsSync(projectPath)) return projectPath;
        const globalPath = join(this.agentDir, "APPEND_SYSTEM.md");
        return existsSync(globalPath) ? globalPath : undefined;
    }

    detectExtensionConflicts(extensions) {
        const conflicts = [];
        const toolOwners = new Map();
        const flagOwners = new Map();
        for (const extension of extensions) {
            for (const toolName of extension.tools.keys()) {
                const existingOwner = toolOwners.get(toolName);
                if (existingOwner && existingOwner !== extension.path) {
                    conflicts.push({path: extension.path, message: `Tool "${toolName}" conflicts with ${existingOwner}`});
                } else {
                    toolOwners.set(toolName, extension.path);
                }
            }
            for (const flagName of extension.flags.keys()) {
                const existingOwner = flagOwners.get(flagName);
                if (existingOwner && existingOwner !== extension.path) {
                    conflicts.push({path: extension.path, message: `Flag "--${flagName}" conflicts with ${existingOwner}`});
                } else {
                    flagOwners.set(flagName, extension.path);
                }
            }
        }
        return conflicts;
    }
}

export {
    BUILTIN_PATH_PREFIX,
    DefaultResourceLoader,
    ExtensionRunner,
    SettingsManager,
    Theme,
    clearExtensionCache,
    createEventBus,
    createExtensionRuntime,
    createSourceInfo,
    createSyntheticSourceInfo,
    getSyntheticPathSource,
    isSyntheticPath,
    loadExtensionFromFactory,
    loadExtensions,
    loadExtensionsCached,
    loadProjectContextFiles,
    loadPromptTemplates,
    loadSkills,
    loadThemeFromPath,
};
