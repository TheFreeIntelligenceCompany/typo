// Public SessionManager surface for extensions. Ported from Pi 1.0.0
// packages/coding-agent/src/core/session-manager.ts. The projection helpers in
// vendor/pi-coding-agent/session-projection.mjs are reused for every context,
// branch, and projection query.
import {randomBytes as sessionRandomBytes, randomUUID as sessionRandomUUID} from "node:crypto";
import {
    appendFileSync as sessionAppendFileSync,
    closeSync as sessionCloseSync,
    createReadStream as sessionCreateReadStream,
    existsSync as sessionExistsSync,
    fsyncSync as sessionFsyncSync,
    mkdirSync as sessionMkdirSync,
    openSync as sessionOpenSync,
    readSync as sessionReadSync,
    readdirSync as sessionReaddirSync,
    realpathSync as sessionRealpathSync,
    renameSync as sessionRenameSync,
    rmSync as sessionRmSync,
    statSync as sessionStatSync,
    writeFileSync as sessionWriteFileSync,
} from "node:fs";
import {readdir as sessionFsReaddir, stat as sessionFsStat} from "node:fs/promises";
import {homedir as sessionHomedir} from "node:os";
import * as sessionPath from "node:path";
import {createInterface as sessionCreateInterface} from "node:readline";
import {StringDecoder as SessionStringDecoder} from "node:string_decoder";
import {fileURLToPath as sessionFileURLToPath} from "node:url";

const CURRENT_SESSION_VERSION = 3;
const SESSION_READ_BUFFER_SIZE = 1024 * 1024;
const SESSION_HEADER_READ_BUFFER_SIZE = 4096;
const MAX_SESSION_HEADER_SCAN_BYTES = 1024 * 1024;
const SESSION_ID_PATTERN = /^[A-Za-z0-9](?:[A-Za-z0-9._-]*[A-Za-z0-9])?$/;

function sessionIsAbortError(error) {
    return error && (error.name === "AbortError" || error.code === "ABORT_ERR");
}

function sessionThrowIfAborted(signal) {
    if (!signal?.aborted) return;
    if (typeof signal.throwIfAborted === "function") signal.throwIfAborted();
    const error = new Error("This operation was aborted");
    error.name = "AbortError";
    throw error;
}

function sessionNormalizePath(input) {
    let value = String(input);
    if (value === "~") return sessionHomedir();
    if (value.startsWith("~/") || (process.platform === "win32" && value.startsWith("~\\"))) {
        value = sessionPath.join(sessionHomedir(), value.slice(2));
    }
    if (value.startsWith("file://")) value = sessionFileURLToPath(value);
    return value;
}

function sessionResolvePath(input) {
    return sessionPath.resolve(sessionNormalizePath(input));
}

function sessionAgentDir() {
    const hostDir = globalThis[Symbol.for("typo.agent-dir")];
    if (hostDir) return sessionNormalizePath(hostDir);
    const envDir = process.env.PI_CODING_AGENT_DIR;
    if (envDir) return sessionNormalizePath(envDir);
    return sessionPath.join(sessionHomedir(), ".pi", "agent");
}

function sessionSessionsDir() {
    return sessionPath.join(sessionAgentDir(), "sessions");
}

function sessionDefaultSessionDirPath(cwd, agentDir = sessionAgentDir()) {
    const resolvedCwd = sessionResolvePath(cwd);
    const resolvedAgentDir = sessionResolvePath(agentDir);
    const safePath = `--${resolvedCwd.replace(/^[/\\]/, "").replace(/[/\\:]/g, "-")}--`;
    return sessionPath.join(resolvedAgentDir, "sessions", safePath);
}

function sessionDefaultSessionDir(cwd, agentDir = sessionAgentDir()) {
    const dir = sessionDefaultSessionDirPath(cwd, agentDir);
    if (!sessionExistsSync(dir)) sessionMkdirSync(dir, {recursive: true});
    return dir;
}

function sessionUuidv7() {
    const bytes = sessionRandomBytes(16);
    const now = BigInt(Date.now());
    bytes[0] = Number((now >> 40n) & 0xffn);
    bytes[1] = Number((now >> 32n) & 0xffn);
    bytes[2] = Number((now >> 24n) & 0xffn);
    bytes[3] = Number((now >> 16n) & 0xffn);
    bytes[4] = Number((now >> 8n) & 0xffn);
    bytes[5] = Number(now & 0xffn);
    bytes[6] = (bytes[6] & 0x0f) | 0x70;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = bytes.toString("hex");
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
}

function sessionCreateSessionId() {
    return sessionUuidv7();
}

function sessionAssertValidSessionId(id) {
    if (!SESSION_ID_PATTERN.test(id)) {
        throw new Error(
            "Session id must be non-empty, contain only alphanumeric characters, '-', '_', and '.', " +
                "and start and end with an alphanumeric character",
        );
    }
}

function sessionGenerateId(byId) {
    for (let index = 0; index < 100; index++) {
        const id = sessionRandomUUID().slice(0, 8);
        if (!byId.has(id)) return id;
    }
    return sessionRandomUUID();
}

function sessionParseEntryLine(line) {
    if (!line.trim()) return null;
    try {
        return JSON.parse(line);
    } catch {
        return null;
    }
}

class SessionHeaderScanLimitError extends Error {
    constructor(filePath) {
        super(`Session header exceeds ${MAX_SESSION_HEADER_SCAN_BYTES}-byte scan limit: ${filePath}`);
        this.name = "SessionHeaderScanLimitError";
    }
}

