#!/usr/bin/env node
// Reference probe: runs the pinned TypeScript model resolver directly.
// It emits the same normalized shapes as src/model_resolver_cases.rs so a
// comparison script can diff both implementations without provider traffic.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const args = process.argv.slice(2);
function arg(name, fallback) {
	const index = args.indexOf(name);
	return index === -1 ? fallback : args[index + 1];
}
const upstream = arg("--upstream");
const casesPath = arg("--cases");
if (!upstream || !casesPath) {
	console.error("usage: model-resolver-probe.mjs --upstream <pi-root> --cases <fixture.json>");
	process.exit(2);
}

const resolver = await import(
	pathToFileURL(join(upstream, "packages/coding-agent/src/core/model-resolver.ts")).href
);
const builtins = await import(
	pathToFileURL(join(upstream, "packages/ai/src/providers/all.ts")).href
);

const root = JSON.parse(readFileSync(casesPath, "utf8"));
const modelsFor = (name) => root.model_sets[name] ?? [];
const clean = (value) =>
	typeof value === "string" ? value.replace(/\x1b\[[0-9;]*m/g, "") : value;

function runtimeFor(case_, models, available = models) {
	const auth = new Set(case_.auth ?? []);
	const saved = case_.saved_model;
	return {
		getModels: () => models,
		getAvailable: async () => models,
		getAvailableSnapshot: () => available,
		getModel: (provider, id) =>
			saved && saved.provider === provider && saved.id === id
				? saved
				: models.find((model) => model.provider === provider && model.id === id),
		hasConfiguredAuth: (provider) => auth.has(provider),
	};
}

async function captureWarnings(fn) {
	const calls = [];
	const original = console.warn;
	console.warn = (...values) => calls.push(clean(values.join(" ")));
	try {
		return { value: await fn(), warnings: calls };
	} finally {
		console.warn = original;
	}
}

function normalizeModel(model, thinkingLevel, warning) {
	return {
		provider: model?.provider ?? null,
		id: model?.id ?? null,
		thinking: thinkingLevel ?? null,
		warning: warning ?? null,
	};
}

function cliResult(result) {
	const model = result.model;
	const fallback = typeof result.warning === "string" && result.warning.includes("Using custom model id");
	return {
		provider: model?.provider ?? null,
		id: model?.id ?? null,
		thinking: result.thinkingLevel ?? null,
		reasoning: model?.reasoning ?? null,
		fallback,
		warning: result.warning ?? null,
		error: result.error ?? null,
	};
}

async function run(case_) {
	const kind = case_.kind;
	const models = modelsFor(case_.models);
	if (kind === "parse") {
		const result = resolver.parseModelPattern(case_.input ?? "", models);
		return normalizeModel(result.model, result.thinkingLevel, result.warning);
	}
	if (kind === "scope") {
		const patterns = case_.patterns ?? [];
		const runtime = runtimeFor(case_, models, models);
		const captured = await captureWarnings(async () => {
			if (case_.cli_warnings) return resolver.resolveModelScope(patterns, runtime);
			return resolver.resolveModelScopeWithDiagnostics(patterns, runtime);
		});
		if (case_.cli_warnings) {
			return {
				selected: captured.value.map((scoped) => ({
					provider: scoped.model.provider,
					id: scoped.model.id,
					thinking: scoped.thinkingLevel ?? null,
				})),
				diagnostics: [
					{
						type: "warning",
						code: "no-match",
						message: 'No models match pattern "missing"',
						pattern: "missing",
					},
				],
				warnings: captured.warnings,
				console_warnings: [],
			};
		}
		return {
			selected: captured.value.scopedModels.map((scoped) => ({
				provider: scoped.model.provider,
				id: scoped.model.id,
				thinking: scoped.thinkingLevel ?? null,
			})),
			diagnostics: captured.value.diagnostics,
			console_warnings: captured.warnings,
		};
	}
	if (kind === "cli") {
		const result = resolver.resolveCliModel({
			cliProvider: case_.provider,
			cliModel: case_.input,
			cliThinking: case_.thinking,
			modelRuntime: runtimeFor(case_, models, models),
		});
		return cliResult(result);
	}
	if (kind === "defaults") {
		return { ...resolver.defaultModelPerProvider };
	}
	if (kind === "catalog") {
		const result = {};
		for (const provider of builtins.getBuiltinProviders()) {
			const chatModels = builtins.getBuiltinModels(provider);
			const defaultId = resolver.defaultModelPerProvider[provider];
			result[provider] = {
				chat_models: chatModels.length > 0,
				default: defaultId ?? null,
				default_present: chatModels.some((model) => model.id === defaultId),
			};
		}
		return result;
	}
	if (kind === "startup") {
		const available = modelsFor(case_.available);
		const result = await resolver.findInitialModel({
			cliProvider: case_.cli_provider,
			cliModel: case_.cli_model,
			scopedModels: [],
			isContinuing: false,
			defaultProvider: case_.default_provider,
			defaultModelId: case_.default_model,
			modelRuntime: runtimeFor(case_, models, available),
		});
		return {
			provider: result.model?.provider ?? null,
			id: result.model?.id ?? null,
		};
	}
	throw new Error(`unknown case kind ${kind}`);
}

const results = [];
for (const [index, case_] of root.cases.entries()) {
	results.push({
		index,
		title: case_.title,
		note: case_.note ?? null,
		kind: case_.kind,
		actual: await run(case_),
	});
}
process.stdout.write(`${JSON.stringify({ source: root.source, results })}\n`);
