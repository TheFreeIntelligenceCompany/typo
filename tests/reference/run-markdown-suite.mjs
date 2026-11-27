// Run the pinned Markdown suite twice and replay every original assertion on
// the production Rust renderer.
//
// Phase 1 runs packages/tui/test/markdown.test.ts with the real Pi `Markdown`
// component and records each render request. The requests are answered once by
// the batched Rust adapter (src/interactive/markdown/upstream.rs). Phase 2 runs
// the same unmodified suite with `Markdown` replaced by a facade whose render
// returns Rust rows. Callback/cache cases deliberately use the real component
// and are reported as TypeScript-only instead of pretending Rust implements a
// render cache it does not have.
import { AsyncLocalStorage } from "node:async_hooks";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import { registerHooks } from "node:module";
import os from "node:os";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const script = fileURLToPath(import.meta.url);
const reporter = fileURLToPath(new URL("./markdown-reporter.mjs", import.meta.url));
const STATE_KEY = "pi-port.markdown-suite";
const SPECIFIER = "../src/components/markdown.ts";
const ADAPTER = "interactive::markdown::upstream::upstream_suite_adapter";
const EVIDENCE = "src/interactive/markdown/upstream.rs::upstream_suite_adapter";

function install(config) {
    const cases = new AsyncLocalStorage();
    const calls = [];
    const counts = new Map();
    const callbacks = new Set();
    const registrations = [];
    const suiteUrl = pathToFileURL(config.suite).href;
    const table = new Map();
    const missing = new Map();
    if (config.phase === "rust") {
        const inputs = JSON.parse(fs.readFileSync(config.inputs, "utf8"));
        const outputs = JSON.parse(fs.readFileSync(config.outputs, "utf8"));
        assert.equal(outputs.length, inputs.length, "Rust adapter must answer every call");
        inputs.forEach(({ op, args }, i) => {
            const key = JSON.stringify([op, args]);
            if (table.has(key)) assert.deepEqual(table.get(key), outputs[i], "adapter must be deterministic");
            table.set(key, outputs[i]);
        });
    }
    globalThis[Symbol.for(STATE_KEY)] = {
        phase: config.phase,
        test(fn) {
            return function (name, ...args) {
                const body = args.at(-1);
                if (typeof body !== "function") return fn(name, ...args);
                const frame = new Error().stack?.split("\n").find(line => line.includes(suiteUrl + ":"));
                const line = frame?.slice(frame.lastIndexOf(suiteUrl) + suiteUrl.length + 1).match(/^(\d+):/);
                return fn(name, ...args.slice(0, -1), function (ctx) {
                    assert.ok(!counts.has(ctx.fullName), "test names must be unique within a suite");
                    counts.set(ctx.fullName, 0);
                    registrations.push({
                        title: ctx.name,
                        fullName: ctx.fullName,
                        line: line ? Number(line[1]) : null,
                    });
                    return cases.run(ctx.fullName, () => body.call(this, ctx));
                });
            };
        },
        callback() {
            const title = cases.getStore();
            assert.ok(title, "callback construction outside a test case");
            callbacks.add(title);
        },
        call(op, args, implementation) {
            const title = cases.getStore();
            assert.ok(title, "adapter calls outside test cases require a separate fixture");
            assert.deepEqual(JSON.parse(JSON.stringify(args)), args, "adapter requires JSON-safe inputs");
            counts.set(title, counts.get(title) + 1);
            const key = JSON.stringify([op, args]);
            if (config.phase === "rust") {
                if (!table.has(key)) {
                    missing.set(key, { title, op, args: structuredClone(args) });
                    throw Error("additional adapter input needed for " + op);
                }
                return structuredClone(table.get(key));
            }
            const capturedArgs = structuredClone(args);
            const result = implementation();
            assert.deepEqual(JSON.parse(JSON.stringify(result)), result, "adapter requires synchronous JSON-safe outputs");
            calls.push({ title, op, args: capturedArgs });
            return result;
        },
    };
    const packageRoot = path.dirname(path.dirname(config.suite));
    const realUrl = pathToFileURL(path.join(packageRoot, "src/components/markdown.ts")).href;
    const terminalImageUrl = pathToFileURL(path.join(packageRoot, "src/terminal-image.ts")).href;
    registerHooks({
        resolve(specifier, context, next) {
            if (context.parentURL === suiteUrl) {
                if (specifier === SPECIFIER) return { url: "pi-markdown:target", shortCircuit: true };
                if (specifier === "node:test") return { url: "pi-markdown:test", shortCircuit: true };
            }
            return next(specifier, context);
        },
        load(url, context, next) {
            const binding = `const state = globalThis[Symbol.for(${JSON.stringify(STATE_KEY)})];\n`;
            if (url === "pi-markdown:test") {
                return { shortCircuit: true, format: "module", source: binding +
                    'import * as nt from "node:test"; export * from "node:test";\n' +
                    'export const it = state.test(nt.it), test = state.test(nt.test); export default test;' };
            }
            if (url === "pi-markdown:target") {
                const themes = {
                    Heading: "heading",
                    Link: "link",
                    LinkUrl: "linkUrl",
                    Code: "code",
                    CodeBlock: "codeBlock",
                    CodeBlockBorder: "codeBlockBorder",
                    Quote: "quote",
                    QuoteBorder: "quoteBorder",
                    Hr: "hr",
                    ListBullet: "listBullet",
                };
                const source = binding +
                    (config.phase === "pi" ? `import { Markdown as RealMarkdown } from ${JSON.stringify(realUrl)};\n` : "") +
                    `import { getCapabilities } from ${JSON.stringify(terminalImageUrl)};\n` +
                    `const THEMES = ${JSON.stringify(themes)};\n` +
                    `function prefix(fn) {\n` +
                    `  if (typeof fn !== "function") return "";\n` +
                    `  const probe = "\\u0001";\n` +
                    `  const value = fn(probe);\n` +
                    `  const at = value.indexOf(probe);\n` +
                    `  return at < 0 ? value : value.slice(0, at);\n` +
                    `}\n` +
                    `function encode(instance, width) {\n` +
                    `  const theme = instance.theme ?? {};\n` +
                    `  const colors = {};\n` +
                    `  for (const [rust, js] of Object.entries(THEMES)) colors[rust] = prefix(theme[js]);\n` +
                    `  let defaultStyle = null;\n` +
                    `  if (instance.defaultTextStyle) {\n` +
                    `    defaultStyle = {\n` +
                    `      color: prefix(instance.defaultTextStyle.color),\n` +
                    `      italic: instance.defaultTextStyle.italic === true,\n` +
                    `    };\n` +
                    `  }\n` +
                    `  const options = instance.options ?? {};\n` +
                    `  return {\n` +
                    `    source: instance.text,\n` +
                    `    width,\n` +
                    `    paddingX: instance.paddingX,\n` +
                    `    paddingY: instance.paddingY,\n` +
                    `    hyperlinks: getCapabilities().hyperlinks === true,\n` +
                    `    options: {\n` +
                    `      preserveOrderedListMarkers: options.preserveOrderedListMarkers === true,\n` +
                    `      preserveBackslashEscapes: options.preserveBackslashEscapes === true,\n` +
                    `      renderLatex: options.renderLatex !== false,\n` +
                    `    },\n` +
                    `    theme: colors,\n` +
                    `    defaultStyle,\n` +
                    `  };\n` +
                    `}\n` +
                    `class Markdown {\n` +
                    `  constructor(text, paddingX = 0, paddingY = 0, theme, defaultTextStyle, options = {}) {\n` +
                    `    this.text = text;\n` +
                    `    this.paddingX = paddingX;\n` +
                    `    this.paddingY = paddingY;\n` +
                    `    this.theme = theme;\n` +
                    `    this.defaultTextStyle = defaultTextStyle;\n` +
                    `    this.options = options;\n` +
                    `    this.delegated = typeof options?.transform === "function";\n` +
                    `    if (state.phase === "pi") this.real = new RealMarkdown(text, paddingX, paddingY, theme, defaultTextStyle, options);\n` +
                    `    if (this.delegated) state.callback();\n` +
                    `  }\n` +
                    `  setText(text) { this.text = text; this.real?.setText(text); }\n` +
                    `  invalidate() { this.real?.invalidate(); }\n` +
                    `  render(width) {\n` +
                    `    if (this.delegated && this.real) return this.real.render(width);\n` +
                    `    return state.call("render", encode(this, width), () => this.real.render(width));\n` +
                    `  }\n` +
                    `}\n` +
                    `export { Markdown };\n`;
                return { shortCircuit: true, format: "module", source };
            }
            return next(url, context);
        },
    });
    process.on("exit", () => {
        if (config.phase === "pi") fs.writeFileSync(config.inputs, JSON.stringify(calls));
        else fs.writeFileSync(config.missing, JSON.stringify([...missing.values()]));
        fs.writeFileSync(config.caseFile, JSON.stringify({
            counts: [...counts],
            callbacks: [...callbacks],
            registrations,
        }));
    });
}

