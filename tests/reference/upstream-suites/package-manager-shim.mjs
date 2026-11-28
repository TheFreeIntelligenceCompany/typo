// Test-only Node facade: maps the upstream package-manager contract onto the Rust implementation.
import { spawnSync } from "node:child_process";
import {
	appendFileSync,
	existsSync,
	mkdirSync,
	mkdtempSync,
	readFileSync,
	readdirSync,
	rmSync,
	symlinkSync,
	writeFileSync,
} from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve as resolvePath, sep } from "node:path";
import { Worker } from "node:worker_threads";

const BIN = process.env.PI_PM_ADAPTER_BIN;
const NETWORK_TIMEOUT_MS = 10000;
const UPDATE_CHECK_CONCURRENCY = 4;
const GIT_UPDATE_CONCURRENCY = 4;
const require = createRequire(join(process.cwd(), "package.json"));
const { gt, maxSatisfying, satisfies } = require("semver");

function trace(call) {
	const file = process.env.PI_PM_TRACE;
	if (!file) return;
	appendFileSync(
		file,
		`${JSON.stringify({
			test: globalThis.__PI_PM_TEST__ ?? null,
			op: call.op,
			source: typeof call.source === "string" ? call.source : undefined,
			scope: call.scope,
			name: call.name,
			...(process.env.PI_PM_TRACE_PAYLOAD === "1" ? { payload: call } : {}),
		})}\n`,
	);
}

let adapterWorker;
let adapterEnv;

function adapterEnvironment() {
	return [process.env.HOME, process.env.PI_OFFLINE, process.env.PI_CODING_AGENT_DIR].join("\0");
}

function worker() {
	const env = adapterEnvironment();
	if (adapterWorker && adapterEnv !== env) shutdownAdapter();
	if (!adapterWorker) {
		adapterEnv = env;
		adapterWorker = new Worker(new URL("./package-manager-adapter-worker.mjs", import.meta.url), {
			workerData: { bin: BIN },
		});
		// The adapter is torn down by the generated test's afterAll hook. Do not
		// let the worker alone keep a caller (such as Vitest) alive.
		adapterWorker.unref();
	}
	return adapterWorker;
}

export function shutdownAdapter() {
	if (!adapterWorker) return;
	adapterWorker.postMessage({ type: "shutdown" });
	adapterWorker.terminate();
	adapterWorker = undefined;
	adapterEnv = undefined;
}

function invokeFile(call) {
	const dir = mkdtempSync(join(tmpdir(), "pi-pm-adapter-"));
	const input = join(dir, "in.json");
	const output = join(dir, "out.json");
	try {
		writeFileSync(input, JSON.stringify([call]));
		const result = spawnSync(
			BIN,
			["--exact", "upstream_test_adapter::upstream_package_suite_adapter", "--ignored", "--nocapture"],
			{
				env: { ...process.env, PI_UPSTREAM_PM_INPUT: input, PI_UPSTREAM_PM_OUTPUT: output },
				encoding: "utf8",
			},
		);
		if (result.status !== 0) {
			throw new Error(`adapter failed (${result.status}): ${result.stderr || result.stdout}`);
		}
		const parsed = JSON.parse(readFileSync(output, "utf8"))[0];
		if ("error" in parsed) throw new Error(parsed.error);
		return parsed.ok;
	} finally {
		rmSync(dir, { recursive: true, force: true });
	}
}

function invoke(call) {
	if (!BIN) throw new Error("PI_PM_ADAPTER_BIN is not set");
	trace(call);
	if (process.env.PI_PM_ADAPTER_TRANSPORT === "file") return invokeFile(call);
	const shared = new SharedArrayBuffer(16 * 1024 * 1024 + 8);
	const lengths = new Int32Array(shared, 0, 2);
	const bytes = new Uint8Array(shared, 8);
	worker().postMessage({ payload: [call], flag: lengths.subarray(0, 1), length: lengths.subarray(1, 2), bytes });
	if (Atomics.wait(lengths, 0, 0, 30000) === "timed-out") {
		throw new Error(`adapter timed out: ${call.op}`);
	}
	const text = Buffer.from(bytes.buffer, bytes.byteOffset, Atomics.load(lengths, 1)).toString("utf8");
	const parsed = JSON.parse(text);
	if ("error" in parsed) throw new Error(parsed.error);
	return parsed.ok;
}

function clone(value) {
	return value === undefined ? undefined : JSON.parse(JSON.stringify(value));
}

function offline() {
	return process.env.PI_OFFLINE === "1";
}

function stripBom(value) {
	return value.replace(/^\uFEFF/, "");
}

export class SettingsManager {
	#global;
	#project;

	constructor(options = {}) {
		this.#global = clone(options.global ?? options) ?? {};
		this.#project = clone(options.project ?? {}) ?? {};
	}

	static inMemory(settings = {}) {
		return new SettingsManager({ global: settings });
	}

	getGlobalSettings() {
		return this.#global;
	}

	getProjectSettings() {
		return this.#project;
	}

	isProjectTrusted() {
		return true;
	}

	setGlobal(settings) {
		this.#global = clone(settings) ?? {};
	}