function sessionParseSessionHeaderCandidate(line) {
    if (!line.trim()) return undefined;
    const entry = sessionParseEntryLine(line);
    if (!entry) return undefined;
    if (entry.type !== "session" || typeof entry.id !== "string") return null;
    return entry;
}

function sessionReadSessionHeader(filePath) {
    const fd = sessionOpenSync(filePath, "r");
    try {
        const decoder = new SessionStringDecoder("utf8");
        const buffer = Buffer.allocUnsafe(SESSION_HEADER_READ_BUFFER_SIZE);
        const lineChunks = [];
        let scannedBytes = 0;

        while (scannedBytes < MAX_SESSION_HEADER_SCAN_BYTES) {
            const readLength = Math.min(buffer.length, MAX_SESSION_HEADER_SCAN_BYTES - scannedBytes);
            const bytesRead = sessionReadSync(fd, buffer, 0, readLength, null);
            if (bytesRead === 0) {
                lineChunks.push(decoder.end());
                return sessionParseSessionHeaderCandidate(lineChunks.join("")) ?? null;
            }
            scannedBytes += bytesRead;

            const chunk = decoder.write(buffer.subarray(0, bytesRead));
            let lineStart = 0;
            let newlineIndex = chunk.indexOf("\n", lineStart);
            while (newlineIndex !== -1) {
                lineChunks.push(chunk.slice(lineStart, newlineIndex));
                const header = sessionParseSessionHeaderCandidate(lineChunks.join(""));
                if (header !== undefined) return header;
                lineChunks.length = 0;
                lineStart = newlineIndex + 1;
                newlineIndex = chunk.indexOf("\n", lineStart);
            }
            lineChunks.push(chunk.slice(lineStart));
        }

        const probe = Buffer.allocUnsafe(1);
        if (sessionReadSync(fd, probe, 0, probe.length, null) === 0) {
            lineChunks.push(decoder.end());
            return sessionParseSessionHeaderCandidate(lineChunks.join("")) ?? null;
        }
        throw new SessionHeaderScanLimitError(filePath);
    } finally {
        sessionCloseSync(fd);
    }
}

function sessionReadSessionHeaderForDiscovery(filePath) {
    try {
        return sessionReadSessionHeader(filePath);
    } catch {
        return null;
    }
}

function sessionGetSessionHeaderCwd(header) {
    return typeof header.cwd === "string" ? header.cwd : undefined;
}

function sessionCwdMatches(cwd, resolvedCwd) {
    return cwd !== undefined && cwd !== "" && sessionResolvePath(cwd) === resolvedCwd;
}

// Exported for testing in Pi; intentionally kept private here because the
// public @earendil-works/pi-coding-agent entry point does not expose it.
function sessionLoadEntriesFromFile(filePath) {
    const resolvedFilePath = sessionNormalizePath(filePath);
    if (!sessionExistsSync(resolvedFilePath)) return [];

    const entries = [];
    let pending = "";
    const fd = sessionOpenSync(resolvedFilePath, "r");
    try {
        const decoder = new SessionStringDecoder("utf8");
        const buffer = Buffer.allocUnsafe(SESSION_READ_BUFFER_SIZE);

        while (true) {
            const bytesRead = sessionReadSync(fd, buffer, 0, buffer.length, null);
            if (bytesRead === 0) break;

            pending += decoder.write(buffer.subarray(0, bytesRead));
            let lineStart = 0;
            let newlineIndex = pending.indexOf("\n", lineStart);
            while (newlineIndex !== -1) {
                const entry = sessionParseEntryLine(pending.slice(lineStart, newlineIndex));
                if (entry) entries.push(entry);
                lineStart = newlineIndex + 1;
                newlineIndex = pending.indexOf("\n", lineStart);
            }
            pending = pending.slice(lineStart);
        }

        pending += decoder.end();
        const finalEntry = sessionParseEntryLine(pending);
        if (finalEntry) entries.push(finalEntry);
    } finally {
        sessionCloseSync(fd);
    }

    if (entries.length === 0) return entries;
    const header = entries[0];
    if (header.type !== "session" || typeof header.id !== "string") return [];
    if (pending) sessionAppendFileSync(resolvedFilePath, "\n");
    return entries;
}

// Exported for testing in Pi; intentionally kept private here because the
// public @earendil-works/pi-coding-agent entry point does not expose it.
function sessionFindMostRecentSession(sessionDir, cwd) {
    const resolvedSessionDir = sessionNormalizePath(sessionDir);
    const resolvedCwd = cwd ? sessionResolvePath(cwd) : undefined;
    try {
        const files = sessionReaddirSync(resolvedSessionDir)
            .filter((file) => file.endsWith(".jsonl"))
            .map((file) => sessionPath.join(resolvedSessionDir, file))
            // A dangling link must not hide the other sessions.
            .flatMap((filePath) => {
                try {
                    return [{path: filePath, mtime: sessionStatSync(filePath).mtimeMs}];
                } catch {
                    return [];
                }
            })
            .sort((left, right) => right.mtime - left.mtime);

        for (const {path} of files) {
            const header = sessionReadSessionHeaderForDiscovery(path);
            if (header && (!resolvedCwd || sessionCwdMatches(sessionGetSessionHeaderCwd(header), resolvedCwd))) {
                return path;
            }
        }
        return null;
    } catch {
        return null;
    }
}

