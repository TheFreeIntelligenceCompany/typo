#!/usr/bin/env node
/**
 * Refresh the Pi TUI LaTeX renderer that the extension host exposes as
 * `@earendil-works/pi-tui`.
 *
 * Pi 1.0.0 exports `renderLatex` from `@earendil-works/pi-tui` (MIT, see
 * vendor/pi-tui/LICENSE). Extensions call it synchronously, so the Rust
 * extension host embeds the pinned implementation. This script copies the
 * pinned TypeScript source, strips type annotations, and drops the import that
 * the concatenated render-components bundle already provides:
 *
 *   visibleWidth  <- vendor/pi-tui/text.mjs
 *
 * Usage: node scripts/vendor-pi-tui-latex.mjs --upstream /path/to/pi-1.0.0
 */
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { stripTypeScriptTypes } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const index = process.argv.indexOf("--upstream");
if (index < 0 || !process.argv[index + 1]) {
    console.error("usage: node scripts/vendor-pi-tui-latex.mjs --upstream /path/to/pi-1.0.0");
    process.exit(2);
}
const upstream = resolve(process.argv[index + 1]);
const source = "packages/tui/src/latex.ts";
execFileSync("git", ["-C", upstream, "diff", "--quiet", "a13d35a742c6ef8462812a28fbe1d8c8b7431c32", "--", source]);
const drop = 'import { visibleWidth } from "./utils.ts";';
let text = readFileSync(join(upstream, source), "utf8");
if (!text.includes(drop)) throw Error(`${source}: missing expected line ${drop}`);
text = text.replace(drop, "// visibleWidth (provided by vendor/pi-tui/text.mjs)");
const stripped = stripTypeScriptTypes(text, { mode: "transform", sourceUrl: source });
const header = `// Vendored from Pi 1.0.0 ${source} (MIT, vendor/pi-tui/LICENSE).
// Type annotations are stripped and visibleWidth is supplied by
// vendor/pi-tui/text.mjs. Regenerate with scripts/vendor-pi-tui-latex.mjs.
`;
const output = join(root, "vendor/pi-tui/latex.mjs");
mkdirSync(dirname(output), { recursive: true });
writeFileSync(output, header + stripped);
console.log(`${source} -> vendor/pi-tui/latex.mjs (${stripped.split("\n").length} lines)`);
