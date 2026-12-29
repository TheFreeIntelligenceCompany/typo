#!/usr/bin/env python3
"""Differential fixture for the public DefaultPackageManager extension SDK.

Usage: python3 tests/reference/package-manager-sdk.py <official-pi> <rust-pi>

No live registry is used. npm and git are intercepted with local wrappers and a
loopback git daemon so progress, cache invalidation, update batching, report-only
update checks and captured-output closure can be compared between the official
Pi 1.0 executable and the Rust extension host.
"""
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


# The developer's own credentials and settings must not reach this script.
# `TYPO_AGENT_DIR` outranks `PI_CODING_AGENT_DIR` (`resources::agent_dir`) and `TYPO_OFFLINE` is
# honoured beside `PI_OFFLINE` (`resources::offline`), so both are dropped rather than pinned.
# Names are matched by shape, not listed: thirty key-shaped variables exist today. Tracked in #140.
def _inherited():
    return {k: v for k, v in os.environ.items()
            if not (k.endswith(("_API_KEY", "_AUTH_TOKEN", "_OAUTH_TOKEN", "_TOKEN",
                                "_CREDENTIALS", "_BASE_URL"))
                    or k.startswith(("AWS_", "GOOGLE_", "GCLOUD_", "VERTEX_", "AZURE_",
                                     "ANTHROPIC_", "OPENAI_", "CLAUDE_CODE_"))
                    or k in ("TYPO_AGENT_DIR", "TYPO_SESSION_DIR", "TYPO_OFFLINE"))}

PI, RUST = [str(Path(binary).resolve()) for binary in sys.argv[1:3]]

HERE = Path(__file__).resolve().parent

