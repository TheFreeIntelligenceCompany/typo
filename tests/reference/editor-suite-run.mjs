// Export every Editor command and observation made by the pinned upstream
// editor.test.ts. Run with:
//   node --import ./tests/reference/editor-suite-run.mjs
// from the isolated copy under target/editor-suite-upstream.
import { register } from "node:module";
import { writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const testFile = process.env.PI_EDITOR_SUITE_FILE ?? "./packages/tui/test/editor.test.ts";
const output = process.env.PI_EDITOR_SUITE_OUTPUT ?? "editor-suite-cases.json";

register("./editor-suite-hooks.mjs", import.meta.url);

const suite = {
	tests: [],
	current: null,
	events: [],
	record(event) {
		if (this.current) this.events.push({ ...event, at: event.at ?? this.now?.() ?? 0 });
	},
	now: () => 0,
};
globalThis.__editorSuite = suite;

await import(pathToFileURL(testFile).href);

function fakeTimers() {
	let now = 0;
	let nextId = 1;
	let installed = false;
	const timers = new Map();
	const realSetTimeout = globalThis.setTimeout;
	const realClearTimeout = globalThis.clearTimeout;
	const install = () => {
		if (installed) return;
		installed = true;
		globalThis.setTimeout = (callback, delay = 0, ...args) => {
			const id = nextId++;
			timers.set(id, { at: now + Number(delay), callback, args });
			return id;
		};
		globalThis.clearTimeout = (id) => timers.delete(id);
	};
	const uninstall = () => {
		if (!installed) return;
		installed = false;
		timers.clear();
		globalThis.setTimeout = realSetTimeout;
		globalThis.clearTimeout = realClearTimeout;
	};
	const tick = (milliseconds) => {
		const target = now + Number(milliseconds);
		globalThis.__editorSuite.record({ op: "fake_tick", milliseconds: Number(milliseconds), at: target });
		for (;;) {
			const due = [...timers]
				.filter(([, timer]) => timer.at <= target)
				.sort((left, right) => left[1].at - right[1].at || left[0] - right[0])[0];
			if (!due) break;
			const [id, timer] = due;
			timers.delete(id);
			now = timer.at;
			timer.callback(...timer.args);
		}
		now = target;
	};
	return { install, uninstall, tick, installed: () => installed, now: () => now };
}

const results = [];
for (const test of suite.tests) {
	suite.current = test.name;
	suite.events = [];
	const after = [];
	const clock = fakeTimers();
	const started = performance.now();
	suite.now = () => (clock.installed() ? clock.now() : performance.now() - started);
	const context = {
		after: (fn) => after.push(fn),
		mock: { timers: { enable: clock.install, tick: clock.tick } },
	};
	let error = null;
	try {
		await test.fn(context);
	} catch (failure) {
		error = String(failure?.stack ?? failure);
	}
	for (const fn of after) {
		try {
			await fn();
		} catch (failure) {
			error ??= String(failure?.stack ?? failure);
		}
	}
	clock.uninstall();
	results.push({ name: test.name, error, events: suite.events });
}
suite.current = null;

writeFileSync(output, `${JSON.stringify(results, null, 2)}\n`);
const failed = results.filter((result) => result.error);
console.log(`exported ${results.length} cases (${failed.length} failed) to ${output}`);
for (const failure of failed) {
	console.error(failure.name, "\n", failure.error);
}
process.exitCode = failed.length ? 1 : 0;
