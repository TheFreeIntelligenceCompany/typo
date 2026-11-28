#!/usr/bin/env node
// Regenerate vendor/pi-tui/editor.mjs from the pinned Pi 1.0.0 checkout.
//
// The public @earendil-works/pi-tui package exports Editor, but the bundle is a
// concatenation of modules rather than a package tree.  This script removes the
// TypeScript types from the three upstream source files that make up the
// editor, drops their internal import declarations (the shared text, key,
// kill-ring, undo and fuzzy helpers are already in the concatenated module),
// and keeps the node: imports used by the autocomplete provider.
//
// Usage:
//   node scripts/vendor-pi-tui-editor.mjs \
//     --upstream /tmp/pi-v100-tag-current \
//     --out vendor/pi-tui/editor.mjs
import {execFileSync} from "node:child_process";
import {readFileSync, writeFileSync} from "node:fs";
import {stripTypeScriptTypes} from "node:module";
import {join, resolve} from "node:path";

const EXPECTED_REVISION = "a13d35a742c6ef8462812a28fbe1d8c8b7431c32";

const args = new Map();
for (let index = 2; index < process.argv.length; index += 2) {
    args.set(process.argv[index], process.argv[index + 1]);
}
const upstream = resolve(args.get("--upstream") ?? "/tmp/pi-v100-tag-current");
const out = resolve(args.get("--out") ?? "vendor/pi-tui/editor.mjs");
const revision = execFileSync("git", ["-C", upstream, "rev-parse", "HEAD"], {encoding: "utf8"}).trim();
if (revision !== EXPECTED_REVISION) {
    throw Error(`expected Pi ${EXPECTED_REVISION}, found ${revision} at ${upstream}`);
}

const strip = path => stripTypeScriptTypes(readFileSync(join(upstream, path), "utf8"), {mode: "strip"});
const dropImports = source => source.replace(/^import\s[^\n]*\n/gm, "");

// packages/tui/src/components/select-list.ts
let selectList = dropImports(strip("packages/tui/src/components/select-list.ts"));
// Keep the name internal so it does not replace the older public SelectList
// export that other overlays already consume.
selectList = selectList
    .replace(/\bSelectList\b/g, "EditorSelectList")
    .replace(/^export class EditorSelectList/m, "class EditorSelectList");

// packages/tui/src/autocomplete.ts.  Keep the node: builtins; the shared
// fuzzy, boundary and separator helpers already live in the bundle scope.
// Imported names are namespaced because terminal-image.mjs has its own
// top-level imports in the same concatenated module.
let autocomplete = strip("packages/tui/src/autocomplete.ts").replace(
    /^import\s[^\n]*from\s"(?:\.\/|\.\.\/)[^\n]*\n/gm,
    "",
);
for (const [module, names] of [
    ["__piNodeChildProcess", ["spawn"]],
    ["__piNodeFs", ["readdirSync", "statSync"]],
    ["__piNodeOs", ["homedir"]],
    ["__piNodePath", ["basename", "dirname", "join"]],
]) {
    for (const name of names) {
        autocomplete = autocomplete.replace(new RegExp(`(?<!\\.)\\b${name}\\(`, "g"), `${module}.${name}(`);
    }
}
autocomplete = autocomplete.replace(
    /^import\s[^\n]*from\s"(?:node:)?(?:child_process|fs|os|path)";\n/gm,
    "",
);
const nodeImports = [
    'import * as __piNodeChildProcess from "node:child_process";',
    'import * as __piNodeFs from "node:fs";',
    'import * as __piNodeOs from "node:os";',
    'import * as __piNodePath from "node:path";',
].join("\n");

// packages/tui/src/components/editor.ts
let editor = strip("packages/tui/src/components/editor.ts");
// Everything before the segmenter setup is type/import scaffolding.  The
// segmenters are declared once in vendor/pi-tui/text.mjs.
editor = editor.slice(editor.indexOf("const graphemeSegmenter"));
editor = editor
    .replace(/^const graphemeSegmenter = [^\n]*\n/m, "")
    .replace(/^const wordSegmenter = [^\n]*\n/m, "");
editor = editor.replace("export function wordWrapLine(", "function wordWrapLine(");
editor = editor.replace(/\bSelectList\b/g, "EditorSelectList");

const header = `// Pi 1.0.0 packages/tui/src/components/editor.ts, packages/tui/src/autocomplete.ts
// and packages/tui/src/components/select-list.ts, with TypeScript types
// removed.  Imports of shared helpers were dropped because the extension
// bundle concatenates these modules into one scope.  MIT, see LICENSE.
//
// Regenerate with: node scripts/vendor-pi-tui-editor.mjs --upstream <checkout>
// Source revision: ${revision}

`;

const bundle = header + nodeImports + "\n\n" + selectList + "\n" + autocomplete + "\n" + editor;
writeFileSync(out, bundle.replace(/[ \t]+$/gm, ""));
console.log(`wrote ${out}`);
