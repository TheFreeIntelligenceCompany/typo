// Replace the pinned loader module with one that asks the production Rust
// discovery/host path for each call. The original Vitest bodies and assertions
// run unchanged; only the module under test is substituted.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";

const rustTests = process.env.PI_EXTENSIONS_RUST_TESTS;

function registrationMap(names) {
    return new Map(names.map(name => [name, undefined]));
}

function mapResult(raw) {
    const extensions = raw.extensions.map(extension => ({
        ...extension,
        commands: registrationMap(extension.commands),
        tools: registrationMap(extension.tools),
        handlers: registrationMap(extension.handlers),
        shortcuts: registrationMap(extension.shortcuts),
        flags: registrationMap(extension.flags),
        markdownTransformer: extension.markdownTransformer || undefined,
        messageRenderers: registrationMap(extension.messageRenderers),
        entryRenderers: registrationMap(extension.entryRenderers),
    }));
    return { ...raw, extensions };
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
        const child = spawnSync(rustTests, ["--ignored", "--exact", "extensions::upstream_suite_adapter::run", "--nocapture"], {
            env, stdio: "pipe", encoding: "utf8", timeout: 60000,
        });
        if (child.error) throw child.error;
        if (child.status !== 0) throw Error(child.stderr || child.stdout);
        const result = JSON.parse(fs.readFileSync(outputPath, "utf8"));
        result.warnings = child.stderr.split(/\r?\n/).filter(Boolean);
        return result;
    } finally {
        fs.rmSync(directory, { recursive: true, force: true });
    }
}

export async function discoverAndLoadExtensions(configuredPaths, cwd, agentDir) {
    return mapResult(invoke({ mode: "discover", configured: configuredPaths, cwd,
        agent: agentDir ?? cwd }));
}

// `loadExtensions` skips all discovery roots; the Rust CLI reaches that state
// with --no-extensions plus explicit -e paths.
export async function loadExtensions(paths, cwd) {
    return mapResult(invoke({ mode: "load", configured: paths, cwd, agent: cwd }));
}
