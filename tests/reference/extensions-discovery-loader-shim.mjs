// Replace the pinned loader module with one that asks the production Rust
// discovery/host path for each call. The original Vitest bodies and assertions
// run unchanged; only the module under test is substituted.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const rustTests = process.env.PI_EXTENSIONS_RUST_TESTS;

function normalizePath(value, cwd) {
    let canonical = cwd;
    try {
        canonical = fs.realpathSync(cwd);
    } catch {
        // The fixture directory exists for every suite case; keep the input
        // spelling if a platform cannot resolve it.
    }
    const replace = text => {
        if (canonical !== cwd && (text === canonical || text.startsWith(canonical + path.sep))) {
            return cwd + text.slice(canonical.length);
        }
        return text;
    };
    return replace(value);
}

function mapResult(raw, cwd) {
    const extensions = raw.extensions.map(extension => ({
        path: normalizePath(extension.path, cwd),
        commands: new Map(extension.commands.map(name => [name, { name }])),
        tools: new Map(extension.tools.map(name => [name, { name }])),
        handlers: new Map(extension.handlers.map(name => [name, []])),
        shortcuts: new Map(extension.shortcuts.map(key => [key, { key }])),
        flags: new Map(extension.flags.map(name => [name, { name }])),
        markdownTransformer: extension.markdownTransformer ? markdown => markdown : undefined,
        messageRenderers: new Map(extension.messageRenderers.map(type => [type, () => null])),
        entryRenderers: new Map(extension.entryRenderers.map(type => [type, () => null])),
    }));
    return {
        extensions,
        errors: raw.errors.map(error => ({ ...error, path: normalizePath(error.path, cwd) })),
        warnings: raw.warnings ?? [],
    };
}

function invoke(request) {
    if (!rustTests) throw Error("PI_EXTENSIONS_RUST_TESTS is required");
    if (process.env.PI_EXTENSIONS_TRACE) {
        fs.appendFileSync(process.env.PI_EXTENSIONS_TRACE, `${request.mode}\n`);
    }
    const directory = fs.mkdtempSync(path.join(os.tmpdir(), "pi-ext-adapter-"));
    const requestPath = path.join(directory, "request.json");
    const outputPath = path.join(directory, "output.json");
    fs.writeFileSync(requestPath, JSON.stringify({ ...request, output: outputPath }));
    try {
        const env = { ...process.env, PI_CODING_AGENT_DIR: request.agent, HOME: request.agent,
            PI_OFFLINE: "1", PI_EXTENSIONS_DISCOVERY_REQUEST: requestPath };
        delete env.NODE_TEST_CONTEXT;
        execFileSync(rustTests, ["--exact", "extensions::upstream_suite_adapter::run", "--nocapture"], {
            env, stdio: "pipe", encoding: "utf8", timeout: 60000,
        });
        return JSON.parse(fs.readFileSync(outputPath, "utf8"));
    } finally {
        fs.rmSync(directory, { recursive: true, force: true });
    }
}

export async function discoverAndLoadExtensions(configuredPaths, cwd, agentDir) {
    return mapResult(invoke({ mode: "discover", configured: configuredPaths, cwd,
        agent: agentDir ?? cwd }), cwd);
}

// `loadExtensions` skips all discovery roots; the Rust CLI reaches that state
// with --no-extensions plus explicit -e paths.
export async function loadExtensions(paths, cwd) {
    return mapResult(invoke({ mode: "load", configured: paths, cwd, agent: cwd }), cwd);
}
