// Extension-host bridge for the original SettingsManager suite.
// Every operation runs in the real pi-port extension process using the
// SettingsManager exported from the @earendil-works/pi-coding-agent module.
import fs from "node:fs";
import path from "node:path";
import {SettingsManager} from "@earendil-works/pi-coding-agent";

export default function (pi) {
	const managers = new Map();
	let nextToken = 1;
	const bridgeDir = process.env.PI_DF71_BRIDGE_DIR;
	const tracePath = path.join(bridgeDir, "trace.jsonl");
	const responsesDir = path.join(bridgeDir, "responses");
	fs.mkdirSync(responsesDir, {recursive: true});

	const redact = (value) => {
		if (typeof value === "string") {
			if (value.startsWith("manager:")) return "<manager>";
			// Device IDs are intentionally random per run.
			return value.replace(/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/g, "<uuid>");
		}
		if (Array.isArray(value)) return value.map(redact);
		if (value && typeof value === "object") {
			const copy = {};
			for (const [key, item] of Object.entries(value)) copy[key] = redact(item);
			return copy;
		}
		return value;
	};

	const runConcurrencyProbe = async (cwd, agentDir) => {
		const settingsPath = path.join(agentDir, "settings.json");
		const read = () => JSON.parse(fs.readFileSync(settingsPath, "utf8"));
		const first = SettingsManager.create(cwd, agentDir);
		const second = SettingsManager.create(cwd, agentDir);
		first.setDefaultThinkingLevel("low");
		first.setDefaultThinkingLevel("high");
		first.setTheme("dark");
		second.setDefaultModel("model-b");
		await Promise.all([first.flush(), second.flush()]);
		const afterConcurrentWriters = read();
		const externallyEdited = structuredClone(afterConcurrentWriters);
		externallyEdited.enabledModels = ["external-model"];
		externallyEdited.terminal = {showImages: false};
		fs.writeFileSync(settingsPath, JSON.stringify(externallyEdited, null, 2));
		const third = SettingsManager.create(cwd, agentDir);
		third.setDefaultThinkingLevel("medium");
		await third.flush();
		const afterExternalEdit = read();
		return {
			afterConcurrentWriters,
			afterExternalEdit,
			queueOrdered: afterConcurrentWriters.defaultThinkingLevel === "high"
				&& afterConcurrentWriters.theme === "dark" && afterConcurrentWriters.defaultModel === "model-b",
			externalEditsPreserved: Array.isArray(afterExternalEdit.enabledModels)
				&& afterExternalEdit.enabledModels[0] === "external-model"
				&& afterExternalEdit.terminal?.showImages === false
				&& afterExternalEdit.defaultThinkingLevel === "medium",
		};
	};

	const withEnvironment = async (platform, env, fn) => {
		const platformDescriptor = Object.getOwnPropertyDescriptor(process, "platform");
		const previous = new Map();
		for (const [key, value] of Object.entries(env ?? {})) {
			previous.set(key, process.env[key]);
			if (value === null) delete process.env[key];
			else process.env[key] = value;
		}
		if (platform) Object.defineProperty(process, "platform", {value: platform, configurable: true});
		try {
			return await fn();
		} finally {
			if (platform && platformDescriptor) Object.defineProperty(process, "platform", platformDescriptor);
			for (const [key, value] of previous) {
				if (value === undefined) delete process.env[key];
				else process.env[key] = value;
			}
		}
	};

	pi.registerCommand("df71-settings-manager-bridge", {
		description: "Original SettingsManager suite bridge",
		handler: async (args) => {
			const request = JSON.parse(args);
			let response;
			let result;
			try {
				result = await withEnvironment(request.platform, request.env, async () => {
					if (request.op === "probe:concurrency") {
						const [cwd, agentDir] = request.args;
						return runConcurrencyProbe(cwd, agentDir);
					}
					if (request.op === "static:create") {
						const [cwd, agentDir, options] = request.args;
						const token = `manager:${nextToken++}`;
						managers.set(token, SettingsManager.create(cwd, agentDir, options ?? {}));
						return token;
					}
					if (request.op === "static:inMemory") {
						const [settings, options] = request.args;
						const token = `manager:${nextToken++}`;
						managers.set(token, SettingsManager.inMemory(settings ?? {}, options ?? {}));
						return token;
					}
					const manager = managers.get(request.token);
					if (!manager) throw new Error(`Unknown SettingsManager token: ${request.token}`);
					if (typeof manager[request.op] !== "function") {
						throw new Error(`Unknown SettingsManager operation: ${request.op}`);
					}
					return await manager[request.op](...(request.args ?? []));
				});
				response = {ok: true, data: result};
			} catch (error) {
				response = {ok: false, error: {name: error?.name ?? "Error", message: error?.message ?? String(error)}};
			}
			fs.appendFileSync(tracePath, JSON.stringify({
				test: request.test,
				op: request.op,
				token: request.token,
				args: redact(request.args),
				...(response.ok ? {result: redact(result)} : {error: response.error}),
			}) + "\n");
			const target = path.join(responsesDir, `${request.id}.json`);
			const temporary = `${target}.tmp`;
			fs.writeFileSync(temporary, JSON.stringify(response));
			fs.renameSync(temporary, target);
		},
	});
}
