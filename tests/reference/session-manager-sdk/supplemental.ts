// Additional public-API coverage for methods the pinned upstream suites do not
// exercise. These assertions use only the exported SessionManager class and
// real files; they run in both the official Pi and Rust extension hosts.
import {mkdirSync, mkdtempSync, readFileSync, rmSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {afterEach, describe, expect, it} from "./harness.ts";
import {SessionManager} from "@earendil-works/pi-coding-agent";
import {assistantMsg, userMsg} from "./utilities.ts";

const roots: string[] = [];

function tempRoot(): string {
    const root = mkdtempSync(join(tmpdir(), "sm-extra-"));
    roots.push(root);
    return root;
}

function project(root: string, name: string): string {
    const cwd = join(root, name);
    mkdirSync(cwd, {recursive: true});
    return cwd;
}

afterEach(() => {
    for (const root of roots.splice(0)) rmSync(root, {recursive: true, force: true});
});

describe("SessionManager supplemental public API", () => {
    it("manages identity, headers, default directory and new sessions", () => {
        const root = tempRoot();
        const cwd = project(root, "project");
        const dir = join(root, "sessions");
        const manager = SessionManager.create(cwd, dir);

        expect(manager.isPersisted()).toBe(true);
        expect(manager.getCwd()).toBe(cwd);
        expect(manager.getSessionDir()).toBe(dir);
        expect(manager.usesDefaultSessionDir()).toBe(false);
        expect(manager.getEntryCount()).toBe(0);
        expect(manager.getHeader()).toMatchObject({type: "session", version: 3, cwd});
        expect(manager.getSessionFile()).toContain(manager.getSessionId());

        const file = manager.newSession({id: "custom.Session_1"});
        expect(manager.getSessionId()).toBe("custom.Session_1");
        expect(file).toContain("custom.Session_1");
        expect(manager.getHeader()).toMatchObject({id: "custom.Session_1", version: 3});

        manager.appendMessage(userMsg("hello"));
        const lines = readFileSync(file!, "utf8").trim().split("\n").map((line) => JSON.parse(line));
        expect(lines.map((entry) => entry.type)).toEqual(["session", "message"]);

        const reopened = SessionManager.open(file!);
        expect(reopened.getSessionId()).toBe("custom.Session_1");
        expect(reopened.getEntryCount()).toBe(1);
    });

    it("finds, continues and forks sessions with cwd filtering", () => {
        const root = tempRoot();
        const cwdA = project(root, "a");
        const cwdB = project(root, "b");
        const dir = join(root, "sessions");

        const a = SessionManager.create(cwdA, dir, {id: "session.a"});
        a.appendMessage(userMsg("from a"));
        const b = SessionManager.create(cwdB, dir, {id: "session.b"});
        b.appendMessage(userMsg("from b"));

        expect(SessionManager.findById(cwdA, "session.a", dir)).toBe(a.getSessionFile());
        expect(SessionManager.findById(cwdA, "session.b", dir)).toBeUndefined();
        expect(SessionManager.findById(cwdA, "missing", dir)).toBeUndefined();

        const continued = SessionManager.continueRecent(cwdA, dir);
        expect(continued.getSessionId()).toBe("session.a");
        expect(continued.getEntries()).toHaveLength(1);

        const forkDir = join(root, "forks");
        const fork = SessionManager.forkFrom(a.getSessionFile()!, cwdB, forkDir, {id: "session.fork"});
        expect(fork.getSessionId()).toBe("session.fork");
        expect(fork.getHeader()).toMatchObject({cwd: cwdB, parentSession: a.getSessionFile()});
        expect(fork.getEntries()).toHaveLength(1);
        expect(fork.getEntries()[0].message.content).toBe("from a");
    });

    it("appends usage, names, labels and custom entries without polluting context", () => {
        const root = tempRoot();
        const manager = SessionManager.inMemory(project(root, "project"));
        const user = manager.appendMessage(userMsg("hi"));
        const assistant = manager.appendMessage(assistantMsg("hello"));

        const usage = manager.appendUsage("turn", "anthropic", "claude-sonnet", {
            input: 10,
            output: 5,
            cacheRead: 0,
            cacheWrite: 0,
            totalTokens: 15,
            cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0},
        }, "note");
        manager.appendSessionInfo("  My\nSession  ");
        const custom = manager.appendCustomEntry("note", {value: 1});
        manager.appendLabelChange(user, "start");

        expect(manager.getSessionName()).toBe("My Session");
        expect(manager.getLabel(user)).toBe("start");
        expect(manager.getChildren(user).map((entry) => entry.id)).toEqual([assistant]);
        expect(manager.getEntryCount()).toBe(6);
        expect(manager.getEntries().find((entry) => entry.id === usage.id)?.type).toBe("usage");
        expect(manager.getEntries().find((entry) => entry.id === custom)?.type).toBe("custom");
        expect(manager.buildContextEntries().map((entry) => entry.type)).toEqual([
            "message",
            "message",
            "usage",
            "session_info",
            "custom",
            "label",
        ]);
        expect(manager.buildSessionProjection().messages.map((message) => message.role)).toEqual([
            "user",
            "assistant",
        ]);

        manager.appendLabelChange(user, undefined);
        expect(manager.getLabel(user)).toBeUndefined();
    });

    it("repairs context through branch-local edits", () => {
        const root = tempRoot();
        const manager = SessionManager.inMemory(project(root, "project"));
        const user = manager.appendMessage(userMsg("original"));
        const assistant = manager.appendMessage(assistantMsg("reply"));

        manager.appendContextEdit(user, {content: "rewritten"});
        expect(manager.buildSessionContext().messages[0].content).toBe("rewritten");
        expect(manager.buildSessionContext().messages[1].content).toEqual([{type: "text", text: "reply"}]);

        manager.branch(user);
        expect(() => manager.appendContextEdit(assistant, {content: "not active"})).toThrow(
            "not on the active branch",
        );
        manager.appendLabelChange(user, "keep");
        manager.appendContextEdit(user, null);
        expect(manager.buildSessionContext().messages).toEqual([]);
    });

    it("lists flat custom directories and honors cancellation", async () => {
        const root = tempRoot();
        const cwdA = project(root, "a");
        const cwdB = project(root, "b");
        const dir = join(root, "flat");

        const a = SessionManager.create(cwdA, dir, {id: "list.a"});
        a.appendMessage(userMsg("first"));
        const b = SessionManager.create(cwdB, dir, {id: "list.b"});
        b.appendMessage(assistantMsg("second"));

        const progress: Array<[number, number, number | undefined]> = [];
        const infos = await SessionManager.listAll(dir, (loaded, total, partial) => {
            progress.push([loaded, total, partial?.length]);
        });
        expect(infos.map((info) => info.id).sort()).toEqual(["list.a", "list.b"]);
        expect(infos.find((info) => info.id === "list.a")?.firstMessage).toBe("first");
        expect(progress[progress.length - 1]?.[0]).toBe(2);
        expect(progress[progress.length - 1]?.[2]).toBe(2);

        const controller = new AbortController();
        controller.abort();
        await expect(SessionManager.listAll(dir, undefined, controller.signal)).rejects.toThrow("aborted");
    });

    it("loads and migrates caller-supplied in-memory entries", () => {
        const root = tempRoot();
        const cwd = project(root, "project");
        const header = {
            type: "session",
            version: 1,
            id: "legacy",
            timestamp: "2025-01-01T00:00:00.000Z",
            cwd,
        };
        const legacy = {
            type: "message",
            timestamp: "2025-01-01T00:00:01.000Z",
            message: userMsg("legacy"),
        };
        const manager = SessionManager.inMemory(cwd, undefined, [header, legacy]);

        expect(manager.getHeader()).toMatchObject({version: 3, id: "legacy"});
        const entries = manager.getEntries();
        expect(entries).toHaveLength(1);
        expect(typeof entries[0].id).toBe("string");
        expect(entries[0].parentId).toBeNull();
        expect(manager.getLeafId()).toBe(entries[0].id);
        expect(manager.buildSessionContext().messages[0].content).toBe("legacy");
        expect(() => SessionManager.inMemory(cwd, {id: "bad id"})).toThrow("Session id must");
    });
});