function sessionMigrateV1ToV2(entries) {
    const ids = new Set();
    let previousId = null;
    for (const entry of entries) {
        if (entry.type === "session") {
            entry.version = 2;
            continue;
        }
        entry.id = sessionGenerateId(ids);
        entry.parentId = previousId;
        previousId = entry.id;
        ids.add(entry.id);
        if (entry.type === "compaction" && typeof entry.firstKeptEntryIndex === "number") {
            const targetEntry = entries[entry.firstKeptEntryIndex];
            if (targetEntry && targetEntry.type !== "session") entry.firstKeptEntryId = targetEntry.id;
            delete entry.firstKeptEntryIndex;
        }
    }
}

function sessionMigrateV2ToV3(entries) {
    for (const entry of entries) {
        if (entry.type === "session") {
            entry.version = 3;
            continue;
        }
        if (entry.type === "message" && entry.message?.role === "hookMessage") entry.message.role = "custom";
    }
}

function sessionMigrateToCurrentVersion(entries) {
    const header = entries.find((entry) => entry.type === "session");
    const version = header?.version ?? 1;
    if (version >= CURRENT_SESSION_VERSION) return false;
    if (version < 2) sessionMigrateV1ToV2(entries);
    if (version < 3) sessionMigrateV2ToV3(entries);
    return true;
}

function sessionContentText(content, separator = "\n") {
    if (typeof content === "string") return content;
    return content.filter((block) => block.type === "text").map((block) => block.text).join(separator);
}

function sessionGetCurrentTools(messages) {
    const tools = new Map();
    for (const message of messages) {
        if (message.role !== "system") continue;
        for (const tool of message.toolsRemoved ?? []) tools.delete(tool.name);
        for (const tool of message.toolsAdded ?? []) tools.set(tool.name, tool);
    }
    return [...tools.values()];
}

function sessionGetCurrentSystemMessage(messages) {
    const content = [];
    const sections = new Map();
    let timestamp;
    for (const message of messages) {
        if (message.role !== "system") continue;
        timestamp ??= message.timestamp;
        const text = sessionContentText(message.content);
        if (text.length > 0) content.push(text);
        for (const [name, value] of Object.entries(message.sections ?? {})) {
            if (value === null) sections.delete(name);
            else sections.set(name, value);
        }
    }
    const tools = sessionGetCurrentTools(messages);
    if (timestamp === undefined && tools.length === 0) return undefined;
    return {
        role: "system",
        content: content.join("\n\n"),
        ...(sections.size > 0 ? {sections: Object.fromEntries(sections)} : {}),
        ...(tools.length > 0 ? {toolsAdded: tools} : {}),
        timestamp: timestamp ?? 0,
    };
}

function sessionIsMessageWithContent(message) {
    return typeof message?.role === "string" && "content" in message;
}

function sessionExtractTextContent(message) {
    const content = message.content;
    if (typeof content === "string") return content;
    return content
        .filter((block) => block.type === "text")
        .map((block) => block.text)
        .join(" ");
}

function sessionGetMessageActivityTime(entry) {
    const message = entry.message;
    if (!sessionIsMessageWithContent(message)) return undefined;
    if (message.role !== "user" && message.role !== "assistant") return undefined;
    if (typeof message.timestamp === "number") return message.timestamp;
    const timestamp = new Date(entry.timestamp).getTime();
    return Number.isNaN(timestamp) ? undefined : timestamp;
}

async function sessionBuildSessionInfo(filePath, signal, fileStats) {
    try {
        const stats = fileStats ?? (await sessionFsStat(filePath));
        let header = null;
        let messageCount = 0;
        let firstMessage = "";
        const allMessages = [];
        let name;
        let lastActivityTime;

        const input = sessionCreateReadStream(filePath, {encoding: "utf8", signal});
        const reader = sessionCreateInterface({input, crlfDelay: Infinity});

        for await (const line of reader) {
            const entry = sessionParseEntryLine(line);
            if (!entry) continue;

            if (!header) {
                if (entry.type !== "session") return null;
                header = entry;
                continue;
            }

            if (entry.type === "session_info") name = entry.name?.trim() || undefined;
            if (entry.type !== "message") continue;
            messageCount++;

            const activityTime = sessionGetMessageActivityTime(entry);
            if (typeof activityTime === "number") {
                lastActivityTime = Math.max(lastActivityTime ?? 0, activityTime);
            }

            const message = entry.message;
            if (!sessionIsMessageWithContent(message)) continue;
            if (message.role !== "user" && message.role !== "assistant") continue;

            const textContent = sessionExtractTextContent(message);
            if (!textContent) continue;
            allMessages.push(textContent);
            if (!firstMessage && message.role === "user") firstMessage = textContent;
        }

        if (!header) return null;

        const cwd = typeof header.cwd === "string" ? header.cwd : "";
        const parentSessionPath = header.parentSession;
        const headerTime = typeof header.timestamp === "string" ? new Date(header.timestamp).getTime() : NaN;
        const modified =
            typeof lastActivityTime === "number" && lastActivityTime > 0
                ? new Date(lastActivityTime)
                : !Number.isNaN(headerTime)
                  ? new Date(headerTime)
                  : stats.mtime;

        return {
            path: filePath,
            id: header.id,
            cwd,
            name,
            parentSessionPath,
            created: new Date(header.timestamp),
            modified,
            messageCount,
            firstMessage: firstMessage || "(no messages)",
            allMessagesText: allMessages.join(" "),
        };
    } catch (error) {
        if (sessionIsAbortError(error) || signal?.aborted) sessionThrowIfAborted(signal);
        return null;
    }
}