	setProject(settings) {
		this.#project = clone(settings) ?? {};
	}

	setPackages(packages) {
		this.#global.packages = clone(packages);
	}

	setProjectPackages(packages) {
		this.#project.packages = clone(packages);
	}

	setExtensionPaths(paths) {
		this.#global.extensions = clone(paths);
	}

	setProjectExtensionPaths(paths) {
		this.#project.extensions = clone(paths);
	}

	setSkillPaths(paths) {
		this.#global.skills = clone(paths);
	}

	setPromptTemplatePaths(paths) {
		this.#global.prompts = clone(paths);
	}

	setProjectPromptTemplatePaths(paths) {
		this.#project.prompts = clone(paths);
	}

	setThemePaths(paths) {
		this.#global.themes = clone(paths);
	}

	setNpmCommand(command) {
		if (command === undefined || command === null || command.length === 0) delete this.#global.npmCommand;
		else this.#global.npmCommand = clone(command);
	}

	getNpmCommand() {
		return this.#global.npmCommand;
	}
}

export class DefaultPackageManager {
	constructor(options) {
		this.cwd = options.cwd;
		this.agentDir = options.agentDir;
		this.settingsManager = options.settingsManager;
		this.builtinExtensions = options.builtinExtensions ?? [];
		this.extensionSources = options.extensionSources ?? [];
		this.progressCallback = undefined;
		this.globalNpmRoot = undefined;
		this.globalNpmRootCommandKey = undefined;
	}

	setProgressCallback(callback) {
		this.progressCallback = callback;
	}