def load_cli_helpers():
    spec = importlib.util.spec_from_file_location("_pm_cli_helpers", HERE / "package-manager-cli.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module

PMCLI = load_cli_helpers()
write = PMCLI.write

NPM_WRAPPER = r'''#!/usr/bin/env node
const fs = require("fs");
const {spawn, spawnSync} = require("child_process");
const args = process.argv.slice(2);
const log = process.env.PM_LOG;
function write(record) {
  if (!log) return;
  fs.appendFileSync(log, JSON.stringify({tool: "npm", pid: process.pid, time: Date.now(), ...record}) + "\n");
}
function sleep(ms) {
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
}
if (args[0] === "root" && args[1] === "-g") {
  write({event: "invoke", args});
  process.stdout.write(String(process.env.PM_ROOT || "") + "\n");
  process.exit(0);
}
if (args[0] === "view") {
  write({event: "invoke", args});
  if (process.env.PM_CLOSURE === "1") {
    const code = 'setTimeout(()=>{const fs=require("fs");fs.appendFileSync(process.env.PM_LOG, JSON.stringify({tool:"npm",event:"closure",pid:process.pid,time:Date.now()})+"\\n");process.stdout.write(JSON.stringify("2.0.0"));},200);';
    const child = spawn(process.execPath, ["-e", code], {stdio: ["ignore", "inherit", "inherit"], env: process.env});
    child.unref();
    process.exit(0);
  }
  const raw = args[1] || "";
  let key = raw;
  if (key.startsWith("@")) {
    const slash = key.indexOf("/");
    const at = key.indexOf("@", slash < 0 ? 0 : slash);
    if (at > 0) key = key.slice(0, at);
  } else {
    const at = key.indexOf("@");
    if (at > 0) key = key.slice(0, at);
  }
  const views = JSON.parse(process.env.PM_VIEWS || "{}");
  if (Object.prototype.hasOwnProperty.call(views, key)) {
    process.stdout.write(JSON.stringify(views[key]));
    process.exit(0);
  }
  process.stderr.write("registry unavailable for " + key + "\n");
  process.exit(1);
}
if (args[0] === "install") {
  write({event: "install-start", args});
  if (process.env.PM_FAIL_INSTALL === "1") {
    process.stderr.write("simulated npm install failure\n");
    process.exit(2);
  }
  sleep(300);
  write({event: "install-end", args});
  process.exit(0);
}
write({event: "invoke", args});
process.exit(0);
'''

MISE_WRAPPER = r'''#!/usr/bin/env node
const fs = require("fs");
const args = process.argv.slice(2);
fs.appendFileSync(process.env.PM_LOG,
  JSON.stringify({tool: "mise", pid: process.pid, time: Date.now(), event: "invoke", args}) + "\n");
if (args.includes("node@20")) {
  process.stdout.write(String(process.env.PM_ROOT20 || "") + "\n");
  process.exit(0);
}
if (args.includes("node@22")) {
  process.stdout.write(String(process.env.PM_ROOT22 || "") + "\n");
  process.exit(0);
}
process.stderr.write("unexpected mise args " + args.join(" ") + "\n");
process.exit(1);
'''

GIT_WRAPPER = r'''#!/usr/bin/env node
const fs = require("fs");
const {spawnSync} = require("child_process");
const realGit = __REAL_GIT__;
const args = process.argv.slice(2);
const log = process.env.PM_LOG;
function write(record) {
  if (!log) return;
  fs.appendFileSync(log, JSON.stringify({tool: "git", pid: process.pid, time: Date.now(), ...record}) + "\n");
}
if (args[0] === "fetch") {
  write({event: "fetch-start", args});
  Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 250);
  const result = spawnSync(realGit, args, {stdio: "inherit", env: process.env});
  write({event: "fetch-end", args});
  process.exit(result.status === null ? 1 : result.status);
}
const result = spawnSync(realGit, args, {stdio: "inherit", env: process.env});
process.exit(result.status === null ? 1 : result.status);
'''

EXT = r'''
import * as fs from "node:fs";
import path from "node:path";
import { DefaultPackageManager } from "@earendil-works/pi-coding-agent";

const root = process.env.PM_FIXTURE_ROOT;
const cwd = path.join(root, "work");
const agentDir = path.join(root, "agent");
const npmCommand = process.env.PM_NPM;
const miseCommand = process.env.PM_MISE;

function record(key, data) {
  fs.appendFileSync(process.env.PI_FIXTURE_LOG, JSON.stringify({key, data}) + "\n");
}

function makeSettings(globalSettings = {}, projectSettings = {}, command = [npmCommand]) {
  let global = {packages: [], ...globalSettings};
  let project = {packages: [], ...projectSettings};
  let npm = [...command];
  return {
    getGlobalSettings: () => global,
    getProjectSettings: () => project,
    getNpmCommand: () => npm,
    setNpmCommand: (value) => { npm = [...value]; },
    setPackages: (packages) => { global = {...global, packages}; },
    setProjectPackages: (packages) => { project = {...project, packages}; },
    isProjectTrusted: () => true,
  };
}

function manager(settings) {
  return new DefaultPackageManager({cwd, agentDir, settingsManager: settings, builtinExtensions: []});
}

function readLog() {
  const file = process.env.PM_LOG;
  if (!fs.existsSync(file)) return [];
  return fs.readFileSync(file, "utf8").split("\n").filter(Boolean).map((line) => {
    try { return JSON.parse(line); } catch { return {malformed: line}; }
  });
}

function maxConcurrent(entries, startEvent, endEvent) {
  const points = [];
  for (const entry of entries) {
    if (entry.event === startEvent) points.push([entry.time, 1]);
    if (entry.event === endEvent) points.push([entry.time, -1]);
  }
  points.sort((left, right) => left[0] - right[0] || left[1] - right[1]);
  let active = 0;
  let max = 0;
  for (const [, delta] of points) {
    active += delta;
    max = Math.max(max, active);
  }
  return max;
}

function installArgs(entries) {
  return entries.filter((entry) => entry.event === "install-start").map((entry) => entry.args)
    .sort((left, right) => JSON.stringify(left).localeCompare(JSON.stringify(right)));
}

function viewSpecs(entries) {
  return entries.filter((entry) => entry.event === "invoke" && entry.args?.[0] === "view")
    .map((entry) => entry.args[1]).sort();
}

function safeAsync(operation) {
  return operation().then((value) => ({value})).catch((error) => ({error: error instanceof Error ? error.message : String(error)}));
}

function installedNpm(scope, name, version) {
  const base = scope === "project" ? path.join(cwd, ".pi", "npm") : path.join(agentDir, "npm");
  const dir = path.join(base, "node_modules", name);
  fs.mkdirSync(dir, {recursive: true});
  fs.writeFileSync(path.join(dir, "package.json"), JSON.stringify({name, version}));
}

function sourceSummary(updates) {
  return updates.map((entry) => ({source: entry.source, displayName: entry.displayName, type: entry.type, scope: entry.scope}));
}

export default function (pi) {
  pi.registerCommand("pm-sdk-check", {description: "DefaultPackageManager SDK fixture", handler: async () => {
    // 1. Local resolution must not emit install progress.
    const localExt = path.join(cwd, "local-ext.ts");
    fs.writeFileSync(localExt, "export default function() {}\n");
    {
      const events = [];
      const pm = manager(makeSettings());
      pm.setProgressCallback((event) => events.push(event));
      const result = await pm.resolveExtensionSources([localExt]);
      record("progressLocal", {
        eventCount: events.length,
        extensionCount: result.extensions.length,
        enabled: result.extensions.map((entry) => entry.enabled),
      });
    }

    // 2. npmCommand argv drives root lookup; changing argv invalidates the cache.
    {
      const settings = makeSettings({}, {}, [miseCommand, "exec", "node@20", "--", "npm"]);
      const pm = manager(settings);
      const first = pm.getInstalledPath("npm:@scope/pkg", "user");
      settings.setNpmCommand([miseCommand, "exec", "node@22", "--", "npm"]);
      const second = pm.getInstalledPath("npm:@scope/pkg", "user");
      record("npmRootCache", {
        first: first ?? null,
        second: second ?? null,
        calls: readLog().filter((entry) => entry.tool === "mise").map((entry) => entry.args),
      });
    }

    // 3. An install failure still emits start then error progress.
    {
      const events = [];
      const pm = manager(makeSettings());
      pm.setProgressCallback((event) => events.push(event));
      process.env.PM_FAIL_INSTALL = "1";
      const outcome = await safeAsync(() => pm.install("npm:nonexistent-package@1.0.0"));
      delete process.env.PM_FAIL_INSTALL;
      record("installProgress", {
        events: events.map((event) => ({type: event.type, action: event.action, source: event.source,
          message: event.message})),
        error: outcome.error ?? null,
      });
    }

    // 4. Batch npm updates per scope, run git updates in parallel, skip pinned/current packages.
    {
      for (const [name, scope] of [["user-old", "user"], ["user-current", "user"], ["user-unknown", "user"],
        ["project-old", "project"], ["project-current", "project"]]) {
        installedNpm(scope, name, "1.0.0");
      }
      const settings = makeSettings({
        packages: [
          "npm:user-old", "npm:user-current", "npm:user-unknown", "npm:user-pinned@1.0.0",
          "git:github.com/example/user-repo-a", "git:github.com/example/user-repo-b",
          "git:github.com/example/user-repo-pinned@v1",
        ],
      }, {
        packages: ["npm:project-old", "npm:project-current", "npm:project-missing",
          "git:github.com/example/project-repo-a"],
      });
      const events = [];
      const pm = manager(settings);
      pm.setProgressCallback((event) => events.push(event));
      const before = readLog().length;
      await pm.update();
      const entries = readLog().slice(before);
      const npmEntries = entries.filter((entry) => entry.tool === "npm");
      const gitEntries = entries.filter((entry) => entry.tool === "git");
      record("batchUpdate", {
        installs: installArgs(npmEntries),
        views: viewSpecs(npmEntries),
        parallelNpm: maxConcurrent(npmEntries, "install-start", "install-end") > 1,
        fetchCount: gitEntries.filter((entry) => entry.event === "fetch-start").length,
        parallelGit: maxConcurrent(gitEntries, "fetch-start", "fetch-end") > 1,
        progress: events.map((event) => `${event.type}:${event.action}`).sort(),
      });
    }

    // 5. Report-only update checks, installed-newer suppression and pinned skipping.
    {
      installedNpm("project", "report-a", "1.0.0");
      installedNpm("project", "report-current", "2.0.0");
      installedNpm("project", "report-newer", "3.0.0");
      installedNpm("project", "report-pinned", "1.0.0");
      const settings = makeSettings({}, {
        packages: ["npm:report-a", "npm:report-current", "npm:report-newer", "npm:report-pinned@1.0.0",
          "git:github.com/example/report-git@v1"],
      });
      const pm = manager(settings);
      const before = readLog().length;
      const updates = await pm.checkForAvailableUpdates();
      const entries = readLog().slice(before);
      record("availableUpdates", {updates: sourceSummary(updates), views: viewSpecs(entries)});
    }

    {
      installedNpm("project", "report-newer", "3.0.0");
      const settings = makeSettings({}, {packages: ["npm:report-newer"]});
      const pm = manager(settings);
      const updates = await pm.checkForAvailableUpdates();
      record("newerOnly", {updates: sourceSummary(updates)});
    }

    {
      installedNpm("project", "report-pinned", "1.0.0");
      const settings = makeSettings({}, {
        packages: ["npm:report-pinned@1.0.0", "git:github.com/example/report-git@v1"],
      });
      const pm = manager(settings);
      const before = readLog().length;
      const updates = await pm.checkForAvailableUpdates();
      const entries = readLog().slice(before);
      record("pinnedOnly", {updates: sourceSummary(updates), views: viewSpecs(entries),
        gitFetches: entries.filter((entry) => entry.event === "fetch-start").length});
    }

    // 6. Captured stdout must wait for "close"; a grandchild keeps the pipe open.
    {
      installedNpm("project", "closure", "1.0.0");
      const settings = makeSettings({}, {packages: ["npm:closure"]});
      const pm = manager(settings);
      process.env.PM_CLOSURE = "1";
      const before = readLog().length;
      const updates = await pm.checkForAvailableUpdates();
      delete process.env.PM_CLOSURE;
      const entries = readLog().slice(before);
      record("outputClosure", {
        updates: sourceSummary(updates),
        grandchild: entries.some((entry) => entry.event === "closure"),
      });
    }

    // 7. Public SDK resource edge cases: ignore files, filters, .agents ancestors.
    function writeResource(file, content) {
      fs.mkdirSync(path.dirname(file), {recursive: true});
      fs.writeFileSync(file, content);
    }

    function relativePath(value, base = root) {
      return path.relative(base, value).split(path.sep).join("/");
    }

    function resourceSummary(resolved, base = root) {
      const summary = {};
      for (const type of ["extensions", "skills", "prompts", "themes"]) {
        summary[type] = (resolved[type] ?? []).map((entry) => ({
          path: relativePath(entry.path, base),
          enabled: entry.enabled,
          scope: entry.metadata?.scope ?? null,
          source: entry.metadata?.source ?? null,
          baseDir: entry.metadata?.baseDir ? relativePath(entry.metadata.baseDir, base) : null,
        })).sort((left, right) => left.path.localeCompare(right.path));
      }
      return summary;
    }

    {
      const pkg = path.join(root, "sdk-ignore-pkg");
      writeResource(path.join(pkg, "extensions", "keep.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "skip.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", ".gitignore"), "skip.ts\n");
      writeResource(path.join(pkg, "extensions", "nested", "keep2.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "nested", ".ignore"), "keep2.ts\n");
      writeResource(path.join(pkg, "extensions", "nested", "keep3.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", ".fdignore"), "keep3.ts\n");
      writeResource(path.join(pkg, "skills", "keep-skill", "SKILL.md"), "---\nname: keep-skill\n---\n");
      writeResource(path.join(pkg, "skills", "skip-skill", "SKILL.md"), "---\nname: skip-skill\n---\n");
      writeResource(path.join(pkg, "skills", ".gitignore"), "skip-skill/\n");
      writeResource(path.join(pkg, "prompts", "keep.md"), "keep\n");
      writeResource(path.join(pkg, "prompts", "skip.md"), "skip\n");
      writeResource(path.join(pkg, "prompts", ".gitignore"), "skip.md\n");
      writeResource(path.join(pkg, "themes", "keep.json"), "{}\n");
      writeResource(path.join(pkg, "themes", "skip.json"), "{}\n");
      writeResource(path.join(pkg, "themes", ".gitignore"), "/skip.json\n");
      const resolved = await manager(makeSettings()).resolveExtensionSources([pkg]);
      record("sdkIgnoreFiles", resourceSummary(resolved));
    }

    {
      const pkg = path.join(root, "sdk-ignore-negation");
      writeResource(path.join(pkg, "extensions", "a.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "b.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "restore.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "#hash.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "!literal.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", ".gitignore"),
        "*.ts\n!restore.ts\n\\#hash.ts\n\\!literal.ts\n");
      const resolved = await manager(makeSettings()).resolveExtensionSources([pkg]);
      record("sdkIgnoreNegation", resourceSummary(resolved));
    }

    {
      const pkg = path.join(root, "sdk-ignore-anchor");
      writeResource(path.join(pkg, "prompts", "sub", "only.md"), "only\n");
      writeResource(path.join(pkg, "prompts", "sub", "deep", "only.md"), "deep\n");
      writeResource(path.join(pkg, "prompts", "sub", "keep.md"), "keep\n");
      writeResource(path.join(pkg, "prompts", "sub", ".gitignore"), "/only.md\n");
      const resolved = await manager(makeSettings()).resolveExtensionSources([pkg]);
      record("sdkIgnoreAnchor", resourceSummary(resolved));
    }

    {
      const pkg = path.join(root, "sdk-manifest-globs");
      const files = ["core/leaf.md", "core/omit.md", "extra/sub/deep.md",
        "extra/sub/skip.md", "other/unmatched.md", "core/.hidden/secret.md"];
      for (const name of files) writeResource(path.join(pkg, "prompts", name), name);
      writeResource(path.join(pkg, "package.json"), JSON.stringify({
        name: "sdk-manifest-globs",
        pi: {prompts: ["prompts/{core,extra}/**/*.md", "!**/@(omit|skip).md"]},
      }));
      const resolved = await manager(makeSettings()).resolveExtensionSources([pkg]);
      record("sdkManifestGlobs", resolved.prompts.map(entry => relativePath(entry.path, pkg)).sort());
    }

    {
      const pkg = path.join(root, "sdk-manifest-force");
      writeResource(path.join(pkg, "extensions", "one.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "two.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "three.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "skills", "skill-a", "SKILL.md"), "---\nname: skill-a\n---\n");
      writeResource(path.join(pkg, "skills", "skill-b", "SKILL.md"), "---\nname: skill-b\n---\n");
      writeResource(path.join(pkg, "skills", "skill-c", "SKILL.md"), "---\nname: skill-c\n---\n");
      writeResource(path.join(pkg, "package.json"), JSON.stringify({
        name: "sdk-manifest-force",
        pi: {
          extensions: ["extensions", "!**/two.ts", "+extensions/two.ts"],
          skills: ["skills", "!**/*", "+skills/skill-a", "+skills/skill-c"],
        },
      }));
      const resolved = await manager(makeSettings()).resolveExtensionSources([pkg]);
      record("sdkManifestForce", resourceSummary(resolved));
    }

    {
      const localAgent = path.join(root, "sdk-local-agent");
      writeResource(path.join(localAgent, "extensions", "keep.ts"), "export default function() {}\n");
      writeResource(path.join(localAgent, "extensions", "excluded.ts"), "export default function() {}\n");
      writeResource(path.join(localAgent, "extensions", "force-back.ts"), "export default function() {}\n");
      writeResource(path.join(localAgent, "prompts", "review.md"), "review\n");
      writeResource(path.join(localAgent, "prompts", "debug.md"), "debug\n");
      const settings = makeSettings({
        extensions: ["extensions", "!extensions/*.ts", "+./extensions/force-back.ts"],
        prompts: ["prompts", "!prompts/*.md", "+prompts/debug.md"],
      });
      const pm = new DefaultPackageManager({
        cwd: path.join(root, "sdk-local-work"), agentDir: localAgent, settingsManager: settings, builtinExtensions: [],
      });
      const resolved = await pm.resolve();
      record("sdkLocalForce", resourceSummary(resolved));
    }

    {
      const localAgent = path.join(root, "sdk-local-exclude-agent");
      writeResource(path.join(localAgent, "extensions", "alpha.ts"), "export default function() {}\n");
      writeResource(path.join(localAgent, "extensions", "beta.ts"), "export default function() {}\n");
      const settings = makeSettings({
        extensions: ["extensions", "+extensions/alpha.ts", "-extensions/alpha.ts"],
      });
      const pm = new DefaultPackageManager({
        cwd: path.join(root, "sdk-local-exclude-work"), agentDir: localAgent, settingsManager: settings,
        builtinExtensions: [],
      });
      const resolved = await pm.resolve();
      record("sdkLocalForceExclude", resourceSummary(resolved));
    }

    {
      const pkg = path.join(root, "sdk-delta-pkg");
      writeResource(path.join(pkg, "extensions", "foo.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "bar.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "skills", "foo", "SKILL.md"), "---\nname: foo\n---\n");
      const settings = makeSettings({
        packages: [{source: pkg, autoload: false, extensions: ["-extensions/foo.ts", "+extensions/bar.ts"]}],
      });
      const resolved = await manager(settings).resolve();
      record("sdkDeltaFilter", resourceSummary(resolved));
    }

    {
      const pkg = path.join(root, "sdk-package-filter-pkg");
      writeResource(path.join(pkg, "extensions", "alpha.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "beta.ts"), "export default function() {}\n");
      writeResource(path.join(pkg, "extensions", "gamma.ts"), "export default function() {}\n");
      const settings = makeSettings({
        packages: [{source: pkg, extensions: ["!**/*.ts", "+extensions/beta.ts", "-extensions/gamma.ts"]}],
      });
      const resolved = await manager(settings).resolve();
      record("sdkPackageFilter", resourceSummary(resolved));
    }

    {
      const repo = path.join(root, "sdk-monorepo");
      const app = path.join(repo, "packages", "app");
      writeResource(path.join(repo, ".git", "HEAD"), "ref: refs/heads/main\n");
      writeResource(path.join(repo, ".gitignore"), ".pi\n");
      writeResource(path.join(root, ".agents", "skills", "above-repo", "SKILL.md"), "---\nname: above\n---\n");
      writeResource(path.join(root, "home", ".agents", "skills", "home-skill", "SKILL.md"), "---\nname: home\n---\n");
      writeResource(path.join(repo, ".agents", "skills", "repo-root", "SKILL.md"), "---\nname: repo\n---\n");
      writeResource(path.join(repo, ".agents", "skills", "root-only.md"), "root markdown\n");
      writeResource(path.join(repo, ".agents", "skills", "nested", "child.md"), "nested markdown\n");
      writeResource(path.join(repo, ".agents", "skills", "with-skill", "SKILL.md"), "---\nname: nested\n---\n");
      writeResource(path.join(repo, ".agents", "skills", "with-skill", "other.md"), "other\n");
      writeResource(path.join(repo, "packages", ".agents", "skills", "package", "SKILL.md"), "---\nname: pkg\n---\n");
      writeResource(path.join(app, ".agents", "skills", "app", "SKILL.md"), "---\nname: app\n---\n");
      writeResource(path.join(app, ".pi", "skills", ".gitignore"), "ignored-pi/\n");
      writeResource(path.join(app, ".pi", "skills", "ignored-pi", "SKILL.md"), "---\nname: ignored\n---\n");
      writeResource(path.join(app, ".pi", "skills", "root-pi.md"), "root pi markdown\n");
      writeResource(path.join(app, ".pi", "skills", "nested", "child-pi.md"), "nested pi markdown\n");
      writeResource(path.join(app, ".pi", "skills", "pi-skill", "SKILL.md"), "---\nname: pi\n---\n");
      const settings = makeSettings();
      const pm = new DefaultPackageManager({cwd: app, agentDir, settingsManager: settings, builtinExtensions: []});
      const resolved = await pm.resolve();
      record("sdkAgentsAncestors", resourceSummary(resolved));
    }

    record("done", {ok: true});
  }});
}
'''

REPOS = ["user-repo-a", "user-repo-b", "user-repo-pinned", "project-repo-a"]

def stage(f, git):
    (f.root / "home").mkdir()
    (f.root / "work" / "node20" / "lib" / "node_modules" / "@scope" / "pkg").mkdir(parents=True)
    (f.root / "work" / "node22" / "lib" / "node_modules").mkdir(parents=True)
    write(f.bin / "npm", NPM_WRAPPER)
    write(f.bin / "mise", MISE_WRAPPER)
    real_git = shutil.which("git")
    write(f.bin / "git", GIT_WRAPPER.replace("__REAL_GIT__", json.dumps(real_git)))
    (f.bin / "npm").chmod(0o755)
    (f.bin / "mise").chmod(0o755)
    (f.bin / "git").chmod(0o755)

    bares = {}
    for name in REPOS:
        tags = ["v1"] if name.endswith("pinned") else None
        bares[name] = git.add_repo("owner/" + name, [{"README.md": "one"}], tags=tags)
    base = git.start()

    targets = {
        "user-repo-a": f.agent / "git" / "github.com" / "example" / "user-repo-a",
        "user-repo-b": f.agent / "git" / "github.com" / "example" / "user-repo-b",
        "user-repo-pinned": f.agent / "git" / "github.com" / "example" / "user-repo-pinned",
        "project-repo-a": f.work / ".pi" / "git" / "github.com" / "example" / "project-repo-a",
    }
    env = dict(_inherited(), GIT_TERMINAL_PROMPT="0")
    for name, target in targets.items():
        target.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["git", "clone", "-q", f"{base}/owner/{name}.git", str(target)],
                       check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, env=env)

    # Move the remotes ahead so an actual fetch/reset is required.
    for name, bare in bares.items():
        work = git.root / ("work-owner/" + name)
        (work / "second.txt").write_text("two\n")
        subprocess.run(["git", "-C", str(work), "add", "."], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(["git", "-C", str(work), "commit", "-qm", "second"], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        subprocess.run(["git", "-C", str(work), "push", "-q", str(bare), "main"], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

    views = {
        "user-old": "2.0.0", "user-current": "1.0.0",
        "project-old": "2.0.0", "project-current": "1.0.0", "project-missing": "2.0.0",
        "report-a": "2.0.0", "report-current": "2.0.0", "report-newer": "2.0.0",
    }
    env_extra = dict(
        HOME=str(f.root / "home"),
        PI_FIXTURE_LOG=f.root / "fixture.log",
        PM_FIXTURE_ROOT=f.root,
        PM_LOG=f.root / "pm.log",
        PM_VIEWS=json.dumps(views),
        PM_ROOT20=f.root / "work" / "node20" / "lib" / "node_modules",
        PM_ROOT22=f.root / "work" / "node22" / "lib" / "node_modules",
        PM_NPM=f.bin / "npm",
        PM_MISE=f.bin / "mise",
        PI_SKIP_VERSION_CHECK="1",
    )
    return env_extra

def normalize(value, root):
    if isinstance(value, dict):
        return {key: normalize(item, root) for key, item in value.items()}
    if isinstance(value, list):
        return [normalize(item, root) for item in value]
    if isinstance(value, str):
        return value.replace(str(root), "<ROOT>")
    return value

def validate(records):
    checks = {}
    progress = records.get("progressLocal", {})
    checks["local progress is silent"] = progress.get("eventCount") == 0
    checks["local extension resolves"] = progress.get("extensionCount") == 1 and progress.get("enabled") == [True]

    cache = records.get("npmRootCache", {})
    checks["root lookup uses first npmCommand argv"] = (
        isinstance(cache.get("first"), str) and cache["first"].endswith("node20/lib/node_modules/@scope/pkg"))
    checks["root cache invalidated"] = cache.get("second") is None
    checks["root lookup argv exact"] = cache.get("calls") == [
        ["exec", "node@20", "--", "npm", "root", "-g"],
        ["exec", "node@22", "--", "npm", "root", "-g"],
    ]

    install = records.get("installProgress", {})
    types = [event.get("type") for event in install.get("events", [])]
    checks["install emits start then error"] = types == ["start", "error"]
    checks["install error surfaces"] = "failed with code 2" in (install.get("error") or "")

    batch = records.get("batchUpdate", {})
    installs = batch.get("installs") or []
    checks["two npm batch installs"] = len(installs) == 2
    checks["user batch args"] = any(
        args[:3] == ["install", "user-old@latest", "user-unknown@latest"] and
        "--prefix" in args and args[args.index("--prefix") + 1].endswith("agent/npm") and
        "--legacy-peer-deps" in args for args in installs)
    checks["project batch args"] = any(
        args[:3] == ["install", "project-old@latest", "project-missing@latest"] and
        "--prefix" in args and args[args.index("--prefix") + 1].endswith("work/.pi/npm") and
        "--legacy-peer-deps" in args for args in installs)
    views = batch.get("views") or []
    checks["five update lookups"] = views == ["project-current", "project-old", "user-current", "user-old", "user-unknown"]
    checks["pinned and current npm skipped"] = "user-pinned" not in views and "user-pinned@1.0.0" not in views
    checks["npm updates overlap"] = batch.get("parallelNpm") is True
    checks["four git updates"] = batch.get("fetchCount") == 4
    checks["git updates overlap"] = batch.get("parallelGit") is True

    updates = records.get("availableUpdates", {})
    checks["reports only outdated unpinned npm"] = updates.get("updates") == [
        {"source": "npm:report-a", "displayName": "report-a", "type": "npm", "scope": "project"}]
    checks["report-only update checks"] = sorted(updates.get("views") or []) == [
        "report-a", "report-current", "report-newer"]

    newer = records.get("newerOnly", {})
    checks["installed newer is not an update"] = newer.get("updates") == []
    pinned = records.get("pinnedOnly", {})
    checks["pinned updates skipped"] = pinned.get("updates") == [] and pinned.get("views") == [] and \
        pinned.get("gitFetches") == 0

    closure = records.get("outputClosure", {})
    checks["closure waits for stream close"] = closure.get("updates") == [
        {"source": "npm:closure", "displayName": "closure", "type": "npm", "scope": "project"}]
    checks["closure grandchild completed"] = closure.get("grandchild") is True
    checks["manifest braces, zero-depth globstar, extglob exclusion and dot paths"] = (
        records.get("sdkManifestGlobs") == ["prompts/core/leaf.md", "prompts/extra/sub/deep.md"]
    )
    def rows(key, resource_type):
        return (records.get(key) or {}).get(resource_type) or []

    def paths(key, resource_type):
        return [row.get("path") for row in rows(key, resource_type)]

    def enabled(key, resource_type):
        return {row.get("path"): row.get("enabled") for row in rows(key, resource_type)}

    ignore_files = records.get("sdkIgnoreFiles", {})
    checks["ignore .gitignore/.ignore/.fdignore extensions"] = paths("sdkIgnoreFiles", "extensions") == [
        "sdk-ignore-pkg/extensions/keep.ts"]
    checks["ignore skills"] = paths("sdkIgnoreFiles", "skills") == [
        "sdk-ignore-pkg/skills/keep-skill/SKILL.md"]
    checks["ignore prompts"] = paths("sdkIgnoreFiles", "prompts") == ["sdk-ignore-pkg/prompts/keep.md"]
    checks["ignore themes"] = paths("sdkIgnoreFiles", "themes") == ["sdk-ignore-pkg/themes/keep.json"]
    checks["ignore negation and escapes"] = paths("sdkIgnoreNegation", "extensions") == [
        "sdk-ignore-negation/extensions/restore.ts"]
    checks["ignore nested root anchor"] = sorted(paths("sdkIgnoreAnchor", "prompts")) == [
        "sdk-ignore-anchor/prompts/sub/deep/only.md",
        "sdk-ignore-anchor/prompts/sub/keep.md",
    ]

    force = enabled("sdkManifestForce", "extensions")
    checks["manifest force-include after exclusion"] = force == {
        "sdk-manifest-force/extensions/one.ts": True,
        "sdk-manifest-force/extensions/three.ts": True,
        "sdk-manifest-force/extensions/two.ts": True,
    }
    checks["manifest skill force-include via SKILL.md parent"] = paths("sdkManifestForce", "skills") == [
        "sdk-manifest-force/skills/skill-a/SKILL.md",
        "sdk-manifest-force/skills/skill-c/SKILL.md",
    ]

    local = enabled("sdkLocalForce", "extensions")
    checks["local force-include with leading ./"] = local == {
        "sdk-local-agent/extensions/excluded.ts": False,
        "sdk-local-agent/extensions/force-back.ts": True,
        "sdk-local-agent/extensions/keep.ts": False,
    }
    checks["local prompt force-include"] = enabled("sdkLocalForce", "prompts") == {
        "sdk-local-agent/prompts/debug.md": True,
        "sdk-local-agent/prompts/review.md": False,
    }
    checks["local force-exclude exact"] = enabled("sdkLocalForceExclude", "extensions") == {
        "sdk-local-exclude-agent/extensions/alpha.ts": False,
        "sdk-local-exclude-agent/extensions/beta.ts": True,
    }

    delta = enabled("sdkDeltaFilter", "extensions")
    checks["autoload-disabled delta filter"] = delta == {
        "sdk-delta-pkg/extensions/foo.ts": False,
        "sdk-delta-pkg/extensions/bar.ts": True,
    }
    checks["autoload-disabled delta does not imply skills"] = paths("sdkDeltaFilter", "skills") == []

    package_filter = enabled("sdkPackageFilter", "extensions")
    checks["package filter force-include/exclude"] = package_filter == {
        "sdk-package-filter-pkg/extensions/alpha.ts": False,
        "sdk-package-filter-pkg/extensions/beta.ts": True,
        "sdk-package-filter-pkg/extensions/gamma.ts": False,
    }

    ancestor = enabled("sdkAgentsAncestors", "skills")
    expected_ancestor = {
        "home/.agents/skills/home-skill/SKILL.md",
        "sdk-monorepo/.agents/skills/nested/child.md",
        "sdk-monorepo/.agents/skills/repo-root/SKILL.md",
        "sdk-monorepo/.agents/skills/with-skill/SKILL.md",
        "sdk-monorepo/packages/.agents/skills/package/SKILL.md",
        "sdk-monorepo/packages/app/.agents/skills/app/SKILL.md",
        "sdk-monorepo/packages/app/.pi/skills/pi-skill/SKILL.md",
        "sdk-monorepo/packages/app/.pi/skills/root-pi.md",
    }
    checks["agents ancestor discovery stops at git root"] = set(ancestor) == expected_ancestor
    checks["agents ancestor skills enabled"] = all(ancestor.values()) if ancestor else False
    scopes = {row.get("path"): row.get("scope") for row in rows("sdkAgentsAncestors", "skills")}
    checks["agents ancestor scopes"] = scopes.get("home/.agents/skills/home-skill/SKILL.md") == "user" and all(
        scope == "project" for path, scope in scopes.items() if path in expected_ancestor and not path.startswith("home/"))
    base_dirs = {row.get("path"): row.get("baseDir") for row in rows("sdkAgentsAncestors", "skills")}
    checks["agents ancestor baseDirs"] = base_dirs.get("sdk-monorepo/.agents/skills/repo-root/SKILL.md") == \
        "sdk-monorepo/.agents" and base_dirs.get("sdk-monorepo/packages/.agents/skills/package/SKILL.md") == \
        "sdk-monorepo/packages/.agents" and base_dirs.get("sdk-monorepo/packages/app/.pi/skills/root-pi.md") == \
        "sdk-monorepo/packages/app/.pi"

    return checks

def scenario(binary):
    f = PMCLI.Fixture(prefix="pmsdk-")
    git = PMCLI.GitDaemon()
    try:
        env_extra = stage(f, git)
        extension = f.root / "pm-sdk.ts"
        extension.write_text(EXT)
        args = ["--mode", "rpc", "--no-session", "-e", str(extension)]
        log = f.root / "fixture.log"
        env = f.env(**env_extra)
        proc = subprocess.Popen([str(binary), *args], cwd=f.work, env=env, text=True,
                                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        proc.stdin.write('{"type":"get_commands","id":"c1"}\n')
        proc.stdin.write('{"type":"prompt","id":"p1","message":"/pm-sdk-check"}\n')
        proc.stdin.flush()
        deadline = time.time() + 180
        while time.time() < deadline:
            if log.exists() and '"key":"done"' in log.read_text():
                break
            if proc.poll() is not None:
                break
            time.sleep(0.05)
        try:
            proc.stdin.close()
        except Exception:
            pass
        try:
            proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        stdout = proc.stdout.read() if proc.stdout else ""
        stderr_text = proc.stderr.read() if proc.stderr else ""
        p = type("Result", (), {"returncode": proc.returncode, "stdout": stdout, "stderr": stderr_text})()
        records = {}
        if log.exists():
            for line in log.read_text().splitlines():
                if not line.strip():
                    continue
                item = json.loads(line)
                records[item["key"]] = item["data"]
        records = normalize(records, f.root)
        rpc = {"code": p.returncode, "hasCommand": "pm-sdk-check" in p.stdout,
               "done": records.get("done") == {"ok": True},
               "stderr": p.stderr[-800:] if p.returncode != 0 or "done" not in records else ""}
        if records.get("done") != {"ok": True}:
            print("DEBUG " + str(binary) + " stdout:")
            print(p.stdout[-4000:])
            print("DEBUG stderr:")
            print(p.stderr[-4000:])
            print("DEBUG records:", json.dumps(records, indent=2)[:4000])
        return {"records": records, "rpc": rpc, "checks": validate(records)}
    finally:
        git.stop()
        shutil.rmtree(f.root, ignore_errors=True)

def main():
    results = {"pi": scenario(PI), "rust": scenario(RUST)}
    failed = False
    for label in ("pi", "rust"):
        rpc = results[label]["rpc"]
        if rpc["code"] != 0 or not rpc["done"] or not rpc["hasCommand"]:
            print("FAIL", label, "SDK fixture did not finish", rpc)
            failed = True
        for scenario_name in sys.argv[3:]:
            if scenario_name not in results[label]["records"]:
                print("FAIL", label, "missing SDK scenario", scenario_name)
                failed = True
        for name, ok in results[label]["checks"].items():
            print(("PASS " if ok else "FAIL ") + label + " " + name)
            failed = failed or not ok
    pi_records = results["pi"]["records"]
    rust_records = results["rust"]["records"]
    for key in sorted(set(pi_records) | set(rust_records)):
        if pi_records.get(key) != rust_records.get(key):
            failed = True
            print("DIFF " + key)
            print("  PI  :", json.dumps(pi_records.get(key), indent=2, sort_keys=True)[:5000])
            print("  RUST:", json.dumps(rust_records.get(key), indent=2, sort_keys=True)[:5000])
    for label in ("pi", "rust"):
        print(label + " rpc:", json.dumps(results[label]["rpc"], sort_keys=True))
    print("RESULT:", "FAIL" if failed else "PASS", json.dumps(
        {label: {"passed": sum(results[label]["checks"].values()), "total": len(results[label]["checks"])}
         for label in ("pi", "rust")}, sort_keys=True))
    return 1 if failed else 0

if __name__ == "__main__":
    sys.exit(main())