function sessionSortSessionInfos(sessions) {
    return sessions.sort((left, right) => right.modified.getTime() - left.modified.getTime());
}

async function sessionListSessionsFromDir(dir, onProgress, signal) {
    sessionThrowIfAborted(signal);
    if (!sessionExistsSync(dir)) return [];

    try {
        const directoryEntries = await sessionFsReaddir(dir);
        const files = directoryEntries
            .filter((file) => file.endsWith(".jsonl"))
            .sort((left, right) => right.localeCompare(left))
            .map((file) => sessionPath.join(dir, file));
        const total = files.length;
        const partialSessions = [];
        let loaded = 0;
        const results = [];

        for (const file of files) {
            sessionThrowIfAborted(signal);
            const info = await sessionBuildSessionInfo(file, signal);
            loaded++;
            if (info) {
                results.push(info);
                partialSessions.push(info);
            }
            const publishPartial = loaded === 1 || loaded % 10 === 0 || loaded === total;
            onProgress?.(loaded, total, publishPartial ? sessionSortSessionInfos([...partialSessions]) : undefined);
        }
        return results.filter((info) => info !== null);
    } catch (error) {
        if (sessionIsAbortError(error) || signal?.aborted) sessionThrowIfAborted(signal);
        return [];
    }
}

export class SessionManager {
    constructor(cwd, sessionDir, sessionFile, persist, newSessionOptions, preloadedFileEntries) {
        this.sessionId = "";
        this.sessionFile = undefined;
        this.sessionDir = sessionNormalizePath(sessionDir);
        this.cwd = sessionResolvePath(cwd);
        this.persist = persist;
        this.flushed = false;
        this.fileEntries = [];
        this.byId = new Map();
        this.labelsById = new Map();
        this.labelTimestampsById = new Map();
        this.leafId = null;

        if (persist && this.sessionDir && !sessionExistsSync(this.sessionDir)) {
            sessionMkdirSync(this.sessionDir, {recursive: true});
        }

        if (sessionFile) {
            this._setSessionFile(sessionFile, preloadedFileEntries);
        } else if (preloadedFileEntries?.length) {
            this._loadEntries(preloadedFileEntries, newSessionOptions);
        } else {
            this.newSession(newSessionOptions);
        }
    }

    setSessionFile(sessionFile) {
        this._setSessionFile(sessionFile);
    }

    _setSessionFile(sessionFile, preloadedFileEntries) {
        this.sessionFile = sessionResolvePath(sessionFile);
        if (sessionExistsSync(this.sessionFile)) {
            const entries = preloadedFileEntries ?? sessionLoadEntriesFromFile(this.sessionFile);
            if (entries.length === 0) {
                const explicitPath = this.sessionFile;
                if (sessionStatSync(explicitPath).size > 0) {
                    throw new Error(`Session file is not a valid pi session: ${explicitPath}`);
                }
                this.newSession();
                this.sessionFile = explicitPath;
                this._rewriteFile();
                this.flushed = true;
                return;
            }
            this._loadEntries(entries);
            this.flushed = true;
        } else {
            const explicitPath = this.sessionFile;
            this.newSession();
            this.sessionFile = explicitPath;
        }
    }

    newSession(options) {
        if (options?.id !== undefined) sessionAssertValidSessionId(options.id);
        this.sessionId = options?.id ?? sessionCreateSessionId();
        const timestamp = new Date().toISOString();
        const header = {
            type: "session",
            version: CURRENT_SESSION_VERSION,
            id: this.sessionId,
            timestamp,
            cwd: this.cwd,
            parentSession: options?.parentSession,
        };
        this.fileEntries = [header];
        this.byId.clear();
        this.labelsById.clear();
        this.labelTimestampsById.clear();
        this.leafId = null;
        this.flushed = false;

        if (this.persist) {
            const fileTimestamp = timestamp.replace(/[:.]/g, "-");
            this.sessionFile = sessionPath.join(this.getSessionDir(), `${fileTimestamp}_${this.sessionId}.jsonl`);
        }
        return this.sessionFile;
    }

    _loadEntries(entries, options) {
        const header = entries.find((entry) => entry.type === "session");
        if (header) {
            this.fileEntries = entries;
            this.sessionId = header.id;
            if (sessionMigrateToCurrentVersion(this.fileEntries)) this._rewriteFile();
        } else {
            this.newSession(options);
            this.fileEntries = this.fileEntries.concat(entries);
        }
        this._buildIndex();
    }

    _buildIndex() {
        this.byId.clear();
        this.labelsById.clear();
        this.labelTimestampsById.clear();
        this.leafId = null;
        for (const entry of this.fileEntries) {
            if (entry.type === "session") continue;
            this.byId.set(entry.id, entry);
            this.leafId = entry.id;
            if (entry.type === "label") {
                if (entry.label) {
                    this.labelsById.set(entry.targetId, entry.label);
                    this.labelTimestampsById.set(entry.targetId, entry.timestamp);
                } else {
                    this.labelsById.delete(entry.targetId);
                    this.labelTimestampsById.delete(entry.targetId);
                }
            }
        }
    }

