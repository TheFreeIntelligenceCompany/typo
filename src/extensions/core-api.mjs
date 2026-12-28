// Public coding-agent APIs used by extensions. Implemented from Pi v1.0.0.
import {spawn, spawnSync} from "node:child_process";
import {constants as fsConstants, createReadStream, createWriteStream, existsSync, mkdirSync, readFileSync, rmdirSync, statSync, writeFileSync} from "node:fs";
import {
    access as fsAccess, mkdir as fsMkdir, open as fsOpen, readFile as fsReadFile, readdir as fsReaddir,
    realpath as fsRealpath, stat as fsStat, writeFile as fsWriteFile,
} from "node:fs/promises";
import {constants as osConstants, homedir, tmpdir} from "node:os";
import path from "node:path";
import {fileURLToPath} from "node:url";
import {randomBytes, randomUUID} from "node:crypto";
import {createInterface} from "node:readline";
import {stripVTControlCharacters} from "node:util";

export const VERSION = "1.0.0";

export const DEFAULT_MAX_LINES = 2000;
export const DEFAULT_MAX_BYTES = 50 * 1024;
export const GREP_MAX_LINE_LENGTH = 500;
/** Interval of Pi's coalesced shell progress updates. */
const BASH_UPDATE_THROTTLE_MS = 100;
/** Output limit of `structuredContent.output`, which programmatic callers receive. */
const STRUCTURED_OUTPUT_MAX_BYTES = 1024 * 1024;
const MAX_TIMEOUT_MS = 2_147_483_647;

function splitLinesForCounting(content) {
    if (content.length === 0) return [];
    const lines = content.split("\n");
    if (content.endsWith("\n")) lines.pop();
    return lines;
}

export function formatSize(bytes) {
    if (bytes < 1024) return `${bytes}B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)}KB`;
    return `${(bytes / (1024 * 1024)).toFixed(1)}MB`;
}

export function truncateHead(content, options = {}) {
    const maxLines = options.maxLines ?? DEFAULT_MAX_LINES;
    const maxBytes = options.maxBytes ?? DEFAULT_MAX_BYTES;
    const totalBytes = Buffer.byteLength(content, "utf-8");
    const lines = splitLinesForCounting(content);
    const totalLines = lines.length;
    if (totalLines <= maxLines && totalBytes <= maxBytes) {
        return {content, truncated: false, truncatedBy: null, totalLines, totalBytes,
            outputLines: totalLines, outputBytes: totalBytes, lastLinePartial: false,
            firstLineExceedsLimit: false, maxLines, maxBytes};
    }
    const firstLineBytes = Buffer.byteLength(lines[0] ?? "", "utf-8");
    if (firstLineBytes > maxBytes) {
        return {content: "", truncated: true, truncatedBy: "bytes", totalLines, totalBytes,
            outputLines: 0, outputBytes: 0, lastLinePartial: false,
            firstLineExceedsLimit: true, maxLines, maxBytes};
    }
    const output = [];
    let outputBytesCount = 0;
    let truncatedBy = "lines";
    for (let i = 0; i < lines.length && i < maxLines; i++) {
        const line = lines[i];
        const lineBytes = Buffer.byteLength(line, "utf-8") + (i > 0 ? 1 : 0);
        if (outputBytesCount + lineBytes > maxBytes) {
            truncatedBy = "bytes";
            break;
        }
        output.push(line);
        outputBytesCount += lineBytes;
    }
    if (output.length >= maxLines && outputBytesCount <= maxBytes) truncatedBy = "lines";
    const outputContent = output.join("\n");
    return {content: outputContent, truncated: true, truncatedBy, totalLines, totalBytes,
        outputLines: output.length, outputBytes: Buffer.byteLength(outputContent, "utf-8"),
        lastLinePartial: false, firstLineExceedsLimit: false, maxLines, maxBytes};
}

function truncateStringToBytesFromEnd(str, maxBytes) {
    const buffer = Buffer.from(str, "utf-8");
    if (buffer.length <= maxBytes) return str;
    let start = buffer.length - maxBytes;
    while (start < buffer.length && (buffer[start] & 0xc0) === 0x80) start++;
    return buffer.subarray(start).toString("utf-8");
}

export function truncateTail(content, options = {}) {
    const maxLines = options.maxLines ?? DEFAULT_MAX_LINES;
    const maxBytes = options.maxBytes ?? DEFAULT_MAX_BYTES;
    const totalBytes = Buffer.byteLength(content, "utf-8");
    const lines = splitLinesForCounting(content);
    const totalLines = lines.length;
    if (totalLines <= maxLines && totalBytes <= maxBytes) {
        return {content, truncated: false, truncatedBy: null, totalLines, totalBytes,
            outputLines: totalLines, outputBytes: totalBytes, lastLinePartial: false,
            firstLineExceedsLimit: false, maxLines, maxBytes};
    }
    const output = [];
    let outputBytesCount = 0;
    let truncatedBy = "lines";
    let lastLinePartial = false;
    for (let i = lines.length - 1; i >= 0 && output.length < maxLines; i--) {
        const line = lines[i];
        const lineBytes = Buffer.byteLength(line, "utf-8") + (output.length > 0 ? 1 : 0);
        if (outputBytesCount + lineBytes > maxBytes) {
            truncatedBy = "bytes";
            if (output.length === 0) {
                const partial = truncateStringToBytesFromEnd(line, maxBytes);
                output.unshift(partial);
                outputBytesCount = Buffer.byteLength(partial, "utf-8");
                lastLinePartial = true;
            }
            break;
        }
        output.unshift(line);
        outputBytesCount += lineBytes;
    }
    if (output.length >= maxLines && outputBytesCount <= maxBytes) truncatedBy = "lines";
    const outputContent = output.join("\n");
    return {content: outputContent, truncated: true, truncatedBy, totalLines, totalBytes,
        outputLines: output.length, outputBytes: Buffer.byteLength(outputContent, "utf-8"),
        lastLinePartial, firstLineExceedsLimit: false, maxLines, maxBytes};
}

export function truncateLine(line, maxChars = GREP_MAX_LINE_LENGTH) {
    if (line.length <= maxChars) return {text: line, wasTruncated: false};
    return {text: `${line.slice(0, maxChars)}... [truncated]`, wasTruncated: true};
}

const fileMutationQueues = new Map();
let registrationQueue = Promise.resolve();
function isMissingPathError(error) {
    return error && typeof error === "object" && (error.code === "ENOENT" || error.code === "ENOTDIR");
}
async function getMutationQueueKey(filePath) {
    const resolvedPath = path.resolve(filePath);
    try {
        return await fsRealpath(resolvedPath);
    } catch (error) {
        if (isMissingPathError(error)) return resolvedPath;
        throw error;
    }
}
export async function withFileMutationQueue(filePath, fn) {
    const registration = registrationQueue.then(async () => {
        const key = await getMutationQueueKey(filePath);
        const currentQueue = fileMutationQueues.get(key) ?? Promise.resolve();
        let releaseNext;
        const nextQueue = new Promise((resolveQueue) => { releaseNext = resolveQueue; });
        const chainedQueue = currentQueue.then(() => nextQueue);
        fileMutationQueues.set(key, chainedQueue);
        return {key, currentQueue, chainedQueue, releaseNext};
    });
    registrationQueue = registration.then(() => undefined, () => undefined);
    const {key, currentQueue, chainedQueue, releaseNext} = await registration;
    await currentQueue;
    try {
        return await fn();
    } finally {
        releaseNext();
        if (fileMutationQueues.get(key) === chainedQueue) fileMutationQueues.delete(key);
    }
}

export const COMPACTION_SUMMARY_PREFIX = `The conversation history before this point was compacted into the following summary:\n\n<summary>\n`;
export const COMPACTION_SUMMARY_SUFFIX = `\n</summary>`;
export const BRANCH_SUMMARY_PREFIX = `The following is a summary of a branch that this conversation came back from:\n\n<summary>\n`;
export const BRANCH_SUMMARY_SUFFIX = `</summary>`;

function contentText(content, separator = "\n") {
    if (typeof content === "string") return content;
    if (!Array.isArray(content)) return "";
    return content.filter((block) => block?.type === "text").map((block) => block.text).join(separator);
}

export function bashExecutionToText(message) {
    let text = `Ran \`${message.command}\`\n`;
    if (message.output) text += `\`\`\`\n${message.output}\n\`\`\``;
    else text += "(no output)";
    if (message.cancelled) text += "\n\n(command cancelled)";
    else if (message.exitCode !== null && message.exitCode !== undefined && message.exitCode !== 0) {
        text += `\n\nCommand exited with code ${message.exitCode}`;
    }
    if (message.truncated && message.fullOutputPath) {
        text += `\n\n[Output truncated. Full output: ${message.fullOutputPath}]`;
    }
    return text;
}

export function convertToLlm(messages) {
    return messages.map((message) => {
        switch (message.role) {
            case "bashExecution":
                if (message.excludeFromContext) return undefined;
                return {role: "user", content: [{type: "text", text: bashExecutionToText(message)}], timestamp: message.timestamp};
            case "custom":
                return {role: "user", content: typeof message.content === "string"
                    ? [{type: "text", text: message.content}] : message.content, timestamp: message.timestamp};
            case "branchSummary":
                return {role: "user", content: [{type: "text", text: BRANCH_SUMMARY_PREFIX + message.summary + BRANCH_SUMMARY_SUFFIX}], timestamp: message.timestamp};
            case "compactionSummary":
                return {role: "user", content: [{type: "text", text: COMPACTION_SUMMARY_PREFIX + message.summary + COMPACTION_SUMMARY_SUFFIX}], timestamp: message.timestamp};
            case "system":
            case "user":
            case "assistant":
            case "toolResult":
                return message;
            default:
                return undefined;
        }
    }).filter((message) => message !== undefined);
}

const TOOL_RESULT_MAX_CHARS = 2000;
function truncateForSummary(text, maxChars) {
    if (text.length <= maxChars) return text;
    return `${text.slice(0, maxChars)}\n\n[... ${text.length - maxChars} more characters truncated]`;
}
export function serializeConversation(messages) {
    const parts = [];
    for (const message of messages) {
        if (message.role === "user") {
            const text = contentText(message.content, "");
            if (text) parts.push(`[User]: ${text}`);
        } else if (message.role === "assistant") {
            const thinking = [];
            const toolCalls = [];
            for (const block of message.content ?? []) {
                if (block.type === "thinking") thinking.push(block.thinking);
                else if (block.type === "toolCall") {
                    const args = Object.entries(block.arguments ?? {}).map(([key, value]) => `${key}=${JSON.stringify(value)}`).join(", ");
                    toolCalls.push(`${block.name}(${args})`);
                }
            }
            if (thinking.length) parts.push(`[Assistant thinking]: ${thinking.join("\n")}`);
            if ((message.content ?? []).some((block) => block.type === "text")) parts.push(`[Assistant]: ${contentText(message.content)}`);
            if (toolCalls.length) parts.push(`[Assistant tool calls]: ${toolCalls.join("; ")}`);
        } else if (message.role === "toolResult") {
            const text = contentText(message.content, "");
            if (text) parts.push(`[Tool result]: ${truncateForSummary(text, TOOL_RESULT_MAX_CHARS)}`);
        }
    }
    return parts.join("\n\n");
}

const UNICODE_SPACES = /[\u00A0\u2000-\u200A\u202F\u205F\u3000]/g;
export function resolveToCwd(filePath, cwd) {
    let normalized = String(filePath ?? "").replace(UNICODE_SPACES, " ");
    if (normalized.startsWith("@")) normalized = normalized.slice(1);
    return resolveLocalPath(normalized, cwd);
}
async function pathExists(filePath) {
    try { await fsAccess(filePath, fsConstants.F_OK); return true; } catch { return false; }
}
function resolveLocalPath(input, baseDir = process.cwd()) {
    const normalized = normalizeConfigPath(input);
    const normalizedBaseDir = normalizeConfigPath(baseDir);
    return path.isAbsolute(normalized) ? path.resolve(normalized) : path.resolve(normalizedBaseDir, normalized);
}
function normalizeConfigPath(input) {
    if (process.platform === "win32" && !input.includes("\\")) {
        const drive = /^\/(?:mnt\/|cygdrive\/)?([a-z])(?:\/(.*))?$/i.exec(input);
        if (drive) return drive[1].toUpperCase() + ":\\" + (drive[2] ?? "").replaceAll("/", "\\");
    }
    if (input === "~") return homedir();
    if (input.startsWith("~/") || (process.platform === "win32" && input.startsWith("~\\"))) {
        return path.join(homedir(), input.slice(2));
    }
    return input.startsWith("file://") ? fileURLToPath(input) : input;
}

// The host has already resolved TYPO_AGENT_DIR and PI_CODING_AGENT_DIR.
function getAgentDir() {
    const hostDir = globalThis[Symbol.for("typo.agent-dir")];
    if (hostDir) return normalizeConfigPath(hostDir);
    const envDir = process.env.PI_CODING_AGENT_DIR;
    return envDir ? normalizeConfigPath(envDir) : path.join(homedir(), ".pi", "agent");
}

export function readStoredCredential(providerId, authPath = path.join(getAgentDir(), "auth.json")) {
    try {
        const contents = readFileSync(normalizeConfigPath(authPath), "utf8").replace(/^\uFEFF/, "");
        return JSON.parse(contents)[providerId];
    } catch {
        return undefined;
    }
}