	#emitProgress(event) {
		this.progressCallback?.(event);
	}

	async #progress(action, source, message, task) {
		this.#emitProgress({ type: "start", action, source, message });
		try {
			await task();
			this.#emitProgress({ type: "complete", action, source });
		} catch (error) {
			this.#emitProgress({
				type: "error",
				action,
				source,
				message: error instanceof Error ? error.message : String(error),
			});
			throw error;
		}
	}

	#syncFiles() {
		mkdirSync(this.agentDir, { recursive: true });
		mkdirSync(join(this.cwd, ".pi"), { recursive: true });
		writeFileSync(join(this.agentDir, "settings.json"), JSON.stringify(this.settingsManager.getGlobalSettings() ?? {}));
		writeFileSync(
			join(this.cwd, ".pi", "settings.json"),
			JSON.stringify(this.settingsManager.getProjectSettings() ?? {}),
		);
	}

	#base(call = {}) {
		this.#syncFiles();
		return {
			cwd: this.cwd,
			agent: this.agentDir,
			userSettings: this.settingsManager.getGlobalSettings() ?? {},
			projectSettings: this.settingsManager.getProjectSettings() ?? {},
			builtinExtensions: this.builtinExtensions,
			extensionSources: this.extensionSources,
			...call,
		};
	}

	#globalPackages() {
		return this.settingsManager.getGlobalSettings().packages ?? [];
	}

	#projectPackages() {
		return this.settingsManager.getProjectSettings().packages ?? [];
	}

	#sourceString(pkg) {
		return typeof pkg === "string" ? pkg : pkg.source;
	}

	#npmCommand() {
		const configured = this.settingsManager.getNpmCommand();
		if (!configured || configured.length === 0) return { command: "npm", args: [] };
		const [command, ...args] = configured;
		return { command, args };
	}

	async resolve(onMissing) {
		const sources = this.#configuredPackageSources();
		await this.#resolvePackageSources(sources, onMissing);
		// The Rust resolver reads managed npm roots directly. Temporary test-only
		// bridges expose legacy global installs to it without changing their path.
		const bridges = [];
		try {
			for (const { pkg, scope } of sources) {
				if (scope !== "user") continue;
				const parsed = this.parseSource(this.#sourceString(pkg));
				if (parsed.type !== "npm") continue;
				const managed = this.#managedNpmPath(parsed, "user");
				const legacy = this.getLegacyGlobalNpmInstallPath(parsed);
				if (legacy && existsSync(legacy) && !existsSync(managed)) {
					mkdirSync(dirname(managed), { recursive: true });
					symlinkSync(legacy, managed, "dir");
					bridges.push({ managed, legacy });
				}
			}
			const result = invoke({ op: "resolve", ...this.#base() });
			const rewrite = (value) => {
				if (typeof value === "string") {
					for (const bridge of bridges) {
						if (value === bridge.managed || value.startsWith(`${bridge.managed}${sep}`)) {
							return bridge.legacy + value.slice(bridge.managed.length);
						}
					}
					return value;
				}
				if (Array.isArray(value)) return value.map(rewrite);
				if (value && typeof value === "object") {
					return Object.fromEntries(Object.entries(value).map(([key, entry]) => [key, rewrite(entry)]));
				}
				return value;
			};
			return rewrite(result);
		} finally {
			for (const bridge of bridges) rmSync(bridge.managed, { recursive: true, force: true });
		}
	}

	async resolveExtensionSources(sources, options = {}) {
		const scope = options.temporary ? "temporary" : options.local ? "project" : "user";
		await this.#resolvePackageSources(
			sources
				.filter((source) => !source.startsWith("builtin:"))
				.map((pkg) => ({ pkg, scope })),
		);
		return invoke({
			op: "resolveExtensionSources",
			...this.#base({ sources }),
			options,
		});
	}

	#configuredPackageSources() {
		const all = [];
		for (const pkg of this.#projectPackages()) all.push({ pkg, scope: "project" });
		for (const pkg of this.#globalPackages()) all.push({ pkg, scope: "user" });
		return all;
	}

	async #resolvePackageSources(sources, onMissing) {
		for (const { pkg, scope: originalScope } of sources) {
			const sourceStr = this.#sourceString(pkg);
			const deltaBase = this.#findAutoloadDeltaBase(pkg, originalScope, sources);
			const resolvedSource = deltaBase?.source ?? sourceStr;
			const scope = deltaBase?.scope ?? originalScope;
			const parsed = this.parseSource(resolvedSource);
			if (parsed.type === "local") continue;
			const installMissing = async () => {
				if (offline()) return false;
				if (!onMissing) {
					await this.installParsedSource(parsed, scope);
					return true;
				}
				const action = await onMissing(sourceStr);
				if (action === "skip") return false;
				if (action === "error") throw new Error(`Missing source: ${sourceStr}`);
				await this.installParsedSource(parsed, scope);
				return true;
			};
			if (parsed.type === "npm") {
				let installedPath = this.getNpmInstallPath(parsed, scope);
				const needsInstall =
					!existsSync(installedPath) || !(await this.installedNpmMatchesConfiguredVersion(parsed, installedPath));
				if (needsInstall) await installMissing();
				continue;
			}
			if (parsed.type === "git") {
				const installedPath = this.getGitInstallPath(parsed, scope);
				if (!existsSync(installedPath)) await installMissing();
				else if (scope === "temporary" && !parsed.pinned && !offline()) {
					await this.refreshTemporaryGitSource(parsed, sourceStr);
				}
			}
		}
	}

	#findAutoloadDeltaBase(pkg, scope, sources) {
		if (scope !== "project" || typeof pkg !== "object" || pkg.autoload !== false) return undefined;
		const identity = this.getPackageIdentity(pkg.source, scope);
		const userEntry = sources.find(
			(entry) =>
				entry.scope === "user" &&
				this.getPackageIdentity(this.#sourceString(entry.pkg), "user") === identity,
		);
		return userEntry ? { source: this.#sourceString(userEntry.pkg), scope: "user" } : undefined;
	}

	async installParsedSource(parsed, scope) {
		if (parsed.type === "npm") return this.installNpm(parsed, scope, scope === "temporary");
		if (parsed.type === "git") return this.installGit(parsed, scope);
	}

	async refreshTemporaryGitSource(source, sourceStr) {
		if (offline()) return;
		try {
			await this.#progress("pull", sourceStr, `Refreshing ${sourceStr}...`, async () => {
				await this.updateGit(source, "temporary");
			});
		} catch {
			// Keep the cached temporary checkout if refresh fails.
		}
	}

	getInstalledPath(source, scope = "user") {
		const parsed = this.parseSource(source);
		if (parsed.type === "npm") {
			const managed = this.#managedNpmPath(parsed, scope);
			if (scope === "user" && !existsSync(managed)) {
				const legacy = this.getLegacyGlobalNpmInstallPath(parsed);
				if (legacy && existsSync(legacy)) return legacy;
			}
			return existsSync(managed) ? managed : undefined;
		}
		if (parsed.type === "git") {
			const path = this.getGitInstallPath(parsed, scope);
			return existsSync(path) ? path : undefined;
		}
		if (parsed.type === "local") {
			const baseDir = scope === "project" ? join(this.cwd, ".pi") : this.agentDir;
			const path = resolvePath(parsed.path, baseDir);
			return existsSync(path) ? path : undefined;
		}
		return undefined;
	}

	getGlobalNpmRoot() {
		const npm = this.#npmCommand();
		const commandKey = [npm.command, ...npm.args].join("\0");
		if (this.globalNpmRoot && this.globalNpmRootCommandKey === commandKey) return this.globalNpmRoot;
		if (this.getPackageManagerName() === "bun") {
			const binDir = this.runNpmCommandSync(["pm", "bin", "-g"]).trim();
			this.globalNpmRoot = join(dirname(binDir), "install", "global", "node_modules");
		} else {
			this.globalNpmRoot = this.runNpmCommandSync(["root", "-g"]).trim();
		}
		this.globalNpmRootCommandKey = commandKey;
		return this.globalNpmRoot;
	}

	getPnpmGlobalPackagePath(packageName) {
		if (this.getPackageManagerName() !== "pnpm") return undefined;
		const output = this.runNpmCommandSync(["list", "-g", "--depth", "0", "--json"]);
		const entries = JSON.parse(output);
		for (const entry of entries) {
			const path = entry.dependencies?.[packageName]?.path;
			if (path) return path;
		}
		return undefined;
	}

	getLegacyGlobalNpmInstallPath(source) {
		try {
			return this.getPnpmGlobalPackagePath(source.name) ?? join(this.getGlobalNpmRoot(), source.name);
		} catch {
			return undefined;
		}
	}

	parseSource(source) {
		return invoke({ op: "parseSource", source });
	}

	getPackageIdentity(source, scope) {
		return invoke({ op: "packageIdentity", ...this.#base({ source, scope: scope ?? "user" }) });
	}

	getPackageManagerName() {
		return invoke({ op: "packageManagerName", npmCommand: this.#npmCommandArray() });
	}

	getGitDependencyInstallArgs() {
		return invoke({ op: "gitDependencyArgs", npmCommand: this.#npmCommandArray() });
	}

	#npmCommandArray() {
		const npm = this.#npmCommand();
		return [npm.command, ...npm.args];
	}

	getNpmInstallPath(source, scope) {
		if (scope === "temporary") {
			return invoke({ op: "npmPath", ...this.#base({ name: source.name, scope, temporary: true }) });
		}
		const managed = this.#managedNpmPath(source, scope);
		if (scope !== "user" || existsSync(managed)) return managed;
		const legacy = this.getLegacyGlobalNpmInstallPath(source);
		return legacy && existsSync(legacy) ? legacy : managed;
	}

	getNpmInstallRoot(scope, temporary) {
		return invoke({ op: "npmRoot", ...this.#base({ scope, temporary }) });
	}

	getGitInstallPath(source, scope) {
		return invoke({
			op: "gitPath",
			...this.#base({ host: source.host, path: source.path, ref: source.ref, scope }),
		});
	}

	getGitInstallRoot(scope) {
		if (scope === "temporary") return undefined;
		return scope === "project" ? join(this.cwd, ".pi", "git") : join(this.agentDir, "git");
	}

	getNpmInstallArgs(specs, installRoot) {
		const name = this.getPackageManagerName();
		if (name === "bun") return ["install", ...specs, "--cwd", installRoot, "--omit=peer"];
		if (name === "pnpm") {
			return [
				"install",
				...specs,
				"--prefix",
				installRoot,
				"--config.auto-install-peers=false",
				"--config.strict-peer-dependencies=false",
				"--config.strict-dep-builds=false",
			];
		}
		return ["install", ...specs, "--prefix", installRoot, "--legacy-peer-deps"];
	}

	ensureNpmProject(installRoot) {
		mkdirSync(installRoot, { recursive: true });
		this.ensureGitIgnore(installRoot);
		const packageJsonPath = join(installRoot, "package.json");
		if (!existsSync(packageJsonPath)) {
			writeFileSync(packageJsonPath, JSON.stringify({ name: "pi-extensions", private: true }, null, 2), "utf8");
		}
	}

	ensureGitIgnore(dir) {
		mkdirSync(dir, { recursive: true });
		const ignorePath = join(dir, ".gitignore");
		if (!existsSync(ignorePath)) writeFileSync(ignorePath, "*\n!.gitignore\n", "utf8");
	}

	async runNpmCommand(args, options) {
		const npm = this.#npmCommand();
		await this.runCommand(npm.command, [...npm.args, ...args], options);
	}

	runNpmCommandSync(args) {
		const npm = this.#npmCommand();
		return this.runCommandSync(npm.command, [...npm.args, ...args]);
	}

	async install(source, options = {}) {
		const parsed = this.parseSource(source);
		const scope = options.local ? "project" : "user";
		await this.#progress("install", source, `Installing ${source}...`, async () => {
			if (parsed.type === "npm") return this.installNpm(parsed, scope, false);
			if (parsed.type === "git") return this.installGit(parsed, scope);
			if (parsed.type === "local") {
				const resolved = resolvePath(parsed.path, this.cwd);
				if (!existsSync(resolved)) throw new Error(`Path does not exist: ${resolved}`);
				return;
			}
			throw new Error(`Unsupported install source: ${source}`);
		});
	}

	async remove(source, options = {}) {
		const parsed = this.parseSource(source);
		const scope = options.local ? "project" : "user";
		await this.#progress("remove", source, `Removing ${source}...`, async () => {
			if (parsed.type === "npm") return this.uninstallNpm(parsed, scope);
			if (parsed.type === "git") return this.removeGit(parsed, scope);
			if (parsed.type === "local") return;
			throw new Error(`Unsupported remove source: ${source}`);
		});
	}

	async installNpm(source, scope, temporary) {
		const installRoot = this.getNpmInstallRoot(scope, temporary);
		this.ensureNpmProject(installRoot);
		await this.runNpmCommand(this.getNpmInstallArgs([source.spec], installRoot));
	}

	async uninstallNpm(source, scope) {
		const installRoot = this.getNpmInstallRoot(scope, false);
		if (!existsSync(installRoot)) return;
		const name = this.getPackageManagerName();
		if (name === "bun") {
			await this.runNpmCommand(["uninstall", source.name, "--cwd", installRoot]);
			return;
		}
		const args = ["uninstall", source.name, "--prefix", installRoot];
		if (name !== "pnpm") args.push("--legacy-peer-deps");
		await this.runNpmCommand(args);
	}

	async installGit(source, scope) {
		const targetDir = this.getGitInstallPath(source, scope);
		if (existsSync(targetDir)) {
			if (source.ref) {
				await this.ensureGitRef(targetDir, ["fetch", "origin", source.ref], "FETCH_HEAD");
				return;
			}
			const target = await this.getLocalGitUpdateTarget(targetDir);
			await this.ensureGitRef(targetDir, target.fetchArgs, target.ref);
			return;
		}
		const gitRoot = this.getGitInstallRoot(scope);
		if (gitRoot) this.ensureGitIgnore(gitRoot);
		mkdirSync(dirname(targetDir), { recursive: true });
		rmSync(this.getGitUpdateMarkerPath(targetDir), { force: true });
		try {
			await this.runCommand("git", ["clone", source.repo, targetDir]);
			if (source.ref) await this.runCommand("git", ["checkout", source.ref], { cwd: targetDir });
			if (existsSync(join(targetDir, "package.json"))) {
				await this.runNpmCommand(this.getGitDependencyInstallArgs(), { cwd: targetDir });
			}
		} catch (error) {
			rmSync(targetDir, { recursive: true, force: true });
			this.pruneEmptyGitParents(targetDir, gitRoot);
			throw error;
		}
	}

	async updateGit(source, scope) {
		const targetDir = this.getGitInstallPath(source, scope);
		if (!existsSync(targetDir)) {
			await this.installGit(source, scope);
			return;
		}
		if (source.ref) {
			await this.ensureGitRef(targetDir, ["fetch", "origin", source.ref], "FETCH_HEAD");
			return;
		}
		const target = await this.getLocalGitUpdateTarget(targetDir);
		await this.ensureGitRef(targetDir, target.fetchArgs, target.ref);
	}

	getGitUpdateMarkerPath(targetDir) {
		return join(dirname(targetDir), `.${basename(targetDir)}.pi-update-incomplete`);
	}

	async ensureGitRef(targetDir, fetchArgs, ref) {
		await this.runCommand("git", fetchArgs, { cwd: targetDir });
		const localHead = await this.runCommandCapture("git", ["rev-parse", "HEAD"], {
			cwd: targetDir,
			timeoutMs: NETWORK_TIMEOUT_MS,
		});
		const commitRef = `${ref}^{commit}`;
		const targetHead = await this.runCommandCapture("git", ["rev-parse", commitRef], {
			cwd: targetDir,
			timeoutMs: NETWORK_TIMEOUT_MS,
		});
		const markerPath = this.getGitUpdateMarkerPath(targetDir);
		if (localHead.trim() === targetHead.trim()) {
			if (existsSync(markerPath)) await this.cleanAndInstallGitDependencies(targetDir, markerPath);
			else await this.repairMissingGitDependencies(targetDir);
			return;
		}
		writeFileSync(markerPath, "", "utf8");
		await this.runCommand("git", ["reset", "--hard", commitRef], { cwd: targetDir });
		await this.cleanAndInstallGitDependencies(targetDir, markerPath);
	}

	async cleanAndInstallGitDependencies(targetDir, markerPath) {
		try {
			await this.runCommand("git", ["clean", "-fdx"], { cwd: targetDir });
		} catch (error) {
			await this.repairMissingGitDependencies(targetDir).catch(() => {});
			throw error;
		}
		if (existsSync(join(targetDir, "package.json"))) {
			await this.runNpmCommand(this.getGitDependencyInstallArgs(), { cwd: targetDir });
		}
		rmSync(markerPath, { force: true });
	}

	hasMissingGitDependencies(targetDir) {
		const packageJsonPath = join(targetDir, "package.json");
		if (!existsSync(packageJsonPath)) return false;
		try {
			const manifest = JSON.parse(stripBom(readFileSync(packageJsonPath, "utf8")));
			if (!manifest.dependencies || typeof manifest.dependencies !== "object" || Array.isArray(manifest.dependencies)) {
				return false;
			}
			const nodeModulesDir = resolvePath(targetDir, "node_modules");
			return Object.keys(manifest.dependencies).some((name) => {
				const dependencyPath = resolvePath(nodeModulesDir, name);
				if (!dependencyPath.startsWith(`${nodeModulesDir}${sep}`)) return false;
				return !existsSync(dependencyPath);
			});
		} catch {
			return false;
		}
	}

	async repairMissingGitDependencies(targetDir) {
		if (!this.hasMissingGitDependencies(targetDir)) return;
		await this.runNpmCommand(this.getGitDependencyInstallArgs(), { cwd: targetDir });
	}

	removeGit(source, scope) {
		const targetDir = this.getGitInstallPath(source, scope);
		rmSync(targetDir, { recursive: true, force: true });
		rmSync(this.getGitUpdateMarkerPath(targetDir), { force: true });
		this.pruneEmptyGitParents(targetDir, this.getGitInstallRoot(scope));
	}

	pruneEmptyGitParents(targetDir, installRoot) {
		if (!installRoot) return;
		const resolvedRoot = resolvePath(installRoot);
		let current = dirname(targetDir);
		while (current.startsWith(resolvedRoot) && current !== resolvedRoot) {
			if (!existsSync(current)) {
				current = dirname(current);
				continue;
			}
			if (readdirSync(current).length > 0) break;
			try {
				rmSync(current, { recursive: true, force: true });
			} catch {
				break;
			}
			current = dirname(current);
		}
	}

	async getLocalGitUpdateTarget(installedPath) {
		try {
			const upstream = await this.runCommandCapture("git", ["rev-parse", "--abbrev-ref", "@{upstream}"], {
				cwd: installedPath,
				timeoutMs: NETWORK_TIMEOUT_MS,
			});
			const trimmed = upstream.trim();
			if (!trimmed.startsWith("origin/")) throw new Error(`Unsupported upstream remote: ${trimmed}`);
			const branch = trimmed.slice("origin/".length);
			if (!branch) throw new Error("Missing upstream branch name");
			const head = await this.runCommandCapture("git", ["rev-parse", "@{upstream}"], {
				cwd: installedPath,
				timeoutMs: NETWORK_TIMEOUT_MS,
			});
			return {
				ref: "@{upstream}",
				head,
				fetchArgs: ["fetch", "--prune", "--no-tags", "origin", `+refs/heads/${branch}:refs/remotes/origin/${branch}`],
			};
		} catch {
			await this.runCommand("git", ["remote", "set-head", "origin", "-a"], { cwd: installedPath }).catch(() => {});
			const head = await this.runCommandCapture("git", ["rev-parse", "origin/HEAD"], {
				cwd: installedPath,
				timeoutMs: NETWORK_TIMEOUT_MS,
			});
			const originHeadRef = await this.runCommandCapture("git", ["symbolic-ref", "refs/remotes/origin/HEAD"], {
				cwd: installedPath,
				timeoutMs: NETWORK_TIMEOUT_MS,
			}).catch(() => "");
			const branch = originHeadRef.trim().replace(/^refs\/remotes\/origin\//, "");
			if (branch) {
				return {
					ref: "origin/HEAD",
					head,
					fetchArgs: ["fetch", "--prune", "--no-tags", "origin", `+refs/heads/${branch}:refs/remotes/origin/${branch}`],
				};
			}
			return {
				ref: "origin/HEAD",
				head,
				fetchArgs: ["fetch", "--prune", "--no-tags", "origin", "+HEAD:refs/remotes/origin/HEAD"],
			};
		}
	}

	async getGitUpstreamRef(installedPath) {
		try {
			const upstream = await this.runCommandCapture("git", ["rev-parse", "--abbrev-ref", "@{upstream}"], {
				cwd: installedPath,
				timeoutMs: NETWORK_TIMEOUT_MS,
			});
			const trimmed = upstream.trim();
			if (!trimmed.startsWith("origin/")) return undefined;
			const branch = trimmed.slice("origin/".length);
			return branch ? `refs/heads/${branch}` : undefined;
		} catch {
			return undefined;
		}
	}

	runGitRemoteCommand(installedPath, args) {
		return this.runCommandCapture("git", args, {
			cwd: installedPath,
			timeoutMs: NETWORK_TIMEOUT_MS,
			env: { GIT_TERMINAL_PROMPT: "0" },
		});
	}

	async getRemoteGitHead(installedPath) {
		const upstreamRef = await this.getGitUpstreamRef(installedPath);
		if (upstreamRef) {
			const remoteHead = await this.runGitRemoteCommand(installedPath, ["ls-remote", "origin", upstreamRef]);
			const match = remoteHead.match(/^([0-9a-f]{40})\s+/m);
			if (match?.[1]) return match[1];
		}
		const remoteHead = await this.runGitRemoteCommand(installedPath, ["ls-remote", "origin", "HEAD"]);
		const match = remoteHead.match(/^([0-9a-f]{40})\s+HEAD$/m);
		if (!match?.[1]) throw new Error("Failed to determine remote HEAD");
		return match[1];
	}

	async gitHasAvailableUpdate(installedPath) {
		if (offline()) return false;
		try {
			const localHead = await this.runCommandCapture("git", ["rev-parse", "HEAD"], {
				cwd: installedPath,
				timeoutMs: NETWORK_TIMEOUT_MS,
			});
			const remoteHead = await this.getRemoteGitHead(installedPath);
			return localHead.trim() !== remoteHead.trim();
		} catch {
			return false;
		}
	}

	getInstalledNpmVersion(installedPath) {
		const packageJsonPath = join(installedPath, "package.json");
		if (!existsSync(packageJsonPath)) return undefined;
		try {
			return JSON.parse(stripBom(readFileSync(packageJsonPath, "utf8"))).version;
		} catch {
			return undefined;
		}
	}

	async getLatestNpmVersion(packageSpec, range) {
		const npm = this.#npmCommand();
		const stdout = await this.runCommandCapture(
			npm.command,
			[...npm.args, "view", packageSpec, "version", "--json"],
			{ cwd: this.cwd, timeoutMs: NETWORK_TIMEOUT_MS },
		);
		const raw = stdout.trim();
		if (!raw) throw new Error("Empty response from npm view");
		const parsed = JSON.parse(raw);
		if (typeof parsed === "string") return parsed;
		if (Array.isArray(parsed)) {
			const versions = parsed.filter((value) => typeof value === "string" && value.length > 0);
			const latest = range ? maxSatisfying(versions, range) : [...versions].sort((a, b) => (gt(a, b) ? -1 : 1))[0];
			if (latest) return latest;
		}
		throw new Error("Unexpected response from npm view");
	}

	#managedNpmPath(source, scope) {
		const root = this.getNpmInstallRoot(scope, false);
		return join(root, "node_modules", source.name);
	}

	async installedNpmMatchesConfiguredVersion(source, installedPath) {
		const installedVersion = this.getInstalledNpmVersion(installedPath);
		if (!installedVersion) return false;
		return source.range ? satisfies(installedVersion, source.range) : true;
	}

	async npmHasAvailableUpdate(source, installedPath) {
		if (offline()) return false;
		const installedVersion = this.getInstalledNpmVersion(installedPath);
		if (!installedVersion) return false;
		try {
			const targetVersion = await this.getLatestNpmVersion(source.version ? source.spec : source.name, source.range);
			return gt(targetVersion, installedVersion);
		} catch {
			return false;
		}
	}

	async shouldUpdateNpmSource(source, scope) {
		const installedPath = this.#managedNpmPath(source, scope);
		const installedVersion = existsSync(installedPath) ? this.getInstalledNpmVersion(installedPath) : undefined;
		if (!installedVersion) return true;
		try {
			const targetVersion = await this.getLatestNpmVersion(source.version ? source.spec : source.name, source.range);
			return gt(targetVersion, installedVersion);
		} catch {
			return true;
		}
	}

	async update(source) {
		const identity = source ? this.getPackageIdentity(source) : undefined;
		let matched = false;
		const updateSources = [];
		for (const pkg of this.#globalPackages()) {
			const sourceStr = this.#sourceString(pkg);
			if (identity && this.getPackageIdentity(sourceStr, "user") !== identity) continue;
			matched = true;
			updateSources.push({ source: sourceStr, scope: "user" });
		}
		for (const pkg of this.#projectPackages()) {
			const sourceStr = this.#sourceString(pkg);
			if (identity && this.getPackageIdentity(sourceStr, "project") !== identity) continue;
			matched = true;
			updateSources.push({ source: sourceStr, scope: "project" });
		}
		if (source && !matched) {
			const suggestion = this.findSuggestedConfiguredSource(source, [...this.#globalPackages(), ...this.#projectPackages()]);
			throw new Error(
				suggestion
					? `No matching package found for ${source}. Did you mean ${suggestion}?`
					: `No matching package found for ${source}`,
			);
		}
		await this.updateConfiguredSources(updateSources);
	}

	async updateConfiguredSources(sources) {
		if (offline() || sources.length === 0) return;
		const npmCandidates = [];
		const gitCandidates = [];
		for (const entry of sources) {
			const parsed = this.parseSource(entry.source);
			if (parsed.type === "npm") {
				if (!parsed.pinned) npmCandidates.push({ ...entry, parsed });
			} else if (parsed.type === "git") {
				gitCandidates.push({ ...entry, parsed });
			}
		}
		const npmChecks = await this.runWithConcurrency(
			npmCandidates.map((entry) => async () => ({
				entry,
				shouldUpdate: await this.shouldUpdateNpmSource(entry.parsed, entry.scope),
			})),
			UPDATE_CHECK_CONCURRENCY,
		);
		const user = [];
		const project = [];
		for (const result of npmChecks) {
			if (!result.shouldUpdate) continue;
			(result.entry.scope === "user" ? user : project).push(result.entry);
		}
		const tasks = [];
		if (user.length > 0) tasks.push(this.updateNpmBatch(user, "user"));
		if (project.length > 0) tasks.push(this.updateNpmBatch(project, "project"));
		if (gitCandidates.length > 0) {
			tasks.push(
				this.runWithConcurrency(
					gitCandidates.map(
						(entry) => async () =>
							this.#progress("update", entry.source, `Updating ${entry.source}...`, async () =>
								this.updateGit(entry.parsed, entry.scope),
							),
					),
					GIT_UPDATE_CONCURRENCY,
				),
			);
		}
		await Promise.all(tasks);
	}

	async updateNpmBatch(sources, scope) {
		const specs = sources.map((entry) => (entry.parsed.version ? entry.parsed.spec : `${entry.parsed.name}@latest`));
		const sourceLabel = sources.length === 1 ? sources[0].source : `${scope} npm packages`;
		const message = sources.length === 1 ? `Updating ${sources[0].source}...` : `Updating ${scope} npm packages...`;
		await this.#progress("update", sourceLabel, message, async () => {
			const installRoot = this.getNpmInstallRoot(scope, false);
			this.ensureNpmProject(installRoot);
			await this.runNpmCommand(this.getNpmInstallArgs(specs, installRoot));
		});
	}

	async checkForAvailableUpdates() {
		if (offline()) return [];
		const all = [];
		for (const pkg of this.#projectPackages()) all.push({ pkg, scope: "project" });
		for (const pkg of this.#globalPackages()) all.push({ pkg, scope: "user" });
		const checks = this.dedupePackages(all)
			.filter((entry) => entry.scope !== "temporary")
			.map((entry) => async () => {
				const source = this.#sourceString(entry.pkg);
				const parsed = this.parseSource(source);
				if (parsed.type === "local" || parsed.pinned) return undefined;
				if (parsed.type === "npm") {
					const installedPath = this.getNpmInstallPath(parsed, entry.scope);
					if (!existsSync(installedPath)) return undefined;
					if (!(await this.npmHasAvailableUpdate(parsed, installedPath))) return undefined;
					return { source, displayName: parsed.name, type: "npm", scope: entry.scope };
				}
				const installedPath = this.getGitInstallPath(parsed, entry.scope);
				if (!existsSync(installedPath)) return undefined;
				if (!(await this.gitHasAvailableUpdate(installedPath))) return undefined;
				return { source, displayName: `${parsed.host}/${parsed.path}`, type: "git", scope: entry.scope };
			});
		const results = await this.runWithConcurrency(checks, UPDATE_CHECK_CONCURRENCY);
		return results.filter((result) => result !== undefined);
	}

	dedupePackages(packages) {
		const result = [];
		const seen = new Map();
		for (const entry of packages) {
			const identity = this.getPackageIdentity(this.#sourceString(entry.pkg), entry.scope);
			const index = seen.get(identity);
			if (index === undefined) {
				seen.set(identity, result.length);
				result.push(entry);
				continue;
			}
			const existing = result[index];
			if (existing?.scope === "project" && entry.scope === "user") {
				if (typeof existing.pkg === "object" && existing.pkg.autoload === false) result.push(entry);
			} else if (entry.scope === "project") {
				result[index] = entry;
			}
		}
		return result;
	}

	async runWithConcurrency(tasks, limit) {
		if (tasks.length === 0) return [];
		const results = new Array(tasks.length);
		let next = 0;
		const workers = Array.from({ length: Math.max(1, Math.min(limit, tasks.length)) }, async () => {
			while (true) {
				const index = next++;
				if (index >= tasks.length) return;
				results[index] = await tasks[index]();
			}
		});
		await Promise.all(workers);
		return results;
	}

	findSuggestedConfiguredSource(source, configuredPackages) {
		const trimmedSource = source.trim();
		const suggestions = new Set();
		for (const pkg of configuredPackages) {
			const sourceStr = this.#sourceString(pkg);
			const parsed = this.parseSource(sourceStr);
			if (parsed.type === "npm") {
				if (trimmedSource === parsed.name || trimmedSource === parsed.spec) suggestions.add(sourceStr);
				continue;
			}
			if (parsed.type === "git") {
				const shorthand = `${parsed.host}/${parsed.path}`;
				const shorthandWithRef = parsed.ref ? `${shorthand}@${parsed.ref}` : undefined;
				if (trimmedSource === shorthand || (shorthandWithRef && trimmedSource === shorthandWithRef)) {
					suggestions.add(sourceStr);
				}
			}
		}
		return suggestions.values().next().value;
	}

	addSourceToSettings(source, options = {}) {
		const scope = options.local ? "project" : "user";
		const result = invoke({ op: "editSourceSettings", ...this.#base({ source, scope, remove: false }) });
		if (scope === "project") this.settingsManager.setProject(result.settings);
		else this.settingsManager.setGlobal(result.settings);
		return result.changed;
	}

	removeSourceFromSettings(source, options = {}) {
		const scope = options.local ? "project" : "user";
		const result = invoke({ op: "editSourceSettings", ...this.#base({ source, scope, remove: true }) });
		if (scope === "project") this.settingsManager.setProject(result.settings);
		else this.settingsManager.setGlobal(result.settings);
		return result.changed;
	}

	runCommandSync(command, args) {
		const result = spawnSync(command, args, { encoding: "utf8" });
		if (result.status !== 0) throw new Error(result.stderr || `command failed: ${command}`);
		return result.stdout.trim();
	}

	async runCommand(command, args, options = {}) {
		const result = spawnSync(command, args, { cwd: options.cwd, encoding: "utf8" });
		if (result.status !== 0) throw new Error((result.stderr || "").trim() || `command failed: ${command}`);
	}

	spawnCaptureCommand(command, args, options = {}) {
		return spawn(command, args, { cwd: options.cwd, env: options.env, stdio: ["ignore", "pipe", "pipe"] });
	}

	runCommandCapture(command, args, options = {}) {
		const child = this.spawnCaptureCommand(command, args, options);
		return new Promise((resolve, reject) => {
			let stdout = "";
			let stderr = "";
			let settled = false;
			const timer = setTimeout(() => {
				if (settled) return;
				settled = true;
				child.kill();
				reject(new Error(`Command timed out: ${command}`));
			}, options.timeoutMs ?? NETWORK_TIMEOUT_MS);
			child.stdout?.on("data", (chunk) => {
				stdout += chunk;
			});
			child.stderr?.on("data", (chunk) => {
				stderr += chunk;
			});
			child.on("error", (error) => {
				if (settled) return;
				settled = true;
				clearTimeout(timer);
				reject(error);
			});
			child.on("close", (code) => {
				if (settled) return;
				settled = true;
				clearTimeout(timer);
				if (code === 0) resolve(stdout.trim());
				else reject(new Error(stderr.trim() || `command failed with code ${code}: ${command}`));
			});
		});
	}
}