    _rewriteFile() {
        if (!this.persist || !this.sessionFile) return;
        // Written beside the target and renamed over it, so a crash or a full
        // disk leaves the previous history.
        let target = this.sessionFile;
        let mode = 0o600;
        if (sessionExistsSync(target)) {
            target = sessionRealpathSync(target);
            mode = sessionStatSync(target).mode & 0o777;
        }
        const temporary = `${target}.${process.pid}.tmp`;
        try {
            const fd = sessionOpenSync(temporary, "wx", mode);
            try {
                for (const entry of this.fileEntries) {
                    sessionWriteFileSync(fd, `${JSON.stringify(entry)}\n`);
                }
                sessionFsyncSync(fd);
            } finally {
                sessionCloseSync(fd);
            }
            sessionRenameSync(temporary, target);
        } catch (error) {
            sessionRmSync(temporary, {force: true});
            throw error;
        }
    }

    isPersisted() {
        return this.persist;
    }

    getCwd() {
        return this.cwd;
    }

    getSessionDir() {
        return this.sessionDir;
    }

    usesDefaultSessionDir() {
        return this.sessionDir === sessionDefaultSessionDirPath(this.cwd);
    }

    getSessionId() {
        return this.sessionId;
    }

    getSessionFile() {
        return this.sessionFile;
    }

    _hasConversation() {
        return this.fileEntries.some(
            (entry) =>
                entry.type === "message" &&
                (entry.message.role === "user" || entry.message.role === "assistant"),
        );
    }

    _persist(entry) {
        if (!this.persist || !this.sessionFile) return;
        if (!this.flushed) {
            if (!this._hasConversation()) return;
            const fd = sessionOpenSync(this.sessionFile, "wx", 0o600);
            try {
                for (const existing of this.fileEntries) {
                    sessionWriteFileSync(fd, `${JSON.stringify(existing)}\n`);
                }
            } finally {
                sessionCloseSync(fd);
            }
            this.flushed = true;
        } else {
            sessionAppendFileSync(this.sessionFile, `${JSON.stringify(entry)}\n`);
        }
    }

    _appendEntry(entry) {
        this.fileEntries.push(entry);
        this.byId.set(entry.id, entry);
        this.leafId = entry.id;
        this._persist(entry);
    }

    appendMessage(message) {
        const entry = {
            type: "message",
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
            message,
        };
        this._appendEntry(entry);
        return entry.id;
    }

    appendThinkingLevelChange(thinkingLevel) {
        const entry = {
            type: "thinking_level_change",
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
            thinkingLevel,
        };
        this._appendEntry(entry);
        return entry.id;
    }

    appendModelChange(provider, modelId) {
        const entry = {
            type: "model_change",
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
            provider,
            modelId,
        };
        this._appendEntry(entry);
        return entry.id;
    }

    appendUsage(kind, provider, model, usage, note) {
        const entry = {
            type: "usage",
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
            kind,
            provider,
            model,
            usage,
            ...(note ? {note} : {}),
        };
        this._appendEntry(entry);
        return entry;
    }

    appendCompaction(summary, firstKeptEntryId, tokensBefore, details, fromHook, usage) {
        const timestamp = new Date().toISOString();
        const systemMessage = sessionGetCurrentSystemMessage(this.buildSessionProjection().messages);
        const id = sessionGenerateId(this.byId);
        const entry = {
            type: "compaction",
            id,
            parentId: this.leafId,
            timestamp,
            summary,
            firstKeptEntryId: firstKeptEntryId ?? id,
            tokensBefore,
            details,
            usage,
            fromHook,
            ...(systemMessage ? {systemMessage: {...systemMessage, timestamp: new Date(timestamp).getTime()}} : {}),
        };
        this._appendEntry(entry);
        return entry.id;
    }

    appendCustomEntry(customType, data) {
        const entry = {
            type: "custom",
            customType,
            data,
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
        };
        this._appendEntry(entry);
        return entry.id;
    }

    appendSessionInfo(name) {
        const sanitizedName = name.replace(/[\r\n]+/g, " ").trim();
        const entry = {
            type: "session_info",
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
            name: sanitizedName,
        };
        this._appendEntry(entry);
        return entry.id;
    }

    getSessionName() {
        for (let index = this.fileEntries.length - 1; index >= 0; index--) {
            const entry = this.fileEntries[index];
            if (entry.type === "session_info") return entry.name?.trim() || undefined;
        }
        return undefined;
    }

    appendCustomMessageEntry(customType, content, display, details) {
        const entry = {
            type: "custom_message",
            customType,
            content,
            display,
            details,
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
        };
        this._appendEntry(entry);
        return entry.id;
    }

    appendContextEdit(targetId, replacement) {
        if (
            replacement !== null &&
            (typeof replacement !== "object" ||
                !("content" in replacement) ||
                (typeof replacement.content !== "string" && !Array.isArray(replacement.content)))
        ) {
            throw new Error("Context edit replacement must be null or contain string/array content");
        }
        const target = this.byId.get(targetId);
        if (!target) throw new Error(`Entry ${targetId} not found`);
        if (!this.getBranch().some((entry) => entry.id === targetId)) {
            throw new Error(`Entry ${targetId} is not on the active branch`);
        }
        const editable =
            target.type === "custom_message" ||
            (target.type === "message" &&
                (target.message.role === "user" ||
                    target.message.role === "assistant" ||
                    target.message.role === "toolResult"));
        if (!editable) throw new Error(`Entry ${targetId} does not contribute editable model content`);
        const targetRole = target.type === "message" ? target.message.role : "custom";
        const normalizedReplacement =
            replacement !== null &&
            (targetRole === "assistant" || targetRole === "toolResult") &&
            typeof replacement.content === "string"
                ? {content: [{type: "text", text: replacement.content}]}
                : replacement;
        const entry = {
            type: "context_edit",
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
            targetId,
            replacement: normalizedReplacement,
        };
        this._appendEntry(entry);
        return entry.id;
    }