async function commandExists(command) {
    if (path.isAbsolute(command)) return pathExists(command);
    for (const directory of String(process.env.PATH ?? "").split(path.delimiter)) {
        if (!directory) continue;
        if (await pathExists(path.join(directory, command))) return true;
    }
    return false;
}
async function resolveManagedTool(name, systemNames) {
    // The host owns the only updater: provisioning must land in the same
    // agent `bin/` cache the native tools use.
    const bridge = globalThis[Symbol.for("typo.managed-tools")];
    if (bridge) {
        const resolved = await bridge.ensure(name);
        if (resolved !== undefined) return resolved;
    }
    const localPath = path.join(getAgentDir(), "bin", name + (process.platform === "win32" ? ".exe" : ""));
    if (await pathExists(localPath)) return localPath;
    for (const command of systemNames) {
        const executable = process.platform === "win32" ? command + ".exe" : command;
        if (await commandExists(executable)) return executable;
    }
    return null;
}
async function resolveReadPathAsync(filePath, cwd) {
    const resolved = resolveToCwd(filePath, cwd);
    if (await pathExists(resolved)) return resolved;
    const variants = [
        resolved.replace(/ (AM|PM)\./gi, "\u202F$1."),
        resolved.normalize("NFD"),
        resolved.replace(/'/g, "\u2019"),
        resolved.normalize("NFD").replace(/'/g, "\u2019"),
    ];
    for (const variant of variants) {
        if (variant !== resolved && await pathExists(variant)) return variant;
    }
    return resolved;
}

const IMAGE_TYPE_SNIFF_BYTES = 4100;
const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
function startsWithBytes(buffer, bytes) {
    if (buffer.length < bytes.length) return false;
    return bytes.every((byte, index) => buffer[index] === byte);
}
function startsWithAscii(buffer, offset, text) {
    if (buffer.length < offset + text.length) return false;
    for (let index = 0; index < text.length; index++) {
        if (buffer[offset + index] !== text.charCodeAt(index)) return false;
    }
    return true;
}
function readUint16LE(buffer, offset) { return (buffer[offset] ?? 0) + ((buffer[offset + 1] ?? 0) << 8); }
function readUint32BE(buffer, offset) {
    return (buffer[offset] ?? 0) * 0x1000000 + ((buffer[offset + 1] ?? 0) << 16)
        + ((buffer[offset + 2] ?? 0) << 8) + (buffer[offset + 3] ?? 0);
}
function readUint32LE(buffer, offset) {
    return (buffer[offset] ?? 0) + ((buffer[offset + 1] ?? 0) << 8)
        + ((buffer[offset + 2] ?? 0) << 16) + (buffer[offset + 3] ?? 0) * 0x1000000;
}
function isPngImage(buffer) {
    return buffer.length >= 16 && readUint32BE(buffer, PNG_SIGNATURE.length) === 13 && startsWithAscii(buffer, 12, "IHDR");
}
function isAnimatedPng(buffer) {
    let offset = PNG_SIGNATURE.length;
    while (offset + 8 <= buffer.length) {
        const chunkLength = readUint32BE(buffer, offset);
        if (startsWithAscii(buffer, offset + 4, "acTL")) return true;
        if (startsWithAscii(buffer, offset + 4, "IDAT")) return false;
        const nextOffset = offset + 8 + chunkLength + 4;
        if (nextOffset <= offset || nextOffset > buffer.length) return false;
        offset = nextOffset;
    }
    return false;
}
function isBmpImage(buffer) {
    if (buffer.length < 26) return false;
    const declaredFileSize = readUint32LE(buffer, 2);
    const pixelDataOffset = readUint32LE(buffer, 10);
    const dibHeaderSize = readUint32LE(buffer, 14);
    if (declaredFileSize !== 0 && declaredFileSize < 26) return false;
    if (pixelDataOffset < 14 + dibHeaderSize) return false;
    if (declaredFileSize !== 0 && pixelDataOffset >= declaredFileSize) return false;
    let colorPlanes;
    let bitsPerPixel;
    if (dibHeaderSize === 12) {
        colorPlanes = readUint16LE(buffer, 22);
        bitsPerPixel = readUint16LE(buffer, 24);
    } else if (dibHeaderSize >= 40 && dibHeaderSize <= 124) {
        if (buffer.length < 30) return false;
        colorPlanes = readUint16LE(buffer, 26);
        bitsPerPixel = readUint16LE(buffer, 28);
    } else return false;
    return colorPlanes === 1 && [1, 4, 8, 16, 24, 32].includes(bitsPerPixel);
}
function detectSupportedImageMimeType(buffer) {
    if (startsWithBytes(buffer, [0xff, 0xd8, 0xff])) return buffer[3] === 0xf7 ? null : "image/jpeg";
    if (startsWithBytes(buffer, PNG_SIGNATURE)) return isPngImage(buffer) && !isAnimatedPng(buffer) ? "image/png" : null;
    if (startsWithAscii(buffer, 0, "GIF87a") || startsWithAscii(buffer, 0, "GIF89a")) return "image/gif";
    if (startsWithAscii(buffer, 0, "RIFF") && startsWithAscii(buffer, 8, "WEBP")) return "image/webp";
    if (startsWithAscii(buffer, 0, "BM") && isBmpImage(buffer)) return "image/bmp";
    return null;
}
async function detectMime(filePath) {
    const buffer = Buffer.alloc(IMAGE_TYPE_SNIFF_BYTES);
    const handle = await fsOpen(filePath, "r");
    try {
        const {bytesRead} = await handle.read(buffer, 0, IMAGE_TYPE_SNIFF_BYTES, 0);
        return detectSupportedImageMimeType(buffer.subarray(0, bytesRead));
    } finally {
        await handle.close();
    }
}
function textComponent(component) {
    if (!component) return null;
    const tui = globalThis[Symbol.for("typo.editor-components")];
    const Text = tui?.Text;
    return Text ? new Text(component, 0, 0) : {text: component, render() { return component.split("\n"); }, setText(value) { this.text = value; }, invalidate() {}};
}
function themeFg(theme, token, text) {
    try { return theme?.fg?.(token, text) ?? text; } catch { return text; }
}
function themeBold(theme, text) {
    try { return theme?.bold?.(text) ?? text; } catch { return text; }
}
// Tool output and arguments reach the terminal, so escapes and controls (except
// tab and newline) are removed, as Pi does.
function plainText(value) {
    return stripVTControlCharacters(String(value)).replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, "");
}
function getTextOutput(result) {
    return (result?.content ?? []).filter((block) => block.type === "text").map((block) => plainText(block.text ?? "")).join("\n");
}
function shortenPath(value) {
    if (!value) return ".";
    return value;
}
function renderer(name) {
    return {
        renderCall(args, theme, context) {
            let text = `${themeFg(theme, "toolTitle", themeBold(theme, name))}`;
            if (name === "bash") text += ` ${themeFg(theme, "toolTitle", themeBold(theme, "$"))} ${themeFg(theme, "toolOutput", plainText(args?.command ?? ""))}`;
            else if (args?.pattern) text += ` ${themeFg(theme, "accent", plainText(name === "grep" ? `/${args.pattern}/` : args.pattern))} ${themeFg(theme, "toolOutput", `in ${plainText(shortenPath(args.path ?? "."))}`)}`;
            else text += ` ${themeFg(theme, "toolOutput", plainText(shortenPath(args?.path ?? ".")))}`;
            const component = context?.lastComponent;
            if (component?.setText) { component.setText(text); return component; }
            return textComponent(text);
        },
        renderResult(result, options, theme, context) {
            const output = getTextOutput(result).trim();
            const lines = output ? output.split("\n") : [];
            const max = options?.expanded ? lines.length : (name === "bash" ? 5 : 20);
            const display = lines.slice(0, max);
            let text = display.length ? `\n${display.map((line) => themeFg(theme, "toolOutput", line)).join("\n")}` : "";
            if (lines.length > max) text += `\n${themeFg(theme, "muted", `... (${lines.length - max} more lines)`)}`;
            const details = result?.details ?? {};
            const notices = [];
            if (details.truncation?.truncated) notices.push("output truncated");
            if (details.matchLimitReached) notices.push(`${details.matchLimitReached} matches limit`);
            if (details.resultLimitReached) notices.push(`${details.resultLimitReached} results limit`);
            if (details.entryLimitReached) notices.push(`${details.entryLimitReached} entries limit`);
            if (notices.length) text += `\n${themeFg(theme, "warning", `[Truncated: ${notices.join(", ")}]`)}`;
            const component = context?.lastComponent;
            if (component?.setText) { component.setText(text); return component; }
            return textComponent(text);
        },
    };
}

function resolveTimeoutMs(timeout) {
    if (timeout === undefined) return undefined;
    if (!Number.isFinite(timeout) || timeout <= 0) throw new Error("Invalid timeout: must be a finite number of seconds");
    const timeoutMs = timeout * 1000;
    if (timeoutMs > MAX_TIMEOUT_MS) throw new Error(`Invalid timeout: maximum is ${MAX_TIMEOUT_MS / 1000} seconds`);
    return timeoutMs;
}

// Local extension shell execution, adapted from Pi 1.0.0 (MIT),
// utils/shell.ts, utils/child-process.ts and core/tools/{bash,powershell}.ts.
function isLegacyWslBashPath(path) {
    const normalized = path.replace(/\//g, "\\").toLowerCase();
    return /^[a-z]:\\windows\\(?:system32|sysnative)\\bash\.exe$/.test(normalized);
}

function getBashShellConfig(shell) {
    return isLegacyWslBashPath(shell) ? { shell, args: ["-s"], commandTransport: "stdin" } : { shell, args: ["-c"] };
}

function findExecutableOnPath(executable) {
    if (process.platform === "win32") {
        // Windows: Use 'where' and verify file exists (where can return non-existent paths)
        try {
            const result = spawnSync("where", [executable], {
                encoding: "utf-8",
                timeout: 5000,
                windowsHide: true,
            });
            if (result.status === 0 && result.stdout) {
                const firstMatch = result.stdout.trim().split(/\r?\n/)[0];
                if (firstMatch && existsSync(firstMatch)) {
                    return firstMatch;
                }
            }
        }
        catch {
            // Ignore errors
        }
        return null;
    }
    // Unix: Use 'which' and trust its output (handles Termux and special filesystems)
    try {
        const result = spawnSync("which", [executable], { encoding: "utf-8", timeout: 5000 });
        if (result.status === 0 && result.stdout) {
            const firstMatch = result.stdout.trim().split(/\r?\n/)[0];
            if (firstMatch) {
                return firstMatch;
            }
        }
    }
    catch {
        // Ignore errors
    }
    return null;
}

function getShellConfig(customShellPath) {
    // 1. Check user-specified shell path
    if (customShellPath) {
        if (existsSync(customShellPath)) {
            return getBashShellConfig(customShellPath);
        }
        throw new Error(`Custom shell path not found: ${customShellPath}`);
    }
    if (process.platform === "win32") {
        // 2. Try Git Bash in known locations
        const paths = [];
        const programFiles = process.env.ProgramFiles;
        if (programFiles) {
            paths.push(`${programFiles}\\Git\\bin\\bash.exe`);
        }
        const programFilesX86 = process.env["ProgramFiles(x86)"];
        if (programFilesX86) {
            paths.push(`${programFilesX86}\\Git\\bin\\bash.exe`);
        }
        for (const path of paths) {
            if (existsSync(path)) {
                return getBashShellConfig(path);
            }
        }
        // 3. Fallback: search bash.exe on PATH (Cygwin, MSYS2, WSL, etc.)
        const bashOnPath = findExecutableOnPath("bash.exe");
        if (bashOnPath) {
            return getBashShellConfig(bashOnPath);
        }
        throw new Error(`No bash shell found. Options:\n` +
            `  1. Install Git for Windows: https://git-scm.com/download/win\n` +
            `  2. Add your bash to PATH (Cygwin, MSYS2, etc.)\n` +
            "  3. Set shellPath in settings.json\n\n" +
            `Searched Git Bash in:\n${paths.map((p) => `  ${p}`).join("\n")}`);
    }
    // Unix: try /bin/bash, then bash on PATH, then fallback to sh
    if (existsSync("/bin/bash")) {
        return getBashShellConfig("/bin/bash");
    }
    const bashOnPath = findExecutableOnPath("bash");
    if (bashOnPath) {
        return getBashShellConfig(bashOnPath);
    }
    return { shell: "sh", args: ["-c"] };
}

const POWERSHELL_ARGS = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"];

function getPowerShellConfig() {
    if (process.platform !== "win32") {
        throw new Error("The powershell tool is only available on Windows.");
    }
    const shell = findExecutableOnPath("pwsh.exe") ?? findExecutableOnPath("powershell.exe");
    if (!shell) {
        throw new Error("No PowerShell executable found. Install PowerShell or add powershell.exe/pwsh.exe to PATH.");
    }
    return { shell, args: [...POWERSHELL_ARGS] };
}

function getShellEnv() {
    const binDir = path.join(getAgentDir(), "bin");
    const pathKey = Object.keys(process.env).find((key) => key.toLowerCase() === "path") ?? "PATH";
    const currentPath = process.env[pathKey] ?? "";
    const pathEntries = currentPath.split(path.delimiter).filter(Boolean);
    const hasBinDir = pathEntries.includes(binDir);
    const updatedPath = hasBinDir ? currentPath : [binDir, currentPath].filter(Boolean).join(path.delimiter);
    return {
        ...process.env,
        [pathKey]: updatedPath,
    };
}

function killProcessTree(pid) {
    if (process.platform === "win32") {
        // Use the trusted System32 executable so cleanup does not depend on PATH.
        try {
            const child = spawn(path.join(process.env.SystemRoot ?? "C:\\Windows", "System32", "taskkill.exe"), ["/F", "/T", "/PID", String(pid)], {
                stdio: "ignore",
                detached: true,
                windowsHide: true,
            });
            // A failed spawn emits "error" asynchronously; consume it to avoid crashing Node.
            child.once("error", () => { });
        }
        catch {
            // Ignore errors if taskkill fails.
        }
    }
    else {
        // Use SIGKILL on Unix/Linux/Mac
        try {
            process.kill(-pid, "SIGKILL");
        }
        catch {
            // Fallback to killing just the child if process group kill fails
            try {
                process.kill(pid, "SIGKILL");
            }
            catch {
                // Process already dead
            }
        }
    }
}

const EXIT_STDIO_GRACE_MS = 100;
function waitForChildProcess(child) {
    return new Promise((resolve, reject) => {
        let settled = false;
        let exited = false;
        let exitCode = null;
        let postExitTimer;
        let stdoutEnded = child.stdout === null;
        let stderrEnded = child.stderr === null;
        const cleanup = () => {
            if (postExitTimer) {
                clearTimeout(postExitTimer);
                postExitTimer = undefined;
            }
            child.removeListener("error", onError);
            child.removeListener("exit", onExit);
            child.removeListener("close", onClose);
            child.stdout?.removeListener("end", onStdoutEnd);
            child.stderr?.removeListener("end", onStderrEnd);
            child.stdout?.removeListener("data", onData);
            child.stderr?.removeListener("data", onData);
        };
        const finalize = (code) => {
            if (settled)
                return;
            settled = true;
            cleanup();
            child.stdout?.destroy();
            child.stderr?.destroy();
            resolve(code);
        };
        const maybeFinalizeAfterExit = () => {
            if (!exited || settled)
                return;
            if (stdoutEnded && stderrEnded) {
                finalize(exitCode);
            }
        };
        const armIdleTimer = () => {
            if (postExitTimer)
                clearTimeout(postExitTimer);
            postExitTimer = setTimeout(() => finalize(exitCode), EXIT_STDIO_GRACE_MS);
        };
        const onData = () => {
            // Output is still arriving after exit; defer finalizing so we don't
            // destroy the stream mid-write and truncate the tail.
            if (exited && !settled)
                armIdleTimer();
        };
        const onStdoutEnd = () => {
            stdoutEnded = true;
            maybeFinalizeAfterExit();
        };
        const onStderrEnd = () => {
            stderrEnded = true;
            maybeFinalizeAfterExit();
        };
        const onError = (err) => {
            if (settled)
                return;
            settled = true;
            cleanup();
            reject(err);
        };
        const onExit = (code) => {
            exited = true;
            exitCode = code;
            maybeFinalizeAfterExit();
            if (!settled) {
                armIdleTimer();
            }
        };
        const onClose = (code) => {
            finalize(code);
        };
        child.stdout?.once("end", onStdoutEnd);
        child.stderr?.once("end", onStderrEnd);
        child.stdout?.on("data", onData);
        child.stderr?.on("data", onData);
        child.once("error", onError);
        child.once("exit", onExit);
        child.once("close", onClose);
    });
}

// Extension reloads can create several instances of this module in one host.
function trackedShellChildren() {
    const key = Symbol.for("typo.extension-shell-children");
    if (!globalThis[key]) {
        const children = new Set();
        process.once("exit", () => {
            for (const pid of children) killProcessTree(pid);
        });
        globalThis[key] = children;
    }
    return globalThis[key];
}

function createLocalShellOperations(shellName, resolveShellConfig) {
    return {
        exec: async (command, cwd, { onData, signal, timeout, env }) => {
            const timeoutMs = resolveTimeoutMs(timeout);
            if (signal?.aborted) {
                throw new Error("aborted");
            }
            const shellConfig = resolveShellConfig();
            try {
                await fsAccess(cwd, fsConstants.F_OK);
            }
            catch {
                throw new Error(`Working directory does not exist: ${cwd}\nCannot execute ${shellName} commands.`);
            }
            const commandFromStdin = shellConfig.commandTransport === "stdin";
            const child = spawn(shellConfig.shell, commandFromStdin ? shellConfig.args : [...shellConfig.args, command], {
                cwd,
                detached: process.platform !== "win32",
                env: env ?? getShellEnv(),
                stdio: [commandFromStdin ? "pipe" : "ignore", "pipe", "pipe"],
                windowsHide: true,
            });
            if (commandFromStdin) {
                child.stdin?.on("error", () => { });
                child.stdin?.end(command);
            }
            if (child.pid)
                trackedShellChildren().add(child.pid);
            let timedOut = false;
            let timeoutHandle;
            const onAbort = () => {
                if (child.pid)
                    killProcessTree(child.pid);
            };
            try {
                // Set timeout if provided.
                if (timeoutMs !== undefined) {
                    timeoutHandle = setTimeout(() => {
                        timedOut = true;
                        if (child.pid)
                            killProcessTree(child.pid);
                    }, timeoutMs);
                }
                // Stream stdout and stderr.
                child.stdout?.on("data", onData);
                child.stderr?.on("data", onData);
                // Handle abort signal by killing the entire process tree.
                if (signal) {
                    if (signal.aborted)
                        onAbort();
                    else
                        signal.addEventListener("abort", onAbort, { once: true });
                }
                // Handle shell spawn errors and wait for the process to terminate without hanging
                // on inherited stdio handles held by detached descendants.
                const exitCode = await waitForChildProcess(child);
                if (signal?.aborted) {
                    throw new Error("aborted");
                }
                if (timedOut) {
                    throw new Error(`timeout:${timeout}`);
                }
                // A signal-killed shell has no exit code. Use the standard shell convention so
                // callers do not mistake the termination for a successful command.
                const signalCode = child.signalCode;
                return { exitCode: exitCode ?? (signalCode ? 128 + (osConstants.signals[signalCode] ?? 0) : 1) };
            }
            finally {
                if (child.pid)
                    trackedShellChildren().delete(child.pid);
                if (timeoutHandle)
                    clearTimeout(timeoutHandle);
                if (signal)
                    signal.removeEventListener("abort", onAbort);
            }
        },
    };
}

export function createLocalBashOperations(options) {
    return createLocalShellOperations("bash", () => getShellConfig(options?.shellPath));
}

const UTF8_OUTPUT_PREFIX = "try { [Console]::OutputEncoding=[System.Text.Encoding]::UTF8 } catch {}\n";

export function createLocalPowerShellOperations() {
    const operations = createLocalShellOperations("PowerShell", getPowerShellConfig);
    return {
        exec: (command, cwd, options) => operations.exec(`${UTF8_OUTPUT_PREFIX}${command}`, cwd, options),
    };
}

// Port of Pi's packages/coding-agent/src/core/tools/output-accumulator.ts.
//
// Incrementally tracks streaming output with bounded memory: chunks are decoded
// with a streaming UTF-8 decoder, only a decoded tail is kept for display
// snapshots, and the complete output moves to a temp file once it no longer fits.
class OutputAccumulator {
    constructor(options = {}) {
        this.maxLines = options.maxLines ?? DEFAULT_MAX_LINES;
        this.maxBytes = options.maxBytes ?? DEFAULT_MAX_BYTES;
        this.maxRollingBytes = Math.max(this.maxBytes * 2, 1);
        this.tempFilePrefix = options.tempFilePrefix ?? "pi-output";
        this.decoder = new TextDecoder();
        this.rawChunks = [];
        this.tailText = "";
        this.tailBytes = 0;
        this.tailStartsAtLineBoundary = true;
        this.totalRawBytes = 0;
        this.totalDecodedBytes = 0;
        this.completedLines = 0;
        this.totalLines = 0;
        this.currentLineBytes = 0;
        this.hasOpenLine = false;
        this.finished = false;
        this.tempFilePath = undefined;
        this.tempFileStream = undefined;
    }
    append(data) {
        if (this.finished) throw new Error("Cannot append to a finished output accumulator");
        this.totalRawBytes += data.length;
        this.appendDecodedText(this.decoder.decode(data, {stream: true}));
        if (this.tempFileStream || this.shouldUseTempFile()) {
            this.ensureTempFile();
            this.tempFileStream?.write(data);
        } else if (data.length > 0) {
            this.rawChunks.push(data);
        }
    }
    finish() {
        if (this.finished) return;
        this.finished = true;
        this.appendDecodedText(this.decoder.decode());
        if (this.shouldUseTempFile()) this.ensureTempFile();
    }
    snapshot(options = {}) {
        const tailTruncation = truncateTail(this.getSnapshotText(), {maxLines: this.maxLines, maxBytes: this.maxBytes});
        const truncated = this.totalLines > this.maxLines || this.totalDecodedBytes > this.maxBytes;
        const truncatedBy = truncated
            ? (tailTruncation.truncatedBy ?? (this.totalDecodedBytes > this.maxBytes ? "bytes" : "lines"))
            : null;
        const truncation = {...tailTruncation, truncated, truncatedBy, totalLines: this.totalLines,
            totalBytes: this.totalDecodedBytes, maxLines: this.maxLines, maxBytes: this.maxBytes};
        if (options.persistIfTruncated && truncation.truncated) this.ensureTempFile();
        return {content: truncation.content, truncation, fullOutputPath: this.tempFilePath};
    }
    async closeTempFile() {
        if (!this.tempFileStream) return;
        const stream = this.tempFileStream;
        this.tempFileStream = undefined;
        if (stream.errored) { this.tempFileFailed = true; return; }
        await new Promise((resolve) => {
            stream.once("error", resolve);
            stream.once("finish", resolve);
            stream.end();
        });
    }
    // The complete output, for callers that can take more than the display snapshot. Call after
    // finish() and closeTempFile(). Output longer than maxBytes keeps its first and last maxBytes/2
    // bytes around an omission marker.
    async readFullOutput(maxBytes) {
        if (this.tempFileFailed) return {content: this.getSnapshotText(), truncated: true};
        if (!this.tempFilePath) return {content: new TextDecoder().decode(Buffer.concat(this.rawChunks)), truncated: false};
        const file = await fsOpen(this.tempFilePath, "r");
        try {
            const size = (await file.stat()).size;
            if (size <= maxBytes) return {content: new TextDecoder().decode(await file.readFile()), truncated: false};
            const headBytes = Math.floor(maxBytes / 2);
            const tailBytes = maxBytes - headBytes;
            const head = Buffer.alloc(headBytes);
            const tail = Buffer.alloc(tailBytes);
            await file.read(head, 0, headBytes, 0);
            await file.read(tail, 0, tailBytes, size - tailBytes);
            // Cut at character boundaries: streaming decode holds back an incomplete trailing sequence,
            // and the tail skips leading continuation bytes.
            const headText = new TextDecoder().decode(head, {stream: true});
            let tailStart = 0;
            while (tailStart < tail.length && (tail[tailStart] & 0xc0) === 0x80) tailStart++;
            const tailText = new TextDecoder().decode(tail.subarray(tailStart));
            const omitted = size - headBytes - tailBytes;
            return {content: `${headText}\n\n[... ${omitted} bytes omitted ...]\n\n${tailText}`, truncated: true};
        } finally {
            await file.close();
        }
    }
    getLastLineBytes() { return this.currentLineBytes; }
    appendDecodedText(text) {
        if (text.length === 0) return;
        const bytes = Buffer.byteLength(text, "utf-8");
        this.totalDecodedBytes += bytes;
        this.tailText += text;
        this.tailBytes += bytes;
        if (this.tailBytes > this.maxRollingBytes * 2) this.trimTail();
        let newlines = 0;
        let lastNewline = -1;
        for (let i = text.indexOf("\n"); i !== -1; i = text.indexOf("\n", i + 1)) {
            newlines++;
            lastNewline = i;
        }
        if (newlines === 0) {
            this.currentLineBytes += bytes;
            this.hasOpenLine = true;
        } else {
            this.completedLines += newlines;
            const tail = text.slice(lastNewline + 1);
            this.currentLineBytes = Buffer.byteLength(tail, "utf-8");
            this.hasOpenLine = tail.length > 0;
        }
        this.totalLines = this.completedLines + (this.hasOpenLine ? 1 : 0);
    }
    trimTail() {
        const buffer = Buffer.from(this.tailText, "utf-8");
        if (buffer.length <= this.maxRollingBytes) {
            this.tailBytes = buffer.length;
            return;
        }
        let start = buffer.length - this.maxRollingBytes;
        while (start < buffer.length && (buffer[start] & 0xc0) === 0x80) start++;
        this.tailStartsAtLineBoundary = start === 0 ? this.tailStartsAtLineBoundary : buffer[start - 1] === 0x0a;
        this.tailText = buffer.subarray(start).toString("utf-8");
        this.tailBytes = Buffer.byteLength(this.tailText, "utf-8");
    }
    getSnapshotText() {
        if (this.tailStartsAtLineBoundary) return this.tailText;
        const firstNewline = this.tailText.indexOf("\n");
        return firstNewline === -1 ? this.tailText : this.tailText.slice(firstNewline + 1);
    }
    shouldUseTempFile() {
        return this.totalRawBytes > this.maxBytes || this.totalDecodedBytes > this.maxBytes
            || this.totalLines > this.maxLines;
    }
    ensureTempFile() {
        if (this.tempFilePath) return;
        this.tempFilePath = path.join(tmpdir(), `${this.tempFilePrefix}-${randomBytes(8).toString("hex")}.log`);
        this.tempFileStream = createWriteStream(this.tempFilePath);
        // Without a listener a full or missing temp directory ends the host.
        this.tempFileStream.on("error", () => { this.tempFileFailed = true; });
        for (const chunk of this.rawChunks) this.tempFileStream.write(chunk);
        this.rawChunks = [];
    }
}

function createShellToolDefinition(cwd, config, options = {}) {
    const operations = options.operations ?? createLocalBashOperations(options);
    const exposeSessionEnvironment = options.exposeSessionEnvironment ?? true;
    return {
        name: config.name, label: config.label,
        description: `Execute a ${config.shellName} command in the current working directory. Returns stdout and stderr. Output is truncated to last ${DEFAULT_MAX_LINES} lines or ${DEFAULT_MAX_BYTES / 1024}KB (whichever is hit first). If truncated, full output is saved to a temp file. Optionally provide a timeout in seconds.`,
        promptSnippet: config.promptSnippet,
        promptGuidelines: exposeSessionEnvironment && config.promptGuidelines ? [...config.promptGuidelines] : undefined,
        parameters: {type: "object", properties: {
            command: {type: "string", description: "Shell command to execute"},
            timeout: {type: "number", description: "Timeout in seconds (optional, no default timeout)"},
        }, required: ["command"]},
        outputSchema: {type: "object", properties: {
            output: {type: "string", description: "Combined stdout and stderr, possibly truncated"},
            truncated: {type: "boolean"},
            full_output_path: {type: "string", description: "Full output, when truncated"},
            exit_code: {type: "number"},
            wall_time_seconds: {type: "number"},
        }, required: ["output", "truncated", "exit_code", "wall_time_seconds"]},
        constrainedSampling: {type: "json_schema", strict: "prefer"},
        async execute(_toolCallId, {command, timeout}, signal, onUpdate, ctx) {
            const resolvedCommand = options.commandPrefix ? `${options.commandPrefix}\n${command}` : command;
            const env = getShellEnv();
            for (const key of ["PI_SESSION_ID", "PI_SESSION_FILE", "PI_PROVIDER", "PI_MODEL", "PI_REASONING_LEVEL"]) delete env[key];
            if (exposeSessionEnvironment && ctx) {
                try {
                    env.PI_SESSION_ID = ctx.sessionManager?.getSessionId?.();
                    const file = ctx.sessionManager?.getSessionFile?.();
                    if (file) env.PI_SESSION_FILE = file;
                    if (ctx.model) { env.PI_PROVIDER = ctx.model.provider; env.PI_MODEL = ctx.model.id; }
                    if (ctx.thinkingLevel) env.PI_REASONING_LEVEL = ctx.thinkingLevel;
                } catch {}
            }
            let spawnContext = {command: resolvedCommand, cwd: ctx?.cwd || cwd, env};
            if (options.spawnHook) spawnContext = options.spawnHook(spawnContext);
            const output = new OutputAccumulator({tempFilePrefix: config.tempFilePrefix});
            let acceptingOutput = true;
            let updateTimer;
            let updateDirty = false;
            let lastUpdateAt = 0;
            const emitOutputUpdate = () => {
                if (!onUpdate || !updateDirty) return;
                updateDirty = false;
                lastUpdateAt = Date.now();
                const snapshot = output.snapshot({persistIfTruncated: true});
                onUpdate({content: [{type: "text", text: snapshot.content || ""}], details: {
                    truncation: snapshot.truncation.truncated ? snapshot.truncation : undefined,
                    fullOutputPath: snapshot.fullOutputPath}});
            };
            const clearUpdateTimer = () => {
                if (updateTimer) { clearTimeout(updateTimer); updateTimer = undefined; }
            };
            const scheduleOutputUpdate = () => {
                if (!onUpdate) return;
                updateDirty = true;
                const delay = BASH_UPDATE_THROTTLE_MS - (Date.now() - lastUpdateAt);
                if (delay <= 0) { clearUpdateTimer(); emitOutputUpdate(); return; }
                updateTimer ??= setTimeout(() => { updateTimer = undefined; emitOutputUpdate(); }, delay);
            };
            if (onUpdate) onUpdate({content: [], details: undefined});
            const handleData = (data) => {
                if (!acceptingOutput) return;
                output.append(data);
                scheduleOutputUpdate();
            };
            const finishOutput = async () => {
                acceptingOutput = false;
                output.finish();
                clearUpdateTimer();
                emitOutputUpdate();
                const snapshot = output.snapshot({persistIfTruncated: true});
                await output.closeTempFile();
                return output.tempFileFailed ? {...snapshot, fullOutputPath: undefined} : snapshot;
            };
            const formatOutput = (snapshot, empty = "(no output)") => {
                const truncation = snapshot.truncation;
                let text = snapshot.content || empty;
                let details;
                if (truncation.truncated) {
                    details = {truncation, fullOutputPath: snapshot.fullOutputPath};
                    const full = snapshot.fullOutputPath ? `. Full output: ${snapshot.fullOutputPath}` : "";
                    const startLine = truncation.totalLines - truncation.outputLines + 1;
                    const endLine = truncation.totalLines;
                    if (truncation.lastLinePartial) text += `\n\n[Showing last ${formatSize(truncation.outputBytes)} of line ${endLine} (line is ${formatSize(output.getLastLineBytes())})${full}]`;
                    else if (truncation.truncatedBy === "lines") text += `\n\n[Showing lines ${startLine}-${endLine} of ${truncation.totalLines}${full}]`;
                    else text += `\n\n[Showing lines ${startLine}-${endLine} of ${truncation.totalLines} (${formatSize(DEFAULT_MAX_BYTES)} limit)${full}]`;
                }
                return {text, details};
            };
            const appendStatus = (text, status) => `${text ? `${text}\n\n` : ""}${status}`;
            const startedAt = performance.now();
            try {
                let exitCode;
                try {
                    const result = await operations.exec(spawnContext.command, spawnContext.cwd, {onData: handleData, signal, timeout, env: spawnContext.env});
                    exitCode = result.exitCode;
                } catch (error) {
                    const {text} = formatOutput(await finishOutput(), "");
                    if (error instanceof Error && error.message === "aborted") throw new Error(appendStatus(text, "Command aborted"));
                    if (error instanceof Error && error.message.startsWith("timeout:")) throw new Error(appendStatus(text, `Command timed out after ${error.message.split(":")[1]} seconds`));
                    throw error;
                }
                const snapshot = await finishOutput();
                const {text: outputText, details} = formatOutput(snapshot);
                if (exitCode === null) throw new Error(appendStatus(outputText, "Command terminated without an exit code"));
                const wallTimeSeconds = Math.round((performance.now() - startedAt) / 100) / 10;
                const fullOutput = await output.readFullOutput(STRUCTURED_OUTPUT_MAX_BYTES);
                const structuredContent = {output: fullOutput.content, truncated: fullOutput.truncated,
                    ...(fullOutput.truncated && snapshot.fullOutputPath ? {full_output_path: snapshot.fullOutputPath} : {}),
                    exit_code: exitCode, wall_time_seconds: wallTimeSeconds};
                if (exitCode !== 0) return {content: [{type: "text", text: appendStatus(outputText, `Command exited with code ${exitCode}`)}], details, structuredContent, isError: true};
                return {content: [{type: "text", text: outputText}], details, structuredContent};
            } finally {
                clearUpdateTimer();
            }
        },
        ...renderer(config.name),
    };
}

export function createBashToolDefinition(cwd, options) {
    return createShellToolDefinition(cwd, {name: "bash", label: "bash", shellName: "bash", prompt: "$",
        promptSnippet: "Execute bash commands (ls, grep, find, etc.)",
        promptGuidelines: ["You can inspect PI_* environment variables for current model and session details."],
        tempFilePrefix: "pi-bash"}, options);
}
export function createPowerShellToolDefinition(cwd, options) {
    return createShellToolDefinition(cwd, {name: "powershell", label: "powershell", shellName: "PowerShell", prompt: "PS>",
        promptSnippet: "Execute PowerShell commands", tempFilePrefix: "pi-powershell",
        promptGuidelines: ["You can inspect PI_* environment variables for current model and session details."]},
        {...options, operations: options?.operations ?? createLocalPowerShellOperations()});
}

function wrapToolDefinition(definition, ctxFactory) {
    return {
        name: definition.name, label: definition.label, description: definition.description,
        parameters: definition.parameters, outputSchema: definition.outputSchema,
        constrainedSampling: definition.constrainedSampling, prepareArguments: definition.prepareArguments,
        executionMode: definition.executionMode,
        execute: (toolCallId, params, signal, onUpdate, ctx) => definition.execute(toolCallId, params, signal, onUpdate, ctx ?? ctxFactory?.(toolCallId, signal)),
    };
}
export function wrapToolDefinitions(definitions, ctxFactory) { return definitions.map((definition) => wrapToolDefinition(definition, ctxFactory)); }
export function createToolDefinitionFromAgentTool(tool) {
    return {name: tool.name, label: tool.label, description: tool.description, parameters: tool.parameters,
        outputSchema: tool.outputSchema, constrainedSampling: tool.constrainedSampling,
        prepareArguments: tool.prepareArguments, executionMode: tool.executionMode,
        execute: async (toolCallId, params, signal, onUpdate) => tool.execute(toolCallId, params, signal, onUpdate)};
}

export function createReadToolDefinition(cwd, options = {}) {
    const operations = options.operations ?? {readFile: (file) => fsReadFile(file), access: (file) => fsAccess(file, fsConstants.R_OK), detectImageMimeType: (file) => detectMime(file)};
    return {
        name: "read", label: "read",
        description: `Read the contents of a file. Supports text files and images (jpg, png, gif, webp, bmp). Images are sent as attachments. For text files, output is truncated to ${DEFAULT_MAX_LINES} lines or ${DEFAULT_MAX_BYTES / 1024}KB (whichever is hit first). Use offset/limit for large files. When you need the full file, continue with offset until complete.`,
        promptSnippet: "Read file contents", promptGuidelines: ["Use read to examine files instead of cat or sed."],
        parameters: {type: "object", properties: {path: {type: "string", description: "Path to the file to read (relative or absolute)"},
            offset: {type: "number", description: "Line number to start reading from (1-indexed)"},
            limit: {type: "number", description: "Maximum number of lines to read"}}, required: ["path"], additionalProperties: false},
        async execute(_toolCallId, {path: filePath, offset, limit}, signal, _onUpdate, ctx) {
            if (signal?.aborted) throw new Error("Operation aborted");
            const absolutePath = await resolveReadPathAsync(filePath, ctx?.cwd || cwd);
            await operations.access(absolutePath);
            if (signal?.aborted) throw new Error("Operation aborted");
            const mimeType = operations.detectImageMimeType ? await operations.detectImageMimeType(absolutePath) : undefined;
            if (mimeType) {
                const buffer = await operations.readFile(absolutePath);
                return {content: [{type: "text", text: `Read image file [${mimeType}]`}, {type: "image", data: buffer.toString("base64"), mimeType}], details: undefined};
            }
            const textContent = (await operations.readFile(absolutePath)).toString("utf-8");
            const allLines = textContent.split("\n");
            const totalFileLines = allLines.length;
            const startLine = offset ? Math.max(0, offset - 1) : 0;
            const startLineDisplay = startLine + 1;
            if (startLine >= allLines.length) throw new Error(`Offset ${offset} is beyond end of file (${allLines.length} lines total)`);
            let selectedContent;
            let userLimitedLines;
            if (limit !== undefined) {
                const endLine = Math.min(startLine + limit, allLines.length);
                selectedContent = allLines.slice(startLine, endLine).join("\n");
                userLimitedLines = endLine - startLine;
            } else selectedContent = allLines.slice(startLine).join("\n");
            const truncation = truncateHead(selectedContent);
            let outputText;
            let details;
            if (truncation.firstLineExceedsLimit) {
                outputText = `[Line ${startLineDisplay} is ${formatSize(Buffer.byteLength(allLines[startLine], "utf-8"))}, exceeds ${formatSize(DEFAULT_MAX_BYTES)} limit. Use bash: sed -n '${startLineDisplay}p' ${filePath} | head -c ${DEFAULT_MAX_BYTES}]`;
                details = {truncation};
            } else if (truncation.truncated) {
                const endLineDisplay = startLineDisplay + truncation.outputLines - 1;
                outputText = truncation.content;
                if (truncation.truncatedBy === "lines") outputText += `\n\n[Showing lines ${startLineDisplay}-${endLineDisplay} of ${totalFileLines}. Use offset=${endLineDisplay + 1} to continue.]`;
                else outputText += `\n\n[Showing lines ${startLineDisplay}-${endLineDisplay} of ${totalFileLines} (${formatSize(DEFAULT_MAX_BYTES)} limit). Use offset=${endLineDisplay + 1} to continue.]`;
                details = {truncation};
            } else if (userLimitedLines !== undefined && startLine + userLimitedLines < allLines.length) {
                outputText = `${truncation.content}\n\n[${allLines.length - (startLine + userLimitedLines)} more lines in file. Use offset=${startLine + userLimitedLines + 1} to continue.]`;
            } else outputText = truncation.content;
            return {content: [{type: "text", text: outputText}], details};
        },
        ...renderer("read"),
    };
}

export function createWriteToolDefinition(cwd, options = {}) {
    const operations = options.operations ?? {writeFile: (file, content) => fsWriteFile(file, content, "utf-8"), mkdir: (dir) => fsMkdir(dir, {recursive: true}).then(() => {})};
    return {
        name: "write", label: "write",
        description: "Write content to a file. Creates the file if it doesn't exist, overwrites if it does. Automatically creates parent directories.",
        promptSnippet: "Create or overwrite files", promptGuidelines: ["Use write only for new files or complete rewrites."],
        parameters: {type: "object", properties: {path: {type: "string", description: "Path to the file to write (relative or absolute)"},
            content: {type: "string", description: "Content to write to the file"}}, required: ["path", "content"], additionalProperties: false},
        async execute(_toolCallId, {path: filePath, content}, signal, _onUpdate, ctx) {
            const absolutePath = resolveToCwd(filePath, ctx?.cwd || cwd);
            return withFileMutationQueue(absolutePath, async () => {
                if (signal?.aborted) throw new Error("Operation aborted");
                await operations.mkdir(path.dirname(absolutePath));
                if (signal?.aborted) throw new Error("Operation aborted");
                await operations.writeFile(absolutePath, content);
                if (signal?.aborted) throw new Error("Operation aborted");
                return {content: [{type: "text", text: `Successfully wrote to ${filePath}`}], details: undefined};
            });
        },
        ...renderer("write"),
    };
}

function detectLineEnding(content) {
    const crlf = content.indexOf("\r\n");
    const lf = content.indexOf("\n");
    if (lf === -1 || crlf === -1) return "\n";
    return crlf < lf ? "\r\n" : "\n";
}
function normalizeToLF(text) { return text.replace(/\r\n/g, "\n").replace(/\r/g, "\n"); }
function restoreLineEndings(text, ending) { return ending === "\r\n" ? text.replace(/\n/g, "\r\n") : text; }
function normalizeForFuzzyMatch(text) {
    return text.normalize("NFKC").split("\n").map((line) => line.trimEnd()).join("\n")
        .replace(/[\u2018\u2019\u201A\u201B]/g, "'").replace(/[\u201C\u201D\u201E\u201F]/g, '"')
        .replace(/[\u2010\u2011\u2012\u2013\u2014\u2015\u2212]/g, "-")
        .replace(/[\u00A0\u2002-\u200A\u202F\u205F\u3000]/g, " ");
}
// Where `oldText` occurs in normalized `base`. Normalizing drops trailing whitespace,
// so when `oldText` ends in some, only a match that ends its line counts: `foo ` must
// not match inside `foobar`.
function fuzzyMatches(base, oldText) {
    const needle = normalizeForFuzzyMatch(oldText);
    const lastLine = oldText.slice(oldText.lastIndexOf("\n") + 1).normalize("NFKC");
    const wholeLine = needle !== "" && !needle.endsWith("\n") && /\s$/.test(lastLine);
    const found = [];
    for (let from = 0; needle !== "" && from <= base.length;) {
        const at = base.indexOf(needle, from);
        if (at === -1) break;
        const end = at + needle.length;
        if (!wholeLine || end === base.length || base[end] === "\n") {
            found.push(at);
            from = end;
        } else from = at + 1;
    }
    return found;
}
// Counted as the built-in tool counts: every exact copy makes the text ambiguous.
function countOccurrences(content, search) {
    const base = normalizeForFuzzyMatch(content);
    const needle = normalizeForFuzzyMatch(search);
    if (needle === "") return Math.max(0, base.length - 1);
    if (content.includes(search)) return base.split(needle).length - 1;
    return fuzzyMatches(base, search).length;
}
// Exact match first; otherwise both sides are matched in normalized space.
function findEditText(content, oldText) {
    const index = content.indexOf(oldText);
    if (index !== -1) return {index, length: oldText.length, fuzzy: false};
    const needle = normalizeForFuzzyMatch(oldText);
    return {index: fuzzyMatches(normalizeForFuzzyMatch(content), oldText)[0] ?? -1, length: needle.length, fuzzy: true};
}
function replaceSpans(content, replacements, offset = 0) {
    let result = content;
    for (let i = replacements.length - 1; i >= 0; i--) {
        const {index, length, newText} = replacements[i];
        result = result.slice(0, index - offset) + newText + result.slice(index - offset + length);
    }
    return result;
}
// `base` is the normalized view of `original`. Only the lines a replacement
// touches come from `base`; every other line keeps its original bytes.
function replacePreservingLines(original, base, replacements) {
    const lines = (text) => text.match(/[^\n]*\n|[^\n]+/g) ?? [];
    const originalLines = lines(original);
    let offset = 0;
    const spans = lines(base).map((line) => ({start: offset, end: offset += line.length}));
    // A last line of only whitespace with no newline normalizes to nothing.
    if (originalLines.length === spans.length + 1) spans.push({start: offset, end: offset});
    if (originalLines.length !== spans.length) throw new Error("Cannot preserve unchanged lines because the base content has a different line count.");
    const groups = [];
    for (const replacement of replacements) {
        const startLine = spans.findIndex((span) => replacement.index >= span.start && replacement.index < span.end);
        let endLine = startLine;
        while (endLine >= 0 && endLine < spans.length && spans[endLine].end < replacement.index + replacement.length) endLine++;
        if (startLine < 0 || endLine >= spans.length) throw new Error("Replacement range is outside the base content.");
        const current = groups[groups.length - 1];
        if (current && startLine < current.endLine) {
            current.endLine = Math.max(current.endLine, endLine + 1);
            current.replacements.push(replacement);
        } else groups.push({startLine, endLine: endLine + 1, replacements: [replacement]});
    }
    let next = 0;
    let result = "";
    for (const group of groups) {
        const start = spans[group.startLine].start;
        result += originalLines.slice(next, group.startLine).join("")
            + replaceSpans(base.slice(start, spans[group.endLine - 1].end), group.replacements, start);
        next = group.endLine;
    }
    return result + originalLines.slice(next).join("");
}
function applyEdits(content, edits, filePath) {
    const normalized = edits.map((edit) => ({oldText: normalizeToLF(edit.oldText), newText: normalizeToLF(edit.newText)}));
    for (let i = 0; i < normalized.length; i++) {
        if (normalized[i].oldText.length === 0) {
            throw new Error(normalized.length === 1 ? `oldText must not be empty in ${filePath}.` : `edits[${i}].oldText must not be empty in ${filePath}.`);
        }
    }
    const useFuzzy = normalized.some((edit) => findEditText(content, edit.oldText).fuzzy);
    const replacementBase = useFuzzy ? normalizeForFuzzyMatch(content) : content;
    const matched = [];
    for (let i = 0; i < normalized.length; i++) {
        const edit = normalized[i];
        const {index, length} = findEditText(replacementBase, edit.oldText);
        if (index === -1) {
            throw new Error(normalized.length === 1
                ? `Could not find the exact text in ${filePath}. The old text must match exactly including all whitespace and newlines.`
                : `Could not find edits[${i}] in ${filePath}. The oldText must match exactly including all whitespace and newlines.`);
        }
        const occurrences = countOccurrences(replacementBase, edit.oldText);
        if (occurrences > 1) {
            throw new Error(normalized.length === 1
                ? `Found ${occurrences} occurrences of the text in ${filePath}. The text must be unique. Please provide more context to make it unique.`
                : `Found ${occurrences} occurrences of edits[${i}] in ${filePath}. Each oldText must be unique. Please provide more context to make it unique.`);
        }
        matched.push({editIndex: i, index, length, newText: edit.newText});
    }
    matched.sort((a, b) => a.index - b.index);
    for (let i = 1; i < matched.length; i++) {
        if (matched[i - 1].index + matched[i - 1].length > matched[i].index) {
            throw new Error(`edits[${matched[i - 1].editIndex}] and edits[${matched[i].editIndex}] overlap in ${filePath}. Merge them into one edit or target disjoint regions.`);
        }
    }
    const result = useFuzzy
        ? replacePreservingLines(content, replacementBase, matched)
        : replaceSpans(replacementBase, matched);
    if (content === result) {
        throw new Error(normalized.length === 1
            ? `No changes made to ${filePath}. The replacement produced identical content. This might indicate an issue with special characters or the text not existing as expected.`
            : `No changes made to ${filePath}. The replacements produced identical content.`);
    }
    return {baseContent: content, newContent: result};
}
function tokenizeDiffLines(value) {
    const raw = value.split(/(\n|\r\n)/);
    if (!raw[raw.length - 1]) raw.pop();
    const tokens = [];
    for (let i = 0; i < raw.length; i++) {
        if (i % 2) tokens[tokens.length - 1] += raw[i];
        else tokens.push(raw[i]);
    }
    return tokens.filter((token) => token);
}

// Line alignment adapted from jsdiff 8.0.4. Copyright (c) 2009–2015 Kevin Decker.
// See src/edit/JSDIFF-LICENSE.
function diffLineComponents(oldContent, newContent) {
    const oldTokens = tokenizeDiffLines(oldContent);
    const newTokens = tokenizeDiffLines(newContent);
    const bestPath = [{oldPos: -1, lastComponent: undefined}];
    let newPos = bestPath[0].oldPos;
    let oldPos = bestPath[0].oldPos;
    let commonPrefixCount = 0;
    while (newPos + 1 < newTokens.length && oldPos + 1 < oldTokens.length && oldTokens[oldPos + 1] === newTokens[newPos + 1]) {
        newPos++; oldPos++; commonPrefixCount++;
    }
    if (commonPrefixCount) bestPath[0].lastComponent = {count: commonPrefixCount, previousComponent: undefined, added: false, removed: false};
    bestPath[0].oldPos = oldPos;
    if (oldPos + 1 >= oldTokens.length && newPos + 1 >= newTokens.length) {
        return buildDiffValues(bestPath[0].lastComponent, newTokens, oldTokens);
    }
    let editLength = 1;
    let minDiagonalToConsider = -Infinity;
    let maxDiagonalToConsider = Infinity;
    while (editLength <= newTokens.length + oldTokens.length) {
        for (let diagonalPath = Math.max(minDiagonalToConsider, -editLength); diagonalPath <= Math.min(maxDiagonalToConsider, editLength); diagonalPath += 2) {
            let basePath;
            const removePath = bestPath[diagonalPath - 1];
            const addPath = bestPath[diagonalPath + 1];
            if (removePath) bestPath[diagonalPath - 1] = undefined;
            let canAdd = false;
            if (addPath) {
                const addPathNewPos = addPath.oldPos - diagonalPath;
                canAdd = 0 <= addPathNewPos && addPathNewPos < newTokens.length;
            }
            const canRemove = removePath && removePath.oldPos + 1 < oldTokens.length;
            if (!canAdd && !canRemove) {
                bestPath[diagonalPath] = undefined;
                continue;
            }
            if (!canRemove || (canAdd && removePath.oldPos < addPath.oldPos)) {
                basePath = addDiffPath(addPath, true, false, 0);
            } else {
                basePath = addDiffPath(removePath, false, true, 1);
            }
            let pathOldPos = basePath.oldPos;
            let pathNewPos = pathOldPos - diagonalPath;
            let commonCount = 0;
            while (pathNewPos + 1 < newTokens.length && pathOldPos + 1 < oldTokens.length && oldTokens[pathOldPos + 1] === newTokens[pathNewPos + 1]) {
                pathNewPos++; pathOldPos++; commonCount++;
            }
            if (commonCount) basePath.lastComponent = {count: commonCount, previousComponent: basePath.lastComponent, added: false, removed: false};
            basePath.oldPos = pathOldPos;
            newPos = pathNewPos;
            if (basePath.oldPos + 1 >= oldTokens.length && newPos + 1 >= newTokens.length) {
                return buildDiffValues(basePath.lastComponent, newTokens, oldTokens);
            }
            bestPath[diagonalPath] = basePath;
            if (basePath.oldPos + 1 >= oldTokens.length) maxDiagonalToConsider = Math.min(maxDiagonalToConsider, diagonalPath - 1);
            if (newPos + 1 >= newTokens.length) minDiagonalToConsider = Math.max(minDiagonalToConsider, diagonalPath + 1);
        }
        editLength++;
    }
    return [];
}
function addDiffPath(path, added, removed, oldPosInc) {
    const last = path.lastComponent;
    if (last && last.added === added && last.removed === removed) {
        return {oldPos: path.oldPos + oldPosInc, lastComponent: {count: last.count + 1, added, removed, previousComponent: last.previousComponent}};
    }
    return {oldPos: path.oldPos + oldPosInc, lastComponent: {count: 1, added, removed, previousComponent: last}};
}
function buildDiffValues(lastComponent, newTokens, oldTokens) {
    const components = [];
    let nextComponent;
    while (lastComponent) {
        components.push(lastComponent);
        nextComponent = lastComponent.previousComponent;
        delete lastComponent.previousComponent;
        lastComponent = nextComponent;
    }
    components.reverse();
    let newPos = 0;
    let oldPos = 0;
    for (const component of components) {
        if (!component.removed) {
            component.value = newTokens.slice(newPos, newPos + component.count).join("");
            newPos += component.count;
            if (!component.added) oldPos += component.count;
        } else {
            component.value = oldTokens.slice(oldPos, oldPos + component.count).join("");
            oldPos += component.count;
        }
    }
    return components;
}
function diffLines(oldContent, newContent) {
    const parts = diffLineComponents(oldContent, newContent);
    const output = [];
    const oldLines = oldContent.split("\n");
    const newLines = newContent.split("\n");
    const lineNumWidth = String(Math.max(oldLines.length, newLines.length)).length;
    let oldLineNum = 1;
    let newLineNum = 1;
    let lastWasChange = false;
    let firstChangedLine;
    const contextLines = 4;
    for (let i = 0; i < parts.length; i++) {
        const part = parts[i];
        const raw = part.value.split("\n");
        if (raw[raw.length - 1] === "") raw.pop();
        if (part.added || part.removed) {
            if (firstChangedLine === undefined) firstChangedLine = newLineNum;
            for (const line of raw) {
                if (part.added) {
                    output.push(`+${String(newLineNum).padStart(lineNumWidth, " ")} ${line}`);
                    newLineNum++;
                } else {
                    output.push(`-${String(oldLineNum).padStart(lineNumWidth, " ")} ${line}`);
                    oldLineNum++;
                }
            }
            lastWasChange = true;
        } else {
            const nextPartIsChange = i < parts.length - 1 && (parts[i + 1].added || parts[i + 1].removed);
            const hasLeadingChange = lastWasChange;
            const hasTrailingChange = nextPartIsChange;
            if (hasLeadingChange && hasTrailingChange) {
                if (raw.length <= contextLines * 2) {
                    for (const line of raw) {
                        output.push(` ${String(oldLineNum).padStart(lineNumWidth, " ")} ${line}`);
                        oldLineNum++; newLineNum++;
                    }
                } else {
                    const leadingLines = raw.slice(0, contextLines);
                    const trailingLines = raw.slice(raw.length - contextLines);
                    const skippedLines = raw.length - leadingLines.length - trailingLines.length;
                    for (const line of leadingLines) {
                        output.push(` ${String(oldLineNum).padStart(lineNumWidth, " ")} ${line}`);
                        oldLineNum++; newLineNum++;
                    }
                    output.push(` ${"".padStart(lineNumWidth, " ")} ...`);
                    oldLineNum += skippedLines; newLineNum += skippedLines;
                    for (const line of trailingLines) {
                        output.push(` ${String(oldLineNum).padStart(lineNumWidth, " ")} ${line}`);
                        oldLineNum++; newLineNum++;
                    }
                }
            } else if (hasLeadingChange) {
                const shownLines = raw.slice(0, contextLines);
                const skippedLines = raw.length - shownLines.length;
                for (const line of shownLines) {
                    output.push(` ${String(oldLineNum).padStart(lineNumWidth, " ")} ${line}`);
                    oldLineNum++; newLineNum++;
                }
                if (skippedLines > 0) {
                    output.push(` ${"".padStart(lineNumWidth, " ")} ...`);
                    oldLineNum += skippedLines; newLineNum += skippedLines;
                }
            } else if (hasTrailingChange) {
                const skippedLines = Math.max(0, raw.length - contextLines);
                if (skippedLines > 0) {
                    output.push(` ${"".padStart(lineNumWidth, " ")} ...`);
                    oldLineNum += skippedLines; newLineNum += skippedLines;
                }
                for (const line of raw.slice(skippedLines)) {
                    output.push(` ${String(oldLineNum).padStart(lineNumWidth, " ")} ${line}`);
                    oldLineNum++; newLineNum++;
                }
            } else {
                oldLineNum += raw.length; newLineNum += raw.length;
            }
            lastWasChange = false;
        }
    }
    return {diff: output.join("\n"), firstChangedLine};
}
function splitPatchLines(text) {
    const hasTrailingNl = text.endsWith("\n");
    const result = text.split("\n").map((line) => line + "\n");
    if (hasTrailingNl) result.pop();
    else result.push(result.pop().slice(0, -1));
    return result;
}
function structuredPatch(filePath, oldContent, newContent, context = 4) {
    const diff = diffLineComponents(oldContent, newContent);
    diff.push({value: "", lines: []});
    const hunks = [];
    let oldRangeStart = 0;
    let newRangeStart = 0;
    let curRange = [];
    let oldLine = 1;
    let newLine = 1;
    for (let i = 0; i < diff.length; i++) {
        const current = diff[i];
        const lines = current.lines ?? splitPatchLines(current.value);
        current.lines = lines;
        if (current.added || current.removed) {
            if (!oldRangeStart) {
                const prev = diff[i - 1];
                oldRangeStart = oldLine;
                newRangeStart = newLine;
                if (prev) {
                    curRange = context > 0 ? prev.lines.slice(-context).map((line) => ` ${line}`) : [];
                    oldRangeStart -= curRange.length;
                    newRangeStart -= curRange.length;
                }
            }
            for (const line of lines) curRange.push((current.added ? "+" : "-") + line);
            if (current.added) newLine += lines.length;
            else oldLine += lines.length;
        } else {
            if (oldRangeStart) {
                if (lines.length <= context * 2 && i < diff.length - 2) {
                    for (const line of lines) curRange.push(` ${line}`);
                } else {
                    const contextSize = Math.min(lines.length, context);
                    for (const line of lines.slice(0, contextSize)) curRange.push(` ${line}`);
                    hunks.push({oldStart: oldRangeStart, oldLines: oldLine - oldRangeStart + contextSize,
                        newStart: newRangeStart, newLines: newLine - newRangeStart + contextSize, lines: curRange});
                    oldRangeStart = 0; newRangeStart = 0; curRange = [];
                }
            }
            oldLine += lines.length; newLine += lines.length;
        }
    }
    for (const hunk of hunks) {
        for (let i = 0; i < hunk.lines.length; i++) {
            if (hunk.lines[i].endsWith("\n")) hunk.lines[i] = hunk.lines[i].slice(0, -1);
            else { hunk.lines.splice(i + 1, 0, "\\ No newline at end of file"); i++; }
        }
    }
    return {oldFileName: filePath, newFileName: filePath, hunks};
}
function unifiedPatch(filePath, oldContent, newContent) {
    const patch = structuredPatch(filePath, oldContent, newContent, 4);
    const output = [`--- ${patch.oldFileName}`, `+++ ${patch.newFileName}`];
    for (const hunk of patch.hunks) {
        if (hunk.oldLines === 0) hunk.oldStart -= 1;
        if (hunk.newLines === 0) hunk.newStart -= 1;
        output.push(`@@ -${hunk.oldStart},${hunk.oldLines} +${hunk.newStart},${hunk.newLines} @@`, ...hunk.lines);
    }
    return output.join("\n") + "\n";
}
function prepareEditArguments(input) {
    if (!input || typeof input !== "object") return input;
    const args = input;
    if (typeof args.edits === "string") {
        try {
            const parsed = JSON.parse(args.edits);
            if (Array.isArray(parsed)) args.edits = parsed;
            else if (parsed && typeof parsed.oldText === "string" && typeof parsed.newText === "string") args.edits = [parsed];
        } catch {}
    } else if (args.edits && !Array.isArray(args.edits) && typeof args.edits.oldText === "string" && typeof args.edits.newText === "string") args.edits = [args.edits];
    if (typeof args.oldText === "string" && typeof args.newText === "string") {
        const edits = Array.isArray(args.edits) ? [...args.edits] : [];
        edits.push({oldText: args.oldText, newText: args.newText});
        delete args.oldText; delete args.newText; args.edits = edits;
    }
    return args;
}
export function createEditToolDefinition(cwd, options = {}) {
    const operations = options.operations ?? {readFile: (file) => fsReadFile(file), writeFile: (file, content) => fsWriteFile(file, content, "utf-8"), access: (file) => fsAccess(file, fsConstants.R_OK | fsConstants.W_OK)};
    return {
        name: "edit", label: "edit",
        description: "Edit a single file using exact text replacement. Every edits[].oldText must match a unique, non-overlapping region of the original file. If two changes affect the same block or nearby lines, merge them into one edit instead of emitting overlapping edits. Do not include large unchanged regions just to connect distant changes.",
        promptSnippet: "Make precise file edits with exact text replacement, including multiple disjoint edits in one call",
        promptGuidelines: ["Use edit for precise changes (edits[].oldText must match exactly)"],
        parameters: {type: "object", properties: {path: {type: "string", description: "Path to the file to edit (relative or absolute)"},
            edits: {type: "array", description: "One or more targeted replacements. Each edit is matched against the original file, not incrementally.", items: {type: "object", properties: {oldText: {type: "string"}, newText: {type: "string"}}, required: ["oldText", "newText"]}}},
            required: ["path", "edits"], additionalProperties: false},
        renderShell: "self", prepareArguments: prepareEditArguments,
        async execute(_toolCallId, input, signal, _onUpdate, ctx) {
            if (!Array.isArray(input?.edits) || input.edits.length === 0) throw new Error("Edit tool input is invalid. edits must contain at least one replacement.");
            const filePath = input.path;
            const edits = input.edits;
            const absolutePath = resolveToCwd(filePath, ctx?.cwd || cwd);
            return withFileMutationQueue(absolutePath, async () => {
                if (signal?.aborted) throw new Error("Operation aborted");
                try { await operations.access(absolutePath); }
                catch (error) {
                    throw new Error(`Could not edit file: ${filePath}. ${error instanceof Error && "code" in error ? `Error code: ${error.code}` : String(error)}.`);
                }
                if (signal?.aborted) throw new Error("Operation aborted");
                const rawContent = (await operations.readFile(absolutePath)).toString("utf-8");
                const bom = rawContent.startsWith("\uFEFF") ? "\uFEFF" : "";
                const content = bom ? rawContent.slice(1) : rawContent;
                const ending = detectLineEnding(content);
                const normalized = normalizeToLF(content);
                const {baseContent, newContent} = applyEdits(normalized, edits, filePath);
                await operations.writeFile(absolutePath, bom + restoreLineEndings(newContent, ending));
                if (signal?.aborted) throw new Error("Operation aborted");
                const diff = diffLines(baseContent, newContent);
                return {content: [{type: "text", text: `Successfully replaced ${edits.length} block(s) in ${filePath}.`}],
                    details: {diff: diff.diff, patch: unifiedPatch(filePath, baseContent, newContent), firstChangedLine: diff.firstChangedLine}};
            });
        },
        ...renderer("edit"),
    };
}

function globToRegex(pattern) {
    let source = "";
    for (let i = 0; i < pattern.length; i++) {
        const char = pattern[i];
        if (char === "*") {
            if (pattern[i + 1] === "*") {
                while (pattern[i + 1] === "*") i++;
                if (pattern[i + 1] === "/") { i++; source += "(?:.*/)?"; }
                else source += ".*";
            } else source += "[^/]*";
        } else if (char === "?") source += "[^/]";
        else if (char === "[") {
            const end = pattern.indexOf("]", i + 1);
            if (end !== -1) { source += pattern.slice(i, end + 1); i = end; }
            else source += "\\[";
        } else source += char.replace(/[.+^${}()|\\]/g, "\\$&");
    }
    return new RegExp(`^${source}$`);
}
function matchesGlob(pattern, relativePath) {
    const normalized = relativePath.split(path.sep).join("/");
    const regex = globToRegex(pattern.split(path.sep).join("/"));
    return pattern.includes("/") ? regex.test(normalized) : regex.test(path.posix.basename(normalized));
}
async function walkFiles(root, signal) {
    const results = [];
    async function walk(directory) {
        if (signal?.aborted) throw new Error("Operation aborted");
        let entries;
        try { entries = await fsReaddir(directory, {withFileTypes: true}); } catch { return; }
        for (const entry of entries) {
            if (entry.name === "node_modules" || entry.name === ".git") continue;
            const full = path.join(directory, entry.name);
            if (entry.isDirectory()) await walk(full);
            else if (entry.isFile()) results.push(full);
        }
    }
    await walk(root);
    return results;
}
export function createFindToolDefinition(cwd, options = {}) {
    const custom = options.operations;
    return {
        name: "find", label: "find",
        description: `Search for files by glob pattern. Returns matching file paths relative to the search directory. Respects .gitignore. Output is truncated to 1000 results or ${DEFAULT_MAX_BYTES / 1024}KB (whichever is hit first).`,
        promptSnippet: "Find files by glob pattern (respects .gitignore)", parameters: {type: "object", properties: {
            pattern: {type: "string", description: "Glob pattern to match files, e.g. '*.ts', '**/*.json', or 'src/**/*.spec.ts'"},
            path: {type: "string", description: "Directory to search in (default: current directory)"},
            limit: {type: "number", description: "Maximum number of results (default: 1000)"}},
            required: ["pattern"], additionalProperties: false},
        async execute(_toolCallId, {pattern, path: searchDir, limit}, signal, _onUpdate, ctx) {
            if (signal?.aborted) throw new Error("Operation aborted");
            const searchPath = resolveToCwd(searchDir || ".", ctx?.cwd || cwd);
            const effectiveLimit = limit ?? 1000;
            if (custom?.glob) {
                if (!(await custom.exists(searchPath))) throw new Error(`Path not found: ${searchPath}`);
                if (signal?.aborted) throw new Error("Operation aborted");
                const results = await custom.glob(pattern, searchPath, {ignore: ["**/node_modules/**", "**/.git/**"], limit: effectiveLimit});
                if (signal?.aborted) throw new Error("Operation aborted");
                if (results.length === 0) return {content: [{type: "text", text: "No files found matching pattern"}], details: undefined};
                const relativized = results.map((file) => relativizeFindResultPath(file, searchPath));
                return formatFindResults(relativized, effectiveLimit, false);
            }
            if (!(await pathExists(searchPath))) throw new Error(`Path not found: ${searchPath}`);
            const fdPath = await resolveManagedTool("fd", ["fd", "fdfind"]);
            if (!fdPath) throw new Error("fd is not available and could not be downloaded");
            const args = ["--glob", "--color=never", "--hidden"];
            let insideGitRepo = false;
            for (let current = searchPath; ; ) {
                if (await pathExists(path.join(current, ".git"))) { insideGitRepo = true; break; }
                const parent = path.dirname(current);
                if (parent === current) break;
                current = parent;
            }
            if (!insideGitRepo) args.push("--no-require-git");
            args.push("--max-results", String(effectiveLimit));
            let effectivePattern = pattern;
            if (pattern.includes("/")) {
                args.push("--full-path");
                if (!pattern.startsWith("/") && !pattern.startsWith("**/") && pattern !== "**") effectivePattern = `**/${pattern}`;
                if (process.platform === "win32") effectivePattern = effectivePattern.replaceAll("/", String.raw`[/\\]`);
            }
            args.push("--", effectivePattern, searchPath);
            const {code, stdout, stderr} = await runProcess(fdPath, args, signal);
            const output = stdout.join("\n");
            if (code !== 0 && !output) throw new Error(stderr.trim() || `fd exited with code ${code}`);
            if (!output) return {content: [{type: "text", text: "No files found matching pattern"}], details: undefined};
            const relativized = [];
            for (const rawLine of stdout) {
                const line = rawLine.replace(/\r$/, "").trim();
                if (line) relativized.push(relativizeFindResultPath(line, searchPath));
            }
            return formatFindResults(relativized, effectiveLimit, true);
        },
        ...renderer("find"),
    };
}
function relativizeFindResultPath(resultPath, searchPath) {
    const hadTrailingSeparator = resultPath.endsWith(path.sep) || (path.sep === "\\" && resultPath.endsWith("/"));
    const relativePath = path.isAbsolute(resultPath) ? path.relative(searchPath, resultPath) : resultPath;
    const posixPath = relativePath.split(path.sep).join("/");
    return hadTrailingSeparator && !posixPath.endsWith("/") ? `${posixPath}/` : posixPath;
}
function formatFindResults(results, limit, includeLimitSuggestion) {
    if (results.length === 0) return {content: [{type: "text", text: "No files found matching pattern"}], details: undefined};
    const resultLimitReached = results.length >= limit;
    const truncation = truncateHead(results.join("\n"), {maxLines: Number.MAX_SAFE_INTEGER});
    let output = truncation.content;
    const details = {};
    const notices = [];
    if (resultLimitReached) {
        notices.push(includeLimitSuggestion ? `${limit} results limit reached. Use limit=${limit * 2} for more, or refine pattern` : `${limit} results limit reached`);
        details.resultLimitReached = limit;
    }
    if (truncation.truncated) { notices.push(`${formatSize(DEFAULT_MAX_BYTES)} limit reached`); details.truncation = truncation; }
    if (notices.length) output += `\n\n[${notices.join(". ")}]`;
    return {content: [{type: "text", text: output}], details: Object.keys(details).length ? details : undefined};
}
function runProcess(command, args, signal) {
    return new Promise((resolve, reject) => {
        const child = spawn(command, args, {stdio: ["ignore", "pipe", "pipe"]});
        const stdout = [];
        let stderr = "";
        let aborted = false;
        const onAbort = () => { aborted = true; if (!child.killed) child.kill(); };
        signal?.addEventListener("abort", onAbort, {once: true});
        const rl = createInterface({input: child.stdout});
        rl.on("line", (line) => stdout.push(line));
        child.stderr?.on("data", (chunk) => { stderr += chunk.toString(); });
        child.on("error", (error) => { signal?.removeEventListener("abort", onAbort); reject(new Error(error.message)); });
        child.on("close", (code) => {
            rl.close();
            signal?.removeEventListener("abort", onAbort);
            if (aborted) reject(new Error("Operation aborted"));
            else resolve({code, stdout, stderr});
        });
    });
}
export function createGrepToolDefinition(cwd, options = {}) {
    const custom = options.operations;
    const defaultOperations = {isDirectory: async (file) => (await fsStat(file)).isDirectory(), readFile: (file) => fsReadFile(file, "utf-8")};
    return {
        name: "grep", label: "grep",
        description: `Search file contents for a pattern. Returns matching lines with file paths and line numbers. Respects .gitignore. Output is truncated to 100 matches or ${DEFAULT_MAX_BYTES / 1024}KB (whichever is hit first). Long lines are truncated to ${GREP_MAX_LINE_LENGTH} chars.`,
        promptSnippet: "Search file contents for patterns (respects .gitignore)", parameters: {type: "object", properties: {
            pattern: {type: "string", description: "Search pattern (regex or literal string)"},
            path: {type: "string", description: "Directory or file to search (default: current directory)"},
            glob: {type: "string", description: "Filter files by glob pattern, e.g. '*.ts' or '**/*.spec.ts'"},
            ignoreCase: {type: "boolean", description: "Case-insensitive search (default: false)"},
            literal: {type: "boolean", description: "Treat pattern as literal string instead of regex (default: false)"},
            context: {type: "number", description: "Number of lines to show before and after each match (default: 0)"},
            limit: {type: "number", description: "Maximum number of matches to return (default: 100)"}},
            required: ["pattern"], additionalProperties: false},
        async execute(_toolCallId, {pattern, path: searchDir, glob, ignoreCase, literal, context, limit}, signal, _onUpdate, ctx) {
            if (signal?.aborted) throw new Error("Operation aborted");
            const rgPath = await resolveManagedTool("rg", ["rg"]);
            if (!rgPath) throw new Error("ripgrep (rg) is not available and could not be downloaded");
            const searchPath = resolveToCwd(searchDir || ".", ctx?.cwd || cwd);
            const operations = custom ?? defaultOperations;
            let isDirectory;
            try { isDirectory = await operations.isDirectory(searchPath); }
            catch { throw new Error(`Path not found: ${searchPath}`); }
            const contextValue = context && context > 0 ? context : 0;
            const effectiveLimit = Math.max(1, limit ?? 100);
            const formatPath = (filePath) => {
                if (isDirectory) {
                    const relative = path.relative(searchPath, filePath);
                    if (relative && !relative.startsWith("..")) return relative.replace(/\\/g, "/");
                }
                return path.basename(filePath);
            };
            const fileCache = new Map();
            const getFileLines = async (filePath) => {
                let lines = fileCache.get(filePath);
                if (!lines) {
                    try { lines = (await operations.readFile(filePath)).replace(/\r\n/g, "\n").replace(/\r/g, "\n").split("\n"); }
                    catch { lines = []; }
                    fileCache.set(filePath, lines);
                }
                return lines;
            };
            const args = ["--json", "--line-number", "--color=never", "--hidden"];
            if (ignoreCase) args.push("--ignore-case");
            if (literal) args.push("--fixed-strings");
            if (glob) args.push("--glob", glob);
            args.push("--", pattern, searchPath);
            const matches = [];
            let matchCount = 0;
            let matchLimitReached = false;
            let linesTruncated = false;
            let killedDueToLimit = false;
            let aborted = false;
            const {code, stderr} = await new Promise((resolve, reject) => {
                const child = spawn(rgPath, args, {stdio: ["ignore", "pipe", "pipe"]});
                const rl = createInterface({input: child.stdout});
                let stderrText = "";
                let settled = false;
                const settle = (fn) => { if (!settled) { settled = true; rl.close(); signal?.removeEventListener("abort", onAbort); fn(); } };
                const onAbort = () => { aborted = true; if (!child.killed) child.kill(); };
                signal?.addEventListener("abort", onAbort, {once: true});
                child.stderr?.on("data", (chunk) => { stderrText += chunk.toString(); });
                rl.on("line", (line) => {
                    if (!line.trim() || matchCount >= effectiveLimit) return;
                    let event;
                    try { event = JSON.parse(line); } catch { return; }
                    if (event.type === "match") {
                        matchCount++;
                        const filePath = event.data?.path?.text;
                        const lineNumber = event.data?.line_number;
                        const lineText = event.data?.lines?.text;
                        if (filePath && typeof lineNumber === "number") matches.push({filePath, lineNumber, lineText});
                        if (matchCount >= effectiveLimit) {
                            matchLimitReached = true;
                            killedDueToLimit = true;
                            if (!child.killed) child.kill();
                        }
                    }
                });
                child.on("error", (error) => settle(() => reject(new Error(`Failed to run ripgrep: ${error.message}`))));
                child.on("close", (exitCode) => {
                    if (aborted) { settle(() => reject(new Error("Operation aborted"))); return; }
                    settle(() => resolve({code: exitCode, stderr: stderrText}));
                });
            });
            if (!killedDueToLimit && code !== 0 && code !== 1) throw new Error(stderr.trim() || `ripgrep exited with code ${code}`);
            if (matchCount === 0) return {content: [{type: "text", text: "No matches found"}], details: undefined};
            const outputLines = [];
            for (const match of matches) {
                if (contextValue === 0 && match.lineText !== undefined) {
                    const relativePath = formatPath(match.filePath);
                    const sanitized = match.lineText.replace(/\r\n/g, "\n").replace(/\r/g, "").replace(/\n$/, "");
                    const truncated = truncateLine(sanitized);
                    if (truncated.wasTruncated) linesTruncated = true;
                    outputLines.push(`${relativePath}:${match.lineNumber}: ${truncated.text}`);
                } else {
                    const relativePath = formatPath(match.filePath);
                    const lines = await getFileLines(match.filePath);
                    if (!lines.length) outputLines.push(`${relativePath}:${match.lineNumber}: (unable to read file)`);
                    else {
                        const start = contextValue > 0 ? Math.max(1, match.lineNumber - contextValue) : match.lineNumber;
                        const end = contextValue > 0 ? Math.min(lines.length, match.lineNumber + contextValue) : match.lineNumber;
                        for (let current = start; current <= end; current++) {
                            const truncated = truncateLine((lines[current - 1] ?? "").replace(/\r/g, ""));
                            if (truncated.wasTruncated) linesTruncated = true;
                            outputLines.push(current === match.lineNumber ? `${relativePath}:${current}: ${truncated.text}` : `${relativePath}-${current}- ${truncated.text}`);
                        }
                    }
                }
            }
            const truncation = truncateHead(outputLines.join("\n"), {maxLines: Number.MAX_SAFE_INTEGER});
            let output = truncation.content;
            const details = {};
            const notices = [];
            if (matchLimitReached) { notices.push(`${effectiveLimit} matches limit reached. Use limit=${effectiveLimit * 2} for more, or refine pattern`); details.matchLimitReached = effectiveLimit; }
            if (truncation.truncated) { notices.push(`${formatSize(DEFAULT_MAX_BYTES)} limit reached`); details.truncation = truncation; }
            if (linesTruncated) { notices.push(`Some lines truncated to ${GREP_MAX_LINE_LENGTH} chars. Use read tool to see full lines`); details.linesTruncated = true; }
            if (notices.length) output += `\n\n[${notices.join(". ")}]`;
            return {content: [{type: "text", text: output}], details: Object.keys(details).length ? details : undefined};
        },
        ...renderer("grep"),
    };
}
export function createLsToolDefinition(cwd, options = {}) {
    const operations = options.operations ?? {exists: pathExists, stat: (file) => fsStat(file), readdir: (file) => fsReaddir(file)};
    return {
        name: "ls", label: "ls",
        description: `List directory contents. Returns entries sorted alphabetically, with '/' suffix for directories. Includes dotfiles. Output is truncated to 500 entries or ${DEFAULT_MAX_BYTES / 1024}KB (whichever is hit first).`,
        promptSnippet: "List directory contents", parameters: {type: "object", properties: {
            path: {type: "string", description: "Directory to list (default: current directory)"},
            limit: {type: "number", description: "Maximum number of entries to return (default: 500)"}}, additionalProperties: false},
        async execute(_toolCallId, {path: dir, limit}, signal, _onUpdate, ctx) {
            if (signal?.aborted) throw new Error("Operation aborted");
            const dirPath = resolveToCwd(dir || ".", ctx?.cwd || cwd);
            const effectiveLimit = limit ?? 500;
            if (!(await operations.exists(dirPath))) throw new Error(`Path not found: ${dirPath}`);
            const stat = await operations.stat(dirPath);
            if (!stat.isDirectory()) throw new Error(`Not a directory: ${dirPath}`);
            let entries;
            try { entries = await operations.readdir(dirPath); }
            catch (error) { throw new Error(`Cannot read directory: ${error.message}`); }
            entries.sort((a, b) => a.toLowerCase().localeCompare(b.toLowerCase()));
            const results = [];
            let entryLimitReached = false;
            for (const entry of entries) {
                if (results.length >= effectiveLimit) { entryLimitReached = true; break; }
                const full = path.join(dirPath, entry);
                let suffix = "";
                try { if ((await operations.stat(full)).isDirectory()) suffix = "/"; } catch { continue; }
                results.push(entry + suffix);
            }
            if (results.length === 0) return {content: [{type: "text", text: "(empty directory)"}], details: undefined};
            const truncation = truncateHead(results.join("\n"), {maxLines: Number.MAX_SAFE_INTEGER});
            let output = truncation.content;
            const details = {};
            const notices = [];
            if (entryLimitReached) { notices.push(`${effectiveLimit} entries limit reached. Use limit=${effectiveLimit * 2} for more`); details.entryLimitReached = effectiveLimit; }
            if (truncation.truncated) { notices.push(`${formatSize(DEFAULT_MAX_BYTES)} limit reached`); details.truncation = truncation; }
            if (notices.length) output += `\n\n[${notices.join(". ")}]`;
            return {content: [{type: "text", text: output}], details: Object.keys(details).length ? details : undefined};
        },
        ...renderer("ls"),
    };
}

function createTool(kind, cwd, options) {
    switch (kind) {
        case "read": return createReadToolDefinition(cwd, options);
        case "bash": return createBashToolDefinition(cwd, options);
        case "powershell": return createPowerShellToolDefinition(cwd, options);
        case "write": return createWriteToolDefinition(cwd, options);
        case "edit": return createEditToolDefinition(cwd, options);
        case "grep": return createGrepToolDefinition(cwd, options);
        case "find": return createFindToolDefinition(cwd, options);
        case "ls": return createLsToolDefinition(cwd, options);
        default: throw new Error(`Unknown tool name: ${kind}`);
    }
}
function agentTool(definition) {
    const tool = wrapToolDefinition(definition);
    return Object.assign(tool, {promptSnippet: definition.promptSnippet, promptGuidelines: definition.promptGuidelines});
}
export function createBashTool(cwd, options) { return agentTool(createBashToolDefinition(cwd, options)); }
export function createPowerShellTool(cwd, options) { return agentTool(createPowerShellToolDefinition(cwd, options)); }
export function createReadTool(cwd, options) { return agentTool(createReadToolDefinition(cwd, options)); }
export function createWriteTool(cwd, options) { return agentTool(createWriteToolDefinition(cwd, options)); }
export function createEditTool(cwd, options) { return agentTool(createEditToolDefinition(cwd, options)); }
export function createGrepTool(cwd, options) { return agentTool(createGrepToolDefinition(cwd, options)); }
export function createFindTool(cwd, options) { return agentTool(createFindToolDefinition(cwd, options)); }
export function createLsTool(cwd, options) { return agentTool(createLsToolDefinition(cwd, options)); }
export function createCodingTools(cwd, options) { return [createReadTool(cwd, options?.read), createBashTool(cwd, options?.bash), createEditTool(cwd, options?.edit), createWriteTool(cwd, options?.write)]; }
export function createReadOnlyTools(cwd, options) { return [createReadTool(cwd, options?.read), createGrepTool(cwd, options?.grep), createFindTool(cwd, options?.find), createLsTool(cwd, options?.ls)]; }
export function createCodingToolDefinitions(cwd, options) { return [createReadToolDefinition(cwd, options?.read), createBashToolDefinition(cwd, options?.bash), createEditToolDefinition(cwd, options?.edit), createWriteToolDefinition(cwd, options?.write)]; }
export function createReadOnlyToolDefinitions(cwd, options) { return [createReadToolDefinition(cwd, options?.read), createGrepToolDefinition(cwd, options?.grep), createFindToolDefinition(cwd, options?.find), createLsToolDefinition(cwd, options?.ls)]; }
export function createToolDefinition(name, cwd, options) { return createTool(name, cwd, options?.[name]); }
export function createToolForName(name, cwd, options) { return agentTool(createTool(name, cwd, options?.[name])); }
export function createAllToolDefinitions(cwd, options) {
    return {read: createReadToolDefinition(cwd, options?.read), bash: createBashToolDefinition(cwd, options?.bash),
        powershell: createPowerShellToolDefinition(cwd, options?.powershell), edit: createEditToolDefinition(cwd, options?.edit),
        write: createWriteToolDefinition(cwd, options?.write), grep: createGrepToolDefinition(cwd, options?.grep),
        find: createFindToolDefinition(cwd, options?.find), ls: createLsToolDefinition(cwd, options?.ls)};
}
export function createAllTools(cwd, options) {
    const definitions = createAllToolDefinitions(cwd, options);
    return Object.fromEntries(Object.entries(definitions).map(([name, definition]) => [name, agentTool(definition)]));
}

export class BorderedLoader {
    constructor(tui, theme, message = "Loading...", options = {}) {
        const tuiApi = globalThis[Symbol.for("typo.editor-components")] ?? {};
        const Container = tuiApi.Container ?? class {
            constructor() { this.children = []; }
            addChild(child) { this.children.push(child); }
            invalidate() { for (const child of this.children) child.invalidate?.(); }
            render(width) { return this.children.flatMap((child) => child.render(width)); }
        };
        this.container = new Container();
        this.cancellable = options.cancellable ?? true;
        const color = (name, fallback) => (text) => theme?.fg?.(name, text) ?? fallback(text);
        const borderColor = color("border", (text) => text);
        const accent = color("accent", (text) => text);
        const muted = color("muted", (text) => text);
        const DynamicBorder = tuiApi.DynamicBorder ?? class {
            constructor(fn) { this.fn = fn; }
            invalidate() {}
            render(width) { return [this.fn("─".repeat(Math.max(1, width)))]; }
        };
        this.container.addChild(new DynamicBorder(borderColor));
        if (this.cancellable) {
            this.loader = new tuiApi.CancellableLoader(tui, accent, muted, message);
        } else {
            this.signalController = new AbortController();
            this.loader = new tuiApi.Loader(tui, accent, muted, message);
        }
        this.container.addChild(this.loader);
        if (this.cancellable) {
            const Spacer = tuiApi.Spacer ?? class { render() { return [""]; } };
            const Text = tuiApi.Text ?? class {
                constructor(text) { this.text = text; }
                render() { return [this.text]; }
            };
            const bindings = globalThis[Symbol.for("typo.select-keybindings")];
            const keys = bindings?.getKeys?.("tui.select.cancel") ?? ["escape"];
            const keyText = theme?.fg?.("dim", keys.join("/")) ?? keys.join("/");
            const keyDescription = theme?.fg?.("muted", " cancel") ?? " cancel";
            this.container.addChild(new Spacer(1));
            this.container.addChild(new Text(`${keyText}${keyDescription}`, 1, 0));
            this.container.addChild(new Spacer(1));
        }
        this.container.addChild(new DynamicBorder(borderColor));
    }
    get signal() {
        return this.cancellable ? this.loader.signal : (this.signalController?.signal ?? new AbortController().signal);
    }
    set onAbort(handler) { if (this.cancellable) this.loader.onAbort = handler; }
    get onAbort() { return this.cancellable ? this.loader.onAbort : undefined; }
    handleInput(data) { if (this.cancellable) this.loader.handleInput?.(data); }
    invalidate() { this.container.invalidate?.(); }
    render(width) { return this.container.render(width); }
    start() { this.loader.start?.(); }
    stop() { this.loader.stop?.(); }
    dispose() {
        if (typeof this.loader.dispose === "function") this.loader.dispose();
        else this.loader.stop?.();
    }
}

// ---------------------------------------------------------------------------
// SettingsManager (Pi 1.0.0 packages/coding-agent/src/core/settings-manager.ts)
// ---------------------------------------------------------------------------

const SETTINGS_CONFIG_DIR_NAME = ".pi";
const DEFAULT_HTTP_IDLE_TIMEOUT_MS = 300_000;
const DEFAULT_MAX_AGENT_RETRY_DELAY_MS = 60_000;
const DEFAULT_TOOL_NAMES = ["read", "bash", "edit", "write"];
const CACHE_WARMING_MODES = ["off", "streaming", "idle"];

function settingsStripBom(content) {
    return content.replace(/^\uFEFF/, "");
}

function settingsClone(value) {
    return value === undefined ? undefined : structuredClone(value);
}

function isMergeableObject(value) {
    return typeof value === "object" && value !== null && !Array.isArray(value);
}

function deepMergeObjects(base, overrides) {
    const result = { ...base };
    for (const key of Object.keys(overrides)) {
        const overrideValue = overrides[key];
        if (overrideValue === undefined) continue;
        const baseValue = base[key];
        result[key] = isMergeableObject(baseValue) && isMergeableObject(overrideValue)
            ? deepMergeObjects(baseValue, overrideValue)
            : overrideValue;
    }
    return result;
}

function isToolModifier(entry) {
    return typeof entry === "string" && (entry.startsWith("+") || entry.startsWith("-"));
}

function mergeDefaultTools(base, overrides) {
    if (overrides === undefined) return base;
    if (!Array.isArray(base) || !Array.isArray(overrides) || !overrides.every(isToolModifier)) return overrides;
    return [...base, ...overrides];
}

function resolveDefaultTools(entries) {
    const plain = entries.filter((entry) => !isToolModifier(entry));
    const tools = plain.length > 0 || entries.length === 0 ? plain : [...DEFAULT_TOOL_NAMES];
    for (const entry of entries) {
        if (!isToolModifier(entry)) continue;
        const name = entry.slice(1);
        const index = tools.indexOf(name);
        if (entry.startsWith("+") && index === -1 && name) tools.push(name);
        else if (entry.startsWith("-") && index !== -1) tools.splice(index, 1);
    }
    return tools;
}

function deepMergeSettings(base, overrides) {
    const merged = deepMergeObjects(base, overrides);
    const defaultTools = mergeDefaultTools(base.defaultTools, overrides.defaultTools);
    return defaultTools === undefined ? merged : { ...merged, defaultTools };
}

function parseHttpIdleTimeoutMs(value) {
    if (typeof value === "string") {
        const trimmed = value.trim();
        if (trimmed.toLowerCase() === "disabled") return 0;
        if (trimmed.length === 0) return undefined;
        return parseHttpIdleTimeoutMs(Number(trimmed));
    }
    if (typeof value !== "number" || !Number.isFinite(value) || value < 0) return undefined;
    return Math.floor(value);
}

function parseTimeoutSetting(value, settingName) {
    const timeoutMs = parseHttpIdleTimeoutMs(value);
    if (timeoutMs !== undefined) return timeoutMs;
    if (value !== undefined) throw new Error(`Invalid ${settingName} setting: ${String(value)}`);
    return undefined;
}

function toSettingsError(scope, error, settingsPath) {
    return {
        scope,
        ...(settingsPath ? { path: settingsPath } : {}),
        error: error instanceof Error ? error : new Error(String(error)),
    };
}

class FileSettingsStorage {
    constructor(cwd, agentDir) {
        const resolvedCwd = resolveLocalPath(cwd);
        const resolvedAgentDir = resolveLocalPath(agentDir);
        this.globalSettingsPath = path.join(resolvedAgentDir, "settings.json");
        this.projectSettingsPath = path.join(resolvedCwd, SETTINGS_CONFIG_DIR_NAME, "settings.json");
    }

    #acquireLockSyncWithRetry(settingsPath) {
        const lockPath = settingsPath + ".lock";
        const removeLock = () => {
            try {
                rmdirSync(lockPath);
            } catch (error) {
                if (error.code !== "ENOENT") throw error;
            }
        };
        const delay = new Int32Array(new SharedArrayBuffer(4));
        for (let attempt = 1; ; attempt++) {
            try {
                mkdirSync(lockPath);
                return removeLock;
            } catch (error) {
                if (error.code !== "EEXIST") throw error;
            }

            // Pi uses proper-lockfile's default 10-second stale interval.
            // A holder may release its lock between mkdir and stat.
            const lock = statSync(lockPath, {throwIfNoEntry: false});
            if (!lock || lock.mtimeMs < Date.now() - 10000) {
                if (lock) removeLock();
                try {
                    mkdirSync(lockPath);
                    return removeLock;
                } catch (error) {
                    if (error.code !== "EEXIST") throw error;
                }
            }
            if (attempt === 10) {
                throw Object.assign(new Error("Lock file is already being held"), {
                    code: "ELOCKED",
                    file: settingsPath,
                });
            }
            Atomics.wait(delay, 0, 0, 20);
        }
    }

    withLock(scope, fn) {
        const settingsPath = scope === "global" ? this.globalSettingsPath : this.projectSettingsPath;
        const dir = path.dirname(settingsPath);
        let release;
        try {
            const fileExists = existsSync(settingsPath);
            if (fileExists) release = this.#acquireLockSyncWithRetry(settingsPath);
            const current = fileExists ? readFileSync(settingsPath, "utf-8") : undefined;
            const next = fn(current);
            if (next !== undefined) {
                if (!existsSync(dir)) mkdirSync(dir, { recursive: true });
                if (!release) release = this.#acquireLockSyncWithRetry(settingsPath);
                writeFileSync(settingsPath, next, "utf-8");
            }
        } finally {
            release?.();
        }
    }
}

class InMemorySettingsStorage {
    #global;
    #project;

    withLock(scope, fn) {
        const current = scope === "global" ? this.#global : this.#project;
        const next = fn(current);
        if (next !== undefined) {
            if (scope === "global") this.#global = next;
            else this.#project = next;
        }
    }
}

export class SettingsManager {
    #storage;
    #globalSettings;
    #projectSettings;
    #settings;
    #projectTrusted;
    #modifiedFields = new Set();
    #modifiedNestedFields = new Map();
    #modifiedProjectFields = new Set();
    #modifiedProjectNestedFields = new Map();
    #globalSettingsLoadError = null;
    #projectSettingsLoadError = null;
    #writeQueue = Promise.resolve();
    #errors;
    #settingsPaths;

    constructor(storage, initialGlobal, initialProject, globalLoadError = null, projectLoadError = null,
        initialErrors = [], projectTrusted = true, settingsPaths = {}) {
        this.#storage = storage;
        this.#globalSettings = initialGlobal;
        this.#projectSettings = initialProject;
        this.#projectTrusted = projectTrusted;
        this.#globalSettingsLoadError = globalLoadError;
        this.#projectSettingsLoadError = projectLoadError;
        this.#errors = [...initialErrors];
        this.#settingsPaths = settingsPaths;
        this.#settings = deepMergeSettings(this.#globalSettings, this.#projectSettings);
    }

    static create(cwd, agentDir = getAgentDir(), options = {}) {
        const resolvedCwd = resolveLocalPath(cwd);
        const resolvedAgentDir = resolveLocalPath(agentDir);
        const storage = new FileSettingsStorage(resolvedCwd, resolvedAgentDir);
        return SettingsManager.#fromStorageWithPaths(storage, options, {
            global: path.join(resolvedAgentDir, "settings.json"),
            project: path.join(resolvedCwd, SETTINGS_CONFIG_DIR_NAME, "settings.json"),
        });
    }

    static fromStorage(storage, options = {}) {
        return SettingsManager.#fromStorageWithPaths(storage, options);
    }

    static #fromStorageWithPaths(storage, options, settingsPaths = {}) {
        const projectTrusted = options.projectTrusted ?? true;
        const globalLoad = SettingsManager.#tryLoadFromStorage(storage, "global");
        const projectLoad = SettingsManager.#tryLoadFromStorage(storage, "project", projectTrusted);
        const initialErrors = [];
        if (globalLoad.error) initialErrors.push(toSettingsError("global", globalLoad.error, settingsPaths.global));
        if (projectLoad.error) initialErrors.push(toSettingsError("project", projectLoad.error, settingsPaths.project));
        return new SettingsManager(storage, globalLoad.settings, projectLoad.settings,
            globalLoad.error, projectLoad.error, initialErrors, projectTrusted, settingsPaths);
    }

    static inMemory(settings = {}, options = {}) {
        const storage = new InMemorySettingsStorage();
        const initialSettings = SettingsManager.#migrateSettings(settingsClone(settings));
        storage.withLock("global", () => JSON.stringify(initialSettings, null, 2));
        return SettingsManager.fromStorage(storage, options);
    }

    static #loadFromStorage(storage, scope, projectTrusted = true) {
        if (scope === "project" && !projectTrusted) return {};
        let content;
        storage.withLock(scope, (current) => { content = current; return undefined; });
        if (!content) return {};
        const settings = JSON.parse(settingsStripBom(content));
        return SettingsManager.#migrateSettings(settings);
    }

    static #tryLoadFromStorage(storage, scope, projectTrusted = true) {
        try {
            return { settings: SettingsManager.#loadFromStorage(storage, scope, projectTrusted), error: null };
        } catch (error) {
            return { settings: {}, error };
        }
    }

    static #migrateSettings(settings) {
        if ("queueMode" in settings && !("steeringMode" in settings)) {
            settings.steeringMode = settings.queueMode;
            delete settings.queueMode;
        }
        if (!("transport" in settings) && typeof settings.websockets === "boolean") {
            settings.transport = settings.websockets ? "websocket" : "sse";
            delete settings.websockets;
        }
        if ("skills" in settings && typeof settings.skills === "object"
            && settings.skills !== null && !Array.isArray(settings.skills)) {
            const skillsSettings = settings.skills;
            if (skillsSettings.enableSkillCommands !== undefined && settings.enableSkillCommands === undefined) {
                settings.enableSkillCommands = skillsSettings.enableSkillCommands;
            }
            if (Array.isArray(skillsSettings.customDirectories) && skillsSettings.customDirectories.length > 0) {
                settings.skills = skillsSettings.customDirectories;
            } else {
                delete settings.skills;
            }
        }
        if ("retry" in settings && typeof settings.retry === "object"
            && settings.retry !== null && !Array.isArray(settings.retry)) {
            const retrySettings = settings.retry;
            const providerSettings = typeof retrySettings.provider === "object" && retrySettings.provider !== null
                ? retrySettings.provider : undefined;
            if (typeof retrySettings.maxDelayMs === "number"
                && (providerSettings?.maxRetryDelayMs === undefined || providerSettings?.maxRetryDelayMs === null)) {
                retrySettings.provider = { ...(providerSettings ?? {}), maxRetryDelayMs: retrySettings.maxDelayMs };
            }
            delete retrySettings.maxDelayMs;
        }
        return settings;
    }

    getSettings() { return settingsClone(this.#settings); }
    getGlobalSettings() { return settingsClone(this.#globalSettings); }
    getProjectSettings() { return settingsClone(this.#projectSettings); }
    isProjectTrusted() { return this.#projectTrusted; }

    setProjectTrusted(trusted) {
        if (this.#projectTrusted === trusted) return;
        this.#projectTrusted = trusted;
        this.#modifiedProjectFields.clear();
        this.#modifiedProjectNestedFields.clear();
        if (!trusted) {
            this.#projectSettings = {};
            this.#projectSettingsLoadError = null;
            this.#settings = deepMergeSettings(this.#globalSettings, this.#projectSettings);
            return;
        }
        const projectLoad = SettingsManager.#tryLoadFromStorage(this.#storage, "project", trusted);
        this.#projectSettings = projectLoad.settings;
        this.#projectSettingsLoadError = projectLoad.error;
        if (projectLoad.error) this.#recordError("project", projectLoad.error);
        this.#settings = deepMergeSettings(this.#globalSettings, this.#projectSettings);
    }

    async reload() {
        await this.#writeQueue;
        const globalLoad = SettingsManager.#tryLoadFromStorage(this.#storage, "global");
        if (!globalLoad.error) {
            this.#globalSettings = globalLoad.settings;
            this.#globalSettingsLoadError = null;
        } else {
            this.#globalSettingsLoadError = globalLoad.error;
            this.#recordError("global", globalLoad.error);
        }
        this.#modifiedFields.clear();
        this.#modifiedNestedFields.clear();
        this.#modifiedProjectFields.clear();
        this.#modifiedProjectNestedFields.clear();
        const projectLoad = SettingsManager.#tryLoadFromStorage(this.#storage, "project", this.#projectTrusted);
        if (!projectLoad.error) {
            this.#projectSettings = projectLoad.settings;
            this.#projectSettingsLoadError = null;
        } else {
            this.#projectSettingsLoadError = projectLoad.error;
            this.#recordError("project", projectLoad.error);
        }
        this.#settings = deepMergeSettings(this.#globalSettings, this.#projectSettings);
    }

    applyOverrides(overrides) {
        this.#settings = deepMergeSettings(this.#settings, overrides);
    }

    #markModified(field, nestedKey) {
        this.#modifiedFields.add(field);
        if (nestedKey) {
            if (!this.#modifiedNestedFields.has(field)) this.#modifiedNestedFields.set(field, new Set());
            this.#modifiedNestedFields.get(field).add(nestedKey);
        }
    }

    #markProjectModified(field, nestedKey) {
        this.#modifiedProjectFields.add(field);
        if (nestedKey) {
            if (!this.#modifiedProjectNestedFields.has(field)) this.#modifiedProjectNestedFields.set(field, new Set());
            this.#modifiedProjectNestedFields.get(field).add(nestedKey);
        }
    }

    #assertProjectTrustedForWrite() {
        if (!this.#projectTrusted) throw new Error("Project is not trusted; refusing to write project settings");
    }

    #recordError(scope, error) {
        this.#errors.push(toSettingsError(scope, error, this.#settingsPaths[scope]));
    }

    #clearModifiedScope(scope) {
        if (scope === "global") {
            this.#modifiedFields.clear();
            this.#modifiedNestedFields.clear();
            return;
        }
        this.#modifiedProjectFields.clear();
        this.#modifiedProjectNestedFields.clear();
    }

    #enqueueWrite(scope, task) {
        this.#writeQueue = this.#writeQueue
            .then(() => {
                if (scope === "project") this.#assertProjectTrustedForWrite();
                task();
                this.#clearModifiedScope(scope);
            })
            .catch((error) => { this.#recordError(scope, error); });
    }

    #cloneModifiedNestedFields(source) {
        const snapshot = new Map();
        for (const [key, value] of source.entries()) snapshot.set(key, new Set(value));
        return snapshot;
    }

    #persistScopedSettings(scope, snapshotSettings, modifiedFields, modifiedNestedFields) {
        this.#storage.withLock(scope, (current) => {
            const currentFileSettings = current
                ? SettingsManager.#migrateSettings(JSON.parse(settingsStripBom(current)))
                : {};
            const mergedSettings = { ...currentFileSettings };
            for (const field of modifiedFields) {
                const value = snapshotSettings[field];
                if (modifiedNestedFields.has(field) && typeof value === "object" && value !== null) {
                    const nestedModified = modifiedNestedFields.get(field);
                    const baseNested = currentFileSettings[field] ?? {};
                    const inMemoryNested = value;
                    const mergedNested = { ...baseNested };
                    for (const nestedKey of nestedModified) mergedNested[nestedKey] = inMemoryNested[nestedKey];
                    mergedSettings[field] = mergedNested;
                } else {
                    mergedSettings[field] = value;
                }
            }
            return JSON.stringify(mergedSettings, null, 2);
        });
    }

    #save() {
        this.#settings = deepMergeSettings(this.#globalSettings, this.#projectSettings);
        if (this.#globalSettingsLoadError) return;
        const snapshotGlobalSettings = settingsClone(this.#globalSettings);
        const modifiedFields = new Set(this.#modifiedFields);
        const modifiedNestedFields = this.#cloneModifiedNestedFields(this.#modifiedNestedFields);
        this.#enqueueWrite("global", () => {
            this.#persistScopedSettings("global", snapshotGlobalSettings, modifiedFields, modifiedNestedFields);
        });
    }

    #saveProjectSettings(settings) {
        this.#assertProjectTrustedForWrite();
        this.#projectSettings = settingsClone(settings);
        this.#settings = deepMergeSettings(this.#globalSettings, this.#projectSettings);
        if (this.#projectSettingsLoadError) return;
        const snapshotProjectSettings = settingsClone(this.#projectSettings);
        const modifiedFields = new Set(this.#modifiedProjectFields);
        const modifiedNestedFields = this.#cloneModifiedNestedFields(this.#modifiedProjectNestedFields);
        this.#enqueueWrite("project", () => {
            this.#persistScopedSettings("project", snapshotProjectSettings, modifiedFields, modifiedNestedFields);
        });
    }

    #updateProjectSettings(field, update) {
        this.#assertProjectTrustedForWrite();
        const projectSettings = settingsClone(this.#projectSettings);
        update(projectSettings);
        this.#markProjectModified(field);
        this.#saveProjectSettings(projectSettings);
    }

    async flush() { await this.#writeQueue; }

    drainErrors() {
        const drained = [...this.#errors];
        this.#errors = [];
        return drained;
    }

    getLastChangelogVersion() { return this.#settings.lastChangelogVersion; }
    setLastChangelogVersion(version) {
        this.#globalSettings.lastChangelogVersion = version;
        this.#markModified("lastChangelogVersion");
        this.#save();
    }
    getSessionDir() {
        const sessionDir = this.#settings.sessionDir;
        return sessionDir ? normalizeConfigPath(sessionDir) : sessionDir;
    }
    getDefaultProvider() { return this.#settings.defaultProvider; }
    getDefaultModel() { return this.#settings.defaultModel; }
    setDefaultProvider(provider) {
        this.#globalSettings.defaultProvider = provider;
        this.#markModified("defaultProvider");
        this.#save();
    }
    setDefaultModel(modelId) {
        this.#globalSettings.defaultModel = modelId;
        this.#markModified("defaultModel");
        this.#save();
    }
    setDefaultModelAndProvider(provider, modelId) {
        this.#globalSettings.defaultProvider = provider;
        this.#globalSettings.defaultModel = modelId;
        this.#markModified("defaultProvider");
        this.#markModified("defaultModel");
        this.#save();
    }
    getSteeringMode() { return this.#settings.steeringMode || "one-at-a-time"; }
    setSteeringMode(mode) {
        this.#globalSettings.steeringMode = mode;
        this.#markModified("steeringMode");
        this.#save();
    }
    getFollowUpMode() { return this.#settings.followUpMode || "one-at-a-time"; }
    setFollowUpMode(mode) {
        this.#globalSettings.followUpMode = mode;
        this.#markModified("followUpMode");
        this.#save();
    }
    getThemeSetting() {
        const value = this.#settings.theme;
        return typeof value === "string" ? value : undefined;
    }
    getTheme() {
        const theme = this.getThemeSetting();
        return theme?.includes("/") ? undefined : theme;
    }
    setTheme(theme) {
        this.#globalSettings.theme = theme;
        this.#markModified("theme");
        this.#save();
    }
    getDefaultThinkingLevel() { return this.#settings.defaultThinkingLevel; }
    setDefaultThinkingLevel(level) {
        this.#globalSettings.defaultThinkingLevel = level;
        this.#markModified("defaultThinkingLevel");
        this.#save();
    }
    getModelThinkingLevel(provider, modelId) {
        return this.#settings.modelThinkingLevels?.[`${provider}/${modelId}`];
    }
    getAllModelThinkingLevels() { return { ...(this.#settings.modelThinkingLevels ?? {}) }; }
    setModelThinkingLevel(provider, modelId, level) {
        if (!this.#globalSettings.modelThinkingLevels) this.#globalSettings.modelThinkingLevels = {};
        this.#globalSettings.modelThinkingLevels[`${provider}/${modelId}`] = level;
        this.#markModified("modelThinkingLevels");
        this.#save();
    }
    removeModelThinkingLevel(provider, modelId) {
        if (!this.#globalSettings.modelThinkingLevels) return;
        delete this.#globalSettings.modelThinkingLevels[`${provider}/${modelId}`];
        if (Object.keys(this.#globalSettings.modelThinkingLevels).length === 0) {
            delete this.#globalSettings.modelThinkingLevels;
        }
        this.#markModified("modelThinkingLevels");
        this.#save();
    }
    getTransport() { return this.#settings.transport ?? "auto"; }
    setTransport(transport) {
        this.#globalSettings.transport = transport;
        this.#markModified("transport");
        this.#save();
    }
    getCompactionEnabled() { return this.#settings.compaction?.enabled ?? true; }
    setCompactionEnabled(enabled) {
        if (!this.#globalSettings.compaction) this.#globalSettings.compaction = {};
        this.#globalSettings.compaction.enabled = enabled;
        this.#markModified("compaction", "enabled");
        this.#save();
    }
    #getCompactionTokenSetting(field, model) {
        const compaction = this.#settings.compaction;
        const ordinary = compaction?.[field];
        if (ordinary !== undefined && (typeof ordinary !== "number" || !Number.isSafeInteger(ordinary) || ordinary < 0)) {
            throw new Error(`Invalid compaction.${field} setting: ${String(ordinary)}. Expected a non-negative safe integer.`);
        }
        const modelKey = model ? `${model.provider}/${model.id}` : undefined;
        const entry = modelKey !== undefined ? compaction?.modelOverrides?.[modelKey] : undefined;
        if (entry !== undefined && !isMergeableObject(entry)) {
            throw new Error(`Invalid compaction.modelOverrides["${modelKey}"] setting: ${String(entry)}. Expected an object.`);
        }
        const override = entry?.[field];
        if (override !== undefined && (typeof override !== "number" || !Number.isSafeInteger(override) || override < 0)) {
            throw new Error(`Invalid compaction.modelOverrides["${modelKey}"].${field} setting: ${String(override)}. Expected a non-negative safe integer.`);
        }
        return override ?? ordinary ?? (field === "reserveTokens" ? 16384 : 20000);
    }
    getCompactionReserveTokens(model) { return this.#getCompactionTokenSetting("reserveTokens", model); }
    getCompactionKeepRecentTokens(model) { return this.#getCompactionTokenSetting("keepRecentTokens", model); }
    getCompactionSettings(model) {
        return {
            enabled: this.getCompactionEnabled(),
            reserveTokens: this.getCompactionReserveTokens(model),
            keepRecentTokens: this.getCompactionKeepRecentTokens(model),
        };
    }
    getBranchSummarySettings() {
        return {
            reserveTokens: this.#settings.branchSummary?.reserveTokens ?? 16384,
            skipPrompt: this.#settings.branchSummary?.skipPrompt ?? false,
        };
    }
    getBranchSummarySkipPrompt() { return this.#settings.branchSummary?.skipPrompt ?? false; }
    getRetryEnabled() { return this.#settings.retry?.enabled ?? true; }
    setRetryEnabled(enabled) {
        if (!this.#globalSettings.retry) this.#globalSettings.retry = {};
        this.#globalSettings.retry.enabled = enabled;
        this.#markModified("retry", "enabled");
        this.#save();
    }
    getRetrySettings() {
        return {
            enabled: this.getRetryEnabled(),
            maxRetries: this.#settings.retry?.maxRetries ?? 3,
            baseDelayMs: this.#settings.retry?.baseDelayMs ?? 2000,
            maxAgentDelayMs: this.#settings.retry?.maxAgentDelayMs ?? DEFAULT_MAX_AGENT_RETRY_DELAY_MS,
        };
    }
    getHttpIdleTimeoutMs() {
        return parseTimeoutSetting(this.#settings.httpIdleTimeoutMs, "httpIdleTimeoutMs") ?? DEFAULT_HTTP_IDLE_TIMEOUT_MS;
    }
    setHttpIdleTimeoutMs(timeoutMs) {
        if (!Number.isFinite(timeoutMs) || timeoutMs < 0) {
            throw new Error(`Invalid httpIdleTimeoutMs setting: ${String(timeoutMs)}`);
        }
        this.#globalSettings.httpIdleTimeoutMs = Math.floor(timeoutMs);
        this.#markModified("httpIdleTimeoutMs");
        this.#save();
    }
    getCacheWarmingMode() {
        const mode = this.#globalSettings.cacheWarming;
        return mode !== undefined && CACHE_WARMING_MODES.includes(mode) ? mode : "streaming";
    }
    setCacheWarmingMode(mode) {
        this.#globalSettings.cacheWarming = mode;
        this.#markModified("cacheWarming");
        this.#save();
    }
    getProviderRetrySettings() {
        return {
            timeoutMs: this.#settings.retry?.provider?.timeoutMs,
            maxRetries: this.#settings.retry?.provider?.maxRetries,
            maxRetryDelayMs: this.#settings.retry?.provider?.maxRetryDelayMs ?? 60000,
        };
    }
    getWebSocketConnectTimeoutMs() {
        return parseTimeoutSetting(this.#settings.websocketConnectTimeoutMs, "websocketConnectTimeoutMs");
    }
    getHideThinkingBlock() { return this.#settings.hideThinkingBlock ?? false; }
    getShowCacheMissNotices() { return this.#settings.showCacheMissNotices ?? false; }
    getExternalEditorCommand() {
        const configuredEditor = this.#settings.externalEditor;
        if (typeof configuredEditor === "string" && configuredEditor.trim() !== "") return configuredEditor;
        const environmentEditor = process.env.VISUAL || process.env.EDITOR;
        if (environmentEditor) return environmentEditor;
        return process.platform === "win32" ? "notepad" : "nano";
    }
    setHideThinkingBlock(hide) {
        this.#globalSettings.hideThinkingBlock = hide;
        this.#markModified("hideThinkingBlock");
        this.#save();
    }
    setShowCacheMissNotices(show) {
        this.#globalSettings.showCacheMissNotices = show;
        this.#markModified("showCacheMissNotices");
        this.#save();
    }
    getShellPath() {
        const shellPath = this.#settings.shellPath;
        return shellPath ? normalizeConfigPath(shellPath) : shellPath;
    }
    setShellPath(shellPath) {
        this.#globalSettings.shellPath = shellPath;
        this.#markModified("shellPath");
        this.#save();
    }
    getQuietStartup() {
        const value = this.#settings.quietStartup;
        return value === true || value === "header" ? value : false;
    }
    setQuietStartup(quiet) {
        this.#globalSettings.quietStartup = quiet;
        this.#markModified("quietStartup");
        this.#save();
    }
    getDefaultProjectTrust() {
        const value = this.#globalSettings.defaultProjectTrust;
        return value === "always" || value === "never" ? value : "ask";
    }
    setDefaultProjectTrust(defaultProjectTrust) {
        this.#globalSettings.defaultProjectTrust = defaultProjectTrust;
        this.#markModified("defaultProjectTrust");
        this.#save();
    }
    getShellCommandPrefix() { return this.#settings.shellCommandPrefix; }
    setShellCommandPrefix(prefix) {
        this.#globalSettings.shellCommandPrefix = prefix;
        this.#markModified("shellCommandPrefix");
        this.#save();
    }
    getNpmCommand() { return this.#settings.npmCommand ? [...this.#settings.npmCommand] : undefined; }
    setNpmCommand(command) {
        this.#globalSettings.npmCommand = command ? [...command] : undefined;
        this.#markModified("npmCommand");
        this.#save();
    }
    getCollapseChangelog() { return this.#settings.collapseChangelog ?? false; }
    setCollapseChangelog(collapse) {
        this.#globalSettings.collapseChangelog = collapse;
        this.#markModified("collapseChangelog");
        this.#save();
    }
    getEnableInstallTelemetry() { return this.#settings.enableInstallTelemetry ?? true; }
    setEnableInstallTelemetry(enabled) {
        this.#globalSettings.enableInstallTelemetry = enabled;
        this.#markModified("enableInstallTelemetry");
        this.#save();
    }
    getEnableAnalytics() { return this.#settings.enableAnalytics ?? false; }
    getTrackingId() { return this.#settings.trackingId; }
    setEnableAnalytics(enabled) {
        this.#globalSettings.enableAnalytics = enabled;
        this.#markModified("enableAnalytics");
        if (enabled && !this.#globalSettings.trackingId) {
            this.#globalSettings.trackingId = randomUUID();
            this.#markModified("trackingId");
        }
        this.#save();
    }
    getOrCreateDeviceId() {
        if (!this.#globalSettings.deviceId) {
            this.#globalSettings.deviceId = randomUUID();
            this.#markModified("deviceId");
            this.#save();
        }
        return this.#globalSettings.deviceId;
    }
    getPackages() { return [...(this.#settings.packages ?? [])]; }
    setPackages(packages) {
        this.#globalSettings.packages = packages;
        this.#markModified("packages");
        this.#save();
    }
    setProjectPackages(packages) {
        this.#updateProjectSettings("packages", (settings) => { settings.packages = packages; });
    }
    getExtensionPaths() { return [...(this.#settings.extensions ?? [])]; }
    setExtensionPaths(paths) {
        this.#globalSettings.extensions = paths;
        this.#markModified("extensions");
        this.#save();
    }
    setProjectExtensionPaths(paths) {
        this.#updateProjectSettings("extensions", (settings) => { settings.extensions = paths; });
    }
    getSkillPaths() { return [...(this.#settings.skills ?? [])]; }
    setSkillPaths(paths) {
        this.#globalSettings.skills = paths;
        this.#markModified("skills");
        this.#save();
    }
    setProjectSkillPaths(paths) {
        this.#updateProjectSettings("skills", (settings) => { settings.skills = paths; });
    }
    getPromptTemplatePaths() { return [...(this.#settings.prompts ?? [])]; }
    setPromptTemplatePaths(paths) {
        this.#globalSettings.prompts = paths;
        this.#markModified("prompts");
        this.#save();
    }
    setProjectPromptTemplatePaths(paths) {
        this.#updateProjectSettings("prompts", (settings) => { settings.prompts = paths; });
    }
    getThemePaths() { return [...(this.#settings.themes ?? [])]; }
    setThemePaths(paths) {
        this.#globalSettings.themes = paths;
        this.#markModified("themes");
        this.#save();
    }
    setProjectThemePaths(paths) {
        this.#updateProjectSettings("themes", (settings) => { settings.themes = paths; });
    }
    getEnableSkillCommands() { return this.#settings.enableSkillCommands ?? true; }
    setEnableSkillCommands(enabled) {
        this.#globalSettings.enableSkillCommands = enabled;
        this.#markModified("enableSkillCommands");
        this.#save();
    }
    getThinkingBudgets() { return this.#settings.thinkingBudgets; }
    getTerminalCapabilityOverrides() {
        const terminal = this.#settings.terminal;
        const images = terminal?.images;
        return {
            ...(images === "kitty" || images === "iterm2" ? { images } : images === false ? { images: null } : {}),
            ...(typeof terminal?.trueColor === "boolean" ? { trueColor: terminal.trueColor } : {}),
            ...(typeof terminal?.hyperlinks === "boolean" ? { hyperlinks: terminal.hyperlinks } : {}),
        };
    }
    getShowImages() { return this.#settings.terminal?.showImages ?? true; }
    setShowImages(show) {
        if (!this.#globalSettings.terminal) this.#globalSettings.terminal = {};
        this.#globalSettings.terminal.showImages = show;
        this.#markModified("terminal", "showImages");
        this.#save();
    }
    getImageWidthCells() {
        const width = this.#settings.terminal?.imageWidthCells;
        if (typeof width !== "number" || !Number.isFinite(width)) return 60;
        return Math.max(1, Math.floor(width));
    }
    setImageWidthCells(width) {
        if (!this.#globalSettings.terminal) this.#globalSettings.terminal = {};
        this.#globalSettings.terminal.imageWidthCells = Math.max(1, Math.floor(width));
        this.#markModified("terminal", "imageWidthCells");
        this.#save();
    }
    getClearOnShrink() {
        if (this.#settings.terminal?.clearOnShrink !== undefined) return this.#settings.terminal.clearOnShrink;
        return process.env.PI_CLEAR_ON_SHRINK === "1";
    }
    setClearOnShrink(enabled) {
        if (!this.#globalSettings.terminal) this.#globalSettings.terminal = {};
        this.#globalSettings.terminal.clearOnShrink = enabled;
        this.#markModified("terminal", "clearOnShrink");
        this.#save();
    }
    getShowTerminalProgress() { return this.#settings.terminal?.showTerminalProgress ?? false; }
    setShowTerminalProgress(enabled) {
        if (!this.#globalSettings.terminal) this.#globalSettings.terminal = {};
        this.#globalSettings.terminal.showTerminalProgress = enabled;
        this.#markModified("terminal", "showTerminalProgress");
        this.#save();
    }
    getTuiMode() { return this.#settings.tuiMode === "regular" ? "regular" : "fullscreen"; }
    setTuiMode(mode) {
        this.#globalSettings.tuiMode = mode;
        this.#markModified("tuiMode");
        this.#save();
    }
    getFullscreenExitOutput() {
        return this.#settings.fullscreenExitOutput === "transcript" ? "transcript" : "resume-hint";
    }
    setFullscreenExitOutput(output) {
        this.#globalSettings.fullscreenExitOutput = output;
        this.#markModified("fullscreenExitOutput");
        this.#save();
    }
    getFullscreenScrollbar() {
        const mode = this.#settings.fullscreenScrollbar;
        return mode === "always" || mode === "hidden" ? mode : "auto";
    }
    setFullscreenScrollbar(mode) {
        this.#globalSettings.fullscreenScrollbar = mode;
        this.#markModified("fullscreenScrollbar");
        this.#save();
    }
    getFullscreenCopyOnSelect() { return this.#settings.fullscreenCopyOnSelect ?? true; }
    setFullscreenCopyOnSelect(enabled) {
        this.#globalSettings.fullscreenCopyOnSelect = enabled;
        this.#markModified("fullscreenCopyOnSelect");
        this.#save();
    }
    getFullscreenWheelScrollLines() {
        const lines = this.#settings.fullscreenWheelScrollLines;
        return typeof lines === "number" && Number.isFinite(lines)
            ? Math.max(1, Math.min(100, Math.floor(lines)))
            : "auto";
    }
    setFullscreenWheelScrollLines(lines) {
        this.#globalSettings.fullscreenWheelScrollLines = lines === "auto"
            ? lines : Math.max(1, Math.min(100, Math.floor(lines)));
        this.#markModified("fullscreenWheelScrollLines");
        this.#save();
    }
    getImageAutoResize() { return this.#settings.images?.autoResize ?? true; }
    setImageAutoResize(enabled) {
        if (!this.#globalSettings.images) this.#globalSettings.images = {};
        this.#globalSettings.images.autoResize = enabled;
        this.#markModified("images", "autoResize");
        this.#save();
    }
    getBlockImages() { return this.#settings.images?.blockImages ?? false; }
    setBlockImages(blocked) {
        if (!this.#globalSettings.images) this.#globalSettings.images = {};
        this.#globalSettings.images.blockImages = blocked;
        this.#markModified("images", "blockImages");
        this.#save();
    }
    getEnabledModels() { return this.#settings.enabledModels; }
    getDefaultTools() {
        const tools = this.#settings.defaultTools;
        if (tools === undefined) return undefined;
        return resolveDefaultTools(Array.isArray(tools) ? tools.filter((tool) => typeof tool === "string") : []);
    }
    setEnabledModels(patterns) {
        this.#globalSettings.enabledModels = patterns;
        this.#markModified("enabledModels");
        this.#save();
    }
    getDoubleEscapeAction() { return this.#settings.doubleEscapeAction ?? "tree"; }
    setDoubleEscapeAction(action) {
        this.#globalSettings.doubleEscapeAction = action;
        this.#markModified("doubleEscapeAction");
        this.#save();
    }
    getTreeFilterMode() {
        const mode = this.#settings.treeFilterMode;
        const valid = ["default", "no-tools", "user-only", "labeled-only", "all"];
        return mode && valid.includes(mode) ? mode : "default";
    }
    setTreeFilterMode(mode) {
        this.#globalSettings.treeFilterMode = mode;
        this.#markModified("treeFilterMode");
        this.#save();
    }
    getShowHardwareCursor() {
        return this.#settings.showHardwareCursor ?? process.env.PI_HARDWARE_CURSOR === "1";
    }
    setShowHardwareCursor(enabled) {
        this.#globalSettings.showHardwareCursor = enabled;
        this.#markModified("showHardwareCursor");
        this.#save();
    }
    getEditorPaddingX() { return this.#settings.editorPaddingX ?? 1; }
    setEditorPaddingX(padding) {
        this.#globalSettings.editorPaddingX = Math.max(0, Math.min(3, Math.floor(padding)));
        this.#markModified("editorPaddingX");
        this.#save();
    }
    getOutputPad() { return this.#settings.outputPad === 0 ? 0 : 1; }
    setOutputPad(padding) {
        this.#globalSettings.outputPad = padding;
        this.#markModified("outputPad");
        this.#save();
    }
    getAutocompleteMaxVisible() { return this.#settings.autocompleteMaxVisible ?? 5; }
    setAutocompleteMaxVisible(maxVisible) {
        this.#globalSettings.autocompleteMaxVisible = Math.max(3, Math.min(20, Math.floor(maxVisible)));
        this.#markModified("autocompleteMaxVisible");
        this.#save();
    }
    getCodeBlockIndent() { return this.#settings.markdown?.codeBlockIndent ?? "  "; }
    getMermaidRenderingMode() {
        const mode = this.#settings.markdown?.mermaid;
        return mode === "off" || mode === "final" ? mode : "streaming";
    }
    setMermaidRenderingMode(mode) {
        this.#globalSettings.markdown ??= {};
        this.#globalSettings.markdown.mermaid = mode;
        this.#markModified("markdown", "mermaid");
        this.#save();
    }
    getWarnings() { return { ...(this.#settings.warnings ?? {}) }; }
    setWarnings(warnings) {
        this.#globalSettings.warnings = { ...warnings };
        this.#markModified("warnings");
        this.#save();
    }
}
