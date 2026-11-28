// Vitest configuration for the tools.test.ts adapter run.  It mirrors the
// pinned package configuration but adds a small virtual-module plugin that
// redirects the suite's tool imports through tools-suite-adapter.mjs.
import path from "node:path";

const upstream = process.env.PI_TOOLS_SUITE_UPSTREAM;
const suite = process.env.PI_TOOLS_SUITE_FILE;
const adapter = process.env.PI_TOOLS_SUITE_ADAPTER;

if (!upstream || !suite || !adapter) {
	throw new Error("PI_TOOLS_SUITE_UPSTREAM, PI_TOOLS_SUITE_FILE and PI_TOOLS_SUITE_ADAPTER are required");
}

const packageRoot = process.cwd();
const source = (relative) => path.join(upstream, relative);

const modules = new Map([
	[
		"../src/core/bash-executor.ts",
		{
			id: "bash-executor",
			real: source("packages/coding-agent/src/core/bash-executor.ts"),
			exports: [
				["executeBashWithOperations", "userBash"],
			],
		},
	],
	[
		"../src/core/tools/bash.ts",
		{
			id: "bash",
			real: source("packages/coding-agent/src/core/tools/bash.ts"),
			shell: source("packages/coding-agent/src/utils/shell.ts"),
			exports: [
				["createBashTool", "bash"],
				["createBashToolDefinition", "bash"],
				["createLocalBashOperations", "localBash"],
			],
		},
	],
	[
		"../src/core/tools/edit.ts",
		{
			id: "edit-definition",
			real: source("packages/coding-agent/src/core/tools/edit.ts"),
			exports: [["createEditToolDefinition", "edit"]],
		},
	],
	[
		"../src/core/tools/edit-diff.ts",
		{
			id: "edit-diff",
			real: source("packages/coding-agent/src/core/tools/edit-diff.ts"),
			exports: [["computeEditsDiff", "editDiff"]],
		},
	],
	[
		"../src/core/tools/find.ts",
		{
			id: "find-definition",
			real: source("packages/coding-agent/src/core/tools/find.ts"),
			exports: [["createFindToolDefinition", "find"]],
		},
	],
	[
		"../src/core/tools/grep.ts",
		{
			id: "grep-definition",
			real: source("packages/coding-agent/src/core/tools/grep.ts"),
			exports: [["createGrepToolDefinition", "grep"]],
		},
	],
	[
		"../src/core/tools/ls.ts",
		{
			id: "ls-definition",
			real: source("packages/coding-agent/src/core/tools/ls.ts"),
			exports: [["createLsToolDefinition", "ls"]],
		},
	],
	[
		"../src/core/tools/read.ts",
		{
			id: "read-definition",
			real: source("packages/coding-agent/src/core/tools/read.ts"),
			exports: [["createReadToolDefinition", "read"]],
		},
	],
	[
		"../src/core/tools/write.ts",
		{
			id: "write-definition",
			real: source("packages/coding-agent/src/core/tools/write.ts"),
			exports: [["createWriteToolDefinition", "write"]],
		},
	],
	[
		"../src/index.ts",
		{
			id: "tools-index",
			real: source("packages/coding-agent/src/index.ts"),
			exports: [
				["createEditTool", "edit"],
				["createFindTool", "find"],
				["createGrepTool", "grep"],
				["createLsTool", "ls"],
				["createReadTool", "read"],
				["createWriteTool", "write"],
			],
		},
	],
]);

const virtualPrefix = "\0pi-tools-suite:";

function virtualModule(entry) {
	const lines = [
		`import { expect, vi } from "vitest";`,
		`import { configure, adapt } from ${JSON.stringify(adapter)};`,
		`import * as real from ${JSON.stringify(entry.real)};`,
	];
	if (entry.shell) lines.push(`import * as shell from ${JSON.stringify(entry.shell)};`);
	lines.push(`configure({ expect, vi${entry.shell ? ", shell" : ""} });`);
	for (const [name, kind] of entry.exports) {
		lines.push(`export const ${name} = adapt(${JSON.stringify(kind)}, ${JSON.stringify(name)}, real.${name});`);
	}
	return `${lines.join("\n")}\n`;
}

const plugin = {
	name: "pi-tools-suite-adapter",
	enforce: "pre",
	resolveId(source) {
		const entry = modules.get(source);
		return entry ? `${virtualPrefix}${entry.id}` : null;
	},
	load(id) {
		if (!id.startsWith(virtualPrefix)) return null;
		const name = id.slice(virtualPrefix.length);
		const entry = [...modules.values()].find((candidate) => candidate.id === name);
		return entry ? virtualModule(entry) : null;
	},
};

const workspace = (relative) => source(`packages/${relative}`);
const aliases = [
	["@earendil-works/pi-ai", workspace("ai/src/index.ts")],
	["@earendil-works/pi-ai/compat", workspace("ai/src/compat.ts")],
	["@earendil-works/pi-ai/oauth", workspace("ai/src/oauth.ts")],
	["@earendil-works/pi-agent-core", workspace("agent/src/index.ts")],
	["@earendil-works/pi-tui", workspace("tui/src/index.ts")],
	["@mariozechner/pi-ai", workspace("ai/src/index.ts")],
	["@mariozechner/pi-agent-core", workspace("agent/src/index.ts")],
	["@mariozechner/pi-tui", workspace("tui/src/index.ts")],
].map(([find, replacement]) => ({ find: new RegExp(`^${find.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`), replacement }));

export default ({
	root: packageRoot,
	plugins: [plugin],
	resolve: { alias: aliases },
	test: {
		globals: true,
		environment: "node",
		testTimeout: 30000,
		env: { PI_OFFLINE: "1" },
		unstubEnvs: true,
		silent: "passed-only",
		include: [path.relative(packageRoot, suite)],
		server: {
			deps: {
				external: [/@silvia-odwyer\/photon-node/],
			},
		},
	},
});