    getLeafId() {
        return this.leafId;
    }

    getLeafEntry() {
        return this.leafId ? this.byId.get(this.leafId) : undefined;
    }

    getEntry(id) {
        return this.byId.get(id);
    }

    getChildren(parentId) {
        const children = [];
        for (const entry of this.byId.values()) {
            if (entry.parentId === parentId) children.push(entry);
        }
        return children;
    }

    getLabel(id) {
        return this.labelsById.get(id);
    }

    appendLabelChange(targetId, label) {
        if (!this.byId.has(targetId)) throw new Error(`Entry ${targetId} not found`);
        const entry = {
            type: "label",
            id: sessionGenerateId(this.byId),
            parentId: this.leafId,
            timestamp: new Date().toISOString(),
            targetId,
            label,
        };
        this._appendEntry(entry);
        if (label) {
            this.labelsById.set(targetId, label);
            this.labelTimestampsById.set(targetId, entry.timestamp);
        } else {
            this.labelsById.delete(targetId);
            this.labelTimestampsById.delete(targetId);
        }
        return entry.id;
    }

    getBranch(fromId) {
        const path = [];
        const startId = fromId ?? this.leafId;
        let current = startId ? this.byId.get(startId) : undefined;
        const seen = new Set();
        while (current && !seen.has(current)) {
            seen.add(current);
            path.push(current);
            current = current.parentId ? this.byId.get(current.parentId) : undefined;
        }
        path.reverse();
        return path;
    }

    buildContextEntries() {
        return buildContextEntries(this.getEntries(), this.leafId, this.byId);
    }

    buildSessionProjection() {
        return buildSessionProjection(this.getEntries(), this.leafId, this.byId);
    }

    buildSessionContext() {
        const {messages, thinkingLevel, model} = this.buildSessionProjection();
        return {messages, thinkingLevel, model};
    }

    getHeader() {
        return this.fileEntries.find((entry) => entry.type === "session") ?? null;
    }

    getEntryCount() {
        return this.byId.size;
    }

    getEntries() {
        return this.fileEntries.filter((entry) => entry.type !== "session");
    }

    getTree() {
        const entries = this.getEntries();
        const nodeMap = new Map();
        const roots = [];

        for (const entry of entries) {
            const label = this.labelsById.get(entry.id);
            const labelTimestamp = this.labelTimestampsById.get(entry.id);
            nodeMap.set(entry.id, {entry, children: [], label, labelTimestamp});
        }

        for (const entry of entries) {
            const node = nodeMap.get(entry.id);
            if (entry.parentId === null || entry.parentId === entry.id) {
                roots.push(node);
            } else {
                const parent = nodeMap.get(entry.parentId);
                if (parent) parent.children.push(node);
                else roots.push(node);
            }
        }

        const stack = [...roots];
        while (stack.length > 0) {
            const node = stack.pop();
            node.children.sort(
                (left, right) =>
                    new Date(left.entry.timestamp).getTime() - new Date(right.entry.timestamp).getTime(),
            );
            stack.push(...node.children);
        }
        return roots;
    }

    branch(branchFromId) {
        if (!this.byId.has(branchFromId)) throw new Error(`Entry ${branchFromId} not found`);
        this.leafId = branchFromId;
    }

    resetLeaf() {
        this.leafId = null;
    }

    branchWithSummary(branchFromId, summary, details, fromHook, usage) {
        if (branchFromId !== null && !this.byId.has(branchFromId)) {
            throw new Error(`Entry ${branchFromId} not found`);
        }
        const fromId = this.leafId ?? "root";
        this.leafId = branchFromId;
        const entry = {
            type: "branch_summary",
            id: sessionGenerateId(this.byId),
            parentId: branchFromId,
            timestamp: new Date().toISOString(),
            fromId,
            summary,
            details,
            usage,
            fromHook,
        };
        this._appendEntry(entry);
        return entry.id;
    }