function execute(command, args, env, label, collectFailure = false) {
    const result = spawnSync(command, args, { env, encoding: "utf8", maxBuffer: 128 * 1024 * 1024 });
    if (result.error) throw result.error;
    if (result.status !== 0 && !collectFailure) {
        throw Error(`${label} failed (${result.status})\n${result.stdout}\n${result.stderr}`);
    }
    return result;
}

function readEvents(file) {
    if (!fs.existsSync(file)) return [];
    return fs.readFileSync(file, "utf8").split("\n").filter(Boolean).map(line => JSON.parse(line));
}

function main(argv) {
    let suite = null;
    let upstream = null;
    let rustTests = null;
    let resultPath = null;
    for (let i = 0; i < argv.length; i++) {
        if (argv[i] === "--suite") suite = argv[++i];
        else if (argv[i] === "--upstream") upstream = argv[++i];
        else if (argv[i] === "--rust-tests") rustTests = argv[++i];
        else if (argv[i] === "--result") resultPath = argv[++i];
        else throw Error(`unknown argument ${argv[i]}`);
    }
    if (!suite || !upstream || !rustTests || !resultPath) {
        throw Error("Usage: node run-markdown-suite.mjs --suite FILE --upstream DIR --rust-tests BIN --result FILE");
    }
    const started = performance.now();
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "pi-markdown-suite-"));
    try {
        const env = { ...process.env };
        // A node:test invocation must emit its own reporter events even when nested.
        delete env.NODE_TEST_CONTEXT;
        Object.assign(env, {
            PI_HYPERLINKS: "0",
            PI_TRUE_COLOR: "1",
            TERM: "xterm-256color",
            FORCE_COLOR: "3",
        });
        delete env.NO_COLOR;
        const config = {
            suite: fs.realpathSync(suite),
            specifier: SPECIFIER,
            inputs: path.join(root, "inputs.json"),
            outputs: path.join(root, "outputs.json"),
            missing: path.join(root, "missing.json"),
            caseFile: path.join(root, "cases.json"),
        };
        const times = { pi: 0, adapter: 0, rust: 0 };
        const runPhase = phase => {
            const events = path.join(root, `${phase}.events.jsonl`);
            fs.rmSync(events, { force: true });
            fs.rmSync(config.caseFile, { force: true });
            const began = performance.now();
            const result = execute(process.execPath,
                ["--import", script, "--test", `--test-reporter=${reporter}`, config.suite],
                { ...env, PI_MARKDOWN_CONFIG: JSON.stringify({ ...config, phase }), PI_MARKDOWN_EVENTS: events },
                `Markdown ${phase} pass`, true);
            times[phase] += Math.round(performance.now() - began);
            const caseFile = fs.existsSync(config.caseFile)
                ? JSON.parse(fs.readFileSync(config.caseFile, "utf8")) : null;
            return {
                status: result.status,
                stdout: result.stdout,
                stderr: result.stderr,
                events: readEvents(events),
                cases: caseFile,
            };
        };
        const pi = runPhase("pi");
        if (!pi.cases) throw Error("Pi pass did not record case metadata\n" + pi.stdout + pi.stderr);
        const piFailures = pi.events.filter(event => event.kind === "test" && event.type === "test:fail");
        if (pi.status !== 0 || piFailures.length) {
            throw Error("upstream Pi suite failed; cannot establish a baseline\n" + pi.stdout + pi.stderr);
        }
        for (let round = 1; ; round++) {
            const began = performance.now();
            fs.rmSync(config.outputs, { force: true });
            execute(rustTests, ["--ignored", "--exact", ADAPTER], {
                ...env,
                PI_UPSTREAM_INPUTS: config.inputs,
                PI_UPSTREAM_OUTPUTS: config.outputs,
            }, "Rust adapter");
            times.adapter += Math.round(performance.now() - began);
            fs.rmSync(config.missing, { force: true });
            const rust = runPhase("rust");
            if (!rust.cases) throw Error("Rust pass did not record case metadata\n" + rust.stdout + rust.stderr);
            const missing = fs.existsSync(config.missing)
                ? JSON.parse(fs.readFileSync(config.missing, "utf8")) : [];
            if (!missing.length) {
                const registrations = pi.cases.registrations;
                const replayTitles = rust.cases.registrations.map(item => item.title).sort();
                assert.deepEqual(replayTitles, registrations.map(item => item.title).sort(),
                    "Rust replay must register every upstream case\n" + rust.stdout + rust.stderr);
                const titles = new Set(registrations.map(item => item.title));
                const piTestEvents = pi.events.filter(event => event.kind === "test" && titles.has(event.name));
                const rustTestEvents = rust.events.filter(event => event.kind === "test" && titles.has(event.name));
                assert.equal(piTestEvents.length, registrations.length, "Pi pass must report every case");
                assert.equal(rustTestEvents.length, registrations.length, "Rust pass must report every case");
                const byTitle = new Map(registrations.map(item => [item.title, item]));
                const fullNameToTitle = new Map(registrations.map(item => [item.fullName, item.title]));
                const callbacks = new Set([...pi.cases.callbacks, ...rust.cases.callbacks]
                    .map(fullName => fullNameToTitle.get(fullName)).filter(Boolean));
                const piEvents = new Map();
                for (const event of pi.events) {
                    if (event.kind === "test") piEvents.set(event.name, event);
                }
                const rustEvents = new Map();
                for (const event of rust.events) {
                    if (event.kind === "test") rustEvents.set(event.name, event);
                }
                const counts = new Map(rust.cases.counts);
                const cases = registrations.map(item => {
                    const piEvent = piEvents.get(item.title);
                    const rustEvent = rustEvents.get(item.title);
                    const callback = callbacks.has(item.title);
                    const calls = counts.get(item.fullName) ?? 0;
                    let status;
                    let reason = null;
                    if (!piEvent || piEvent.skipped || piEvent.type !== "test:pass") {
                        status = "blocked";
                        reason = "upstream Pi assertion did not pass";
                    } else if (rustEvent?.skipped) {
                        status = "blocked";
                        reason = "Rust replay skipped this case";
                    } else if (!rustEvent || rustEvent.type !== "test:pass") {
                        status = "divergent";
                        const error = rustEvent?.error;
                        reason = error
                            ? [error.message, error.operator ? `operator: ${error.operator}` : "",
                                error.actual !== undefined ? `actual: ${JSON.stringify(error.actual)}` : "",
                                error.expected !== undefined ? `expected: ${JSON.stringify(error.expected)}` : ""]
                                .filter(Boolean).join("\n")
                            : "Rust replay did not report a result for this case";
                    } else if (callback) {
                        status = "blocked";
                        reason = "The native render adapter cannot invoke extension transform callbacks.";
                    } else if (calls === 0) {
                        status = "blocked";
                        reason = "Case never requested a Rust render";
                    } else {
                        status = "verified";
                    }
                    const entry = {
                        line: byTitle.get(item.title)?.line ?? null,
                        title: item.title,
                        status,
                    };
                    if (reason) entry.reason = reason;
                    if (status === "verified") entry.evidence = EVIDENCE;
                    return entry;
                });
                const result = {
                    suite: path.relative(fs.realpathSync(upstream), config.suite).split(path.sep).join("/"),
                    pin: execute("git", ["-C", upstream, "rev-parse", "HEAD"], env, "git rev-parse").stdout.trim(),
                    seconds: Math.round((performance.now() - started) / 10) / 100,
                    upstream_seconds: Math.round(times.pi / 10) / 100,
                    adapter_seconds: Math.round(times.adapter / 10) / 100,
                    rust_seconds: Math.round(times.rust / 10) / 100,
                    cases,
                    generated_cases: [],
                };
                fs.writeFileSync(resultPath, JSON.stringify(result, null, 2) + "\n");
                const summary = {
                    verified: cases.filter(item => item.status === "verified").length,
                    divergent: cases.filter(item => item.status === "divergent").length,
                    blocked: cases.filter(item => item.status === "blocked").length,
                };
                console.error(JSON.stringify({ suite: result.suite, cases: cases.length, ...summary,
                    seconds: result.seconds, upstream_seconds: result.upstream_seconds,
                    adapter_seconds: result.adapter_seconds, rust_seconds: result.rust_seconds }));
                return 0;
            }
            const inputs = JSON.parse(fs.readFileSync(config.inputs, "utf8"));
            fs.writeFileSync(config.inputs, JSON.stringify(inputs.concat(missing)));
            assert.ok(round < 32, "suite needs more than 32 dependent adapter batches");
        }
    } finally {
        fs.rmSync(root, { recursive: true, force: true });
    }
}

if (process.env.PI_MARKDOWN_CONFIG) install(JSON.parse(process.env.PI_MARKDOWN_CONFIG));
else if (process.argv[1] && path.resolve(process.argv[1]) === script) process.exitCode = main(process.argv.slice(2));