    createBranchedSession(leafId) {
        const previousSessionFile = this.sessionFile;
        const path = this.getBranch(leafId);
        if (path.length === 0) throw new Error(`Entry ${leafId} not found`);

        const pathWithoutLabels = [];
        const replacementByLabelId = new Map();
        const pendingLabelIds = [];
        let pathParentId = null;
        for (const entry of path) {
            if (entry.type === "label") {
                pendingLabelIds.push(entry.id);
                continue;
            }
            for (const labelId of pendingLabelIds) replacementByLabelId.set(labelId, entry.id);
            pendingLabelIds.length = 0;
            pathWithoutLabels.push(
                entry.type === "compaction"
                    ? {
                          ...entry,
                          parentId: pathParentId,
                          firstKeptEntryId:
                              entry.firstKeptEntryId === entry.id
                                  ? entry.id
                                  : (replacementByLabelId.get(entry.firstKeptEntryId) ?? entry.firstKeptEntryId),
                      }
                    : {...entry, parentId: pathParentId},
            );
            pathParentId = entry.id;
        }

        const newSessionId = sessionCreateSessionId();
        const timestamp = new Date().toISOString();
        const fileTimestamp = timestamp.replace(/[:.]/g, "-");
        const newSessionFile = sessionPath.join(this.getSessionDir(), `${fileTimestamp}_${newSessionId}.jsonl`);

        const header = {
            type: "session",
            version: CURRENT_SESSION_VERSION,
            id: newSessionId,
            timestamp,
            cwd: this.cwd,
            parentSession: this.persist ? previousSessionFile : undefined,
        };

        const pathEntryIds = new Set(pathWithoutLabels.map((entry) => entry.id));
        const labelsToWrite = [];
        for (const [targetId, label] of this.labelsById) {
            if (pathEntryIds.has(targetId)) {
                labelsToWrite.push({
                    targetId,
                    label,
                    timestamp: this.labelTimestampsById.get(targetId),
                });
            }
        }

        if (this.persist) {
            const lastEntryId = pathWithoutLabels[pathWithoutLabels.length - 1]?.id || null;
            let parentId = lastEntryId;
            const labelEntries = [];
            for (const {targetId, label, timestamp: labelTimestamp} of labelsToWrite) {
                const labelEntry = {
                    type: "label",
                    id: sessionGenerateId(new Set(pathEntryIds)),
                    parentId,
                    timestamp: labelTimestamp,
                    targetId,
                    label,
                };
                pathEntryIds.add(labelEntry.id);
                labelEntries.push(labelEntry);
                parentId = labelEntry.id;
            }

            this.fileEntries = [header, ...pathWithoutLabels, ...labelEntries];
            this.sessionId = newSessionId;
            this.sessionFile = newSessionFile;
            this._buildIndex();

            if (this._hasConversation()) {
                this._rewriteFile();
                this.flushed = true;
            } else {
                this.flushed = false;
            }
            return newSessionFile;
        }

        const labelEntries = [];
        let parentId = pathWithoutLabels[pathWithoutLabels.length - 1]?.id || null;
        for (const {targetId, label, timestamp: labelTimestamp} of labelsToWrite) {
            const labelEntry = {
                type: "label",
                id: sessionGenerateId(new Set([...pathEntryIds, ...labelEntries.map((entry) => entry.id)])),
                parentId,
                timestamp: labelTimestamp,
                targetId,
                label,
            };
            labelEntries.push(labelEntry);
            parentId = labelEntry.id;
        }
        this.fileEntries = [header, ...pathWithoutLabels, ...labelEntries];
        this.sessionId = newSessionId;
        this._buildIndex();
        return undefined;
    }

    static create(cwd, sessionDir, options) {
        const dir = sessionDir ? sessionNormalizePath(sessionDir) : sessionDefaultSessionDir(cwd);
        return new SessionManager(cwd, dir, undefined, true, options);
    }

    static open(path, sessionDir, cwdOverride) {
        const resolvedPath = sessionResolvePath(path);
        let header = null;
        let preloadedFileEntries;
        if (cwdOverride === undefined && sessionExistsSync(resolvedPath)) {
            try {
                header = sessionReadSessionHeader(resolvedPath);
            } catch (error) {
                if (!(error instanceof SessionHeaderScanLimitError)) throw error;
                preloadedFileEntries = sessionLoadEntriesFromFile(resolvedPath);
                const firstEntry = preloadedFileEntries[0];
                header = firstEntry?.type === "session" ? firstEntry : null;
            }
        }
        const cwd = cwdOverride ?? (header ? sessionGetSessionHeaderCwd(header) : undefined) ?? process.cwd();
        const dir = sessionDir ? sessionNormalizePath(sessionDir) : sessionPath.resolve(resolvedPath, "..");
        return new SessionManager(cwd, dir, resolvedPath, true, undefined, preloadedFileEntries);
    }

    static continueRecent(cwd, sessionDir) {
        const dir = sessionDir ? sessionNormalizePath(sessionDir) : sessionDefaultSessionDir(cwd);
        const filterCwd = sessionDir !== undefined && dir !== sessionDefaultSessionDirPath(cwd);
        const mostRecent = sessionFindMostRecentSession(dir, filterCwd ? cwd : undefined);
        if (mostRecent) return new SessionManager(cwd, dir, mostRecent, true);
        return new SessionManager(cwd, dir, undefined, true);
    }

    static inMemory(cwd = process.cwd(), options, entries) {
        return new SessionManager(cwd, "", undefined, false, options, entries);
    }

    static forkFrom(sourcePath, targetCwd, sessionDir, options) {
        const resolvedSourcePath = sessionResolvePath(sourcePath);
        const resolvedTargetCwd = sessionResolvePath(targetCwd);
        const sourceEntries = sessionLoadEntriesFromFile(resolvedSourcePath);
        if (sourceEntries.length === 0) {
            throw new Error(`Cannot fork: source session file is empty or invalid: ${resolvedSourcePath}`);
        }
        const sourceHeader = sourceEntries.find((entry) => entry.type === "session");
        if (!sourceHeader) {
            throw new Error(`Cannot fork: source session has no header: ${resolvedSourcePath}`);
        }

        const dir = sessionDir ? sessionNormalizePath(sessionDir) : sessionDefaultSessionDir(resolvedTargetCwd);
        if (!sessionExistsSync(dir)) sessionMkdirSync(dir, {recursive: true});

        if (options?.id !== undefined) sessionAssertValidSessionId(options.id);
        const newSessionId = options?.id ?? sessionCreateSessionId();
        const timestamp = new Date().toISOString();
        const fileTimestamp = timestamp.replace(/[:.]/g, "-");
        const newSessionFile = sessionPath.join(dir, `${fileTimestamp}_${newSessionId}.jsonl`);
        const newHeader = {
            type: "session",
            version: CURRENT_SESSION_VERSION,
            id: newSessionId,
            timestamp,
            cwd: resolvedTargetCwd,
            parentSession: resolvedSourcePath,
        };
        sessionWriteFileSync(newSessionFile, `${JSON.stringify(newHeader)}\n`, {flag: "wx", mode: 0o600});
        // The new header claims the current version, so the entries must too.
        sessionMigrateToCurrentVersion(sourceEntries);
        for (const entry of sourceEntries) {
            if (entry.type !== "session") sessionAppendFileSync(newSessionFile, `${JSON.stringify(entry)}\n`);
        }
        return new SessionManager(resolvedTargetCwd, dir, newSessionFile, true);
    }

    static findById(cwd, id, sessionDir) {
        const dir = sessionDir ? sessionNormalizePath(sessionDir) : sessionDefaultSessionDir(cwd);
        const filterCwd = sessionDir !== undefined && dir !== sessionDefaultSessionDirPath(cwd);
        const resolvedCwd = sessionResolvePath(cwd);
        try {
            for (const file of sessionReaddirSync(dir)) {
                if (!file.endsWith(".jsonl")) continue;
                const filePath = sessionPath.join(dir, file);
                const header = sessionReadSessionHeaderForDiscovery(filePath);
                if (header?.id !== id) continue;
                if (filterCwd && !sessionCwdMatches(sessionGetSessionHeaderCwd(header), resolvedCwd)) continue;
                return filePath;
            }
        } catch {
            // Exact session discovery is best-effort, matching list().
        }
        return undefined;
    }

    static async list(cwd, sessionDir, onProgress, signal) {
        const dir = sessionDir ? sessionNormalizePath(sessionDir) : sessionDefaultSessionDir(cwd);
        const filterCwd = sessionDir !== undefined && dir !== sessionDefaultSessionDirPath(cwd);
        const resolvedCwd = sessionResolvePath(cwd);
        const includeSession = (session) => !filterCwd || sessionCwdMatches(session.cwd, resolvedCwd);
        const progress = onProgress
            ? (loaded, total, partialSessions) =>
                  onProgress(loaded, total, partialSessions?.filter(includeSession))
            : undefined;
        const sessions = (await sessionListSessionsFromDir(dir, progress, signal)).filter(includeSession);
        return sessionSortSessionInfos(sessions);
    }

    static async listAll(sessionDirOrOnProgress, onProgressOrSignal, signal) {
        const customSessionDir =
            typeof sessionDirOrOnProgress === "string" ? sessionNormalizePath(sessionDirOrOnProgress) : undefined;
        const progress =
            typeof sessionDirOrOnProgress === "function"
                ? sessionDirOrOnProgress
                : typeof onProgressOrSignal === "function"
                  ? onProgressOrSignal
                  : undefined;
        const abortSignal =
            typeof sessionDirOrOnProgress === "string" || typeof onProgressOrSignal === "function"
                ? signal
                : (onProgressOrSignal ?? signal);
        sessionThrowIfAborted(abortSignal);
        if (customSessionDir) {
            return sessionSortSessionInfos(await sessionListSessionsFromDir(customSessionDir, progress, abortSignal));
        }

        const sessionsDir = sessionSessionsDir();
        try {
            if (!sessionExistsSync(sessionsDir)) return [];
            const entries = await sessionFsReaddir(sessionsDir, {withFileTypes: true});
            const dirs = entries
                .filter((entry) => entry.isDirectory() || entry.isSymbolicLink())
                .map((entry) => sessionPath.join(sessionsDir, entry.name));
            const dirFiles = await Promise.all(
                dirs.map(async (dir) => {
                    try {
                        return (await sessionFsReaddir(dir))
                            .filter((file) => file.endsWith(".jsonl"))
                            .map((file) => sessionPath.join(dir, file));
                    } catch {
                        return [];
                    }
                }),
            );
            const candidates = [];
            for (const file of dirFiles.flat()) {
                sessionThrowIfAborted(abortSignal);
                try {
                    candidates.push({path: file, stats: await sessionFsStat(file)});
                } catch {
                    candidates.push({path: file});
                }
            }
            candidates.sort(
                (left, right) =>
                    (right.stats?.mtimeMs ?? Number.NEGATIVE_INFINITY) -
                        (left.stats?.mtimeMs ?? Number.NEGATIVE_INFINITY) ||
                    sessionPath.basename(right.path).localeCompare(sessionPath.basename(left.path)),
            );

            const totalFiles = candidates.length;
            let loaded = 0;
            const partialSessions = [];
            const results = [];
            for (const candidate of candidates) {
                sessionThrowIfAborted(abortSignal);
                const info = await sessionBuildSessionInfo(candidate.path, abortSignal, candidate.stats);
                loaded++;
                if (info) {
                    results.push(info);
                    partialSessions.push(info);
                }
                const publishPartial =
                    loaded === 1 || loaded % 100 === 0 || loaded === totalFiles;
                progress?.(loaded, totalFiles, publishPartial ? sessionSortSessionInfos([...partialSessions]) : undefined);
            }
            return sessionSortSessionInfos(results.filter((info) => info !== null));
        } catch (error) {
            if (sessionIsAbortError(error) || abortSignal?.aborted) sessionThrowIfAborted(abortSignal);
            return [];
        }
    }
}
