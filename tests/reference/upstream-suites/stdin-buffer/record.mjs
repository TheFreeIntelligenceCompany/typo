// Minimal node:test subset used to replay the pinned stdin-buffer suite while
// recording every buffer operation and emitted event. Cases run sequentially so
// timeout behavior is deterministic.
const tasks = [];
const stack = [];
const log = [];
let current = null;
const t0 = performance.now();

function now() {
	return performance.now() - t0;
}

export function rec(entry) {
	if (!current) return;
	log.push({ case: current.index, t: +now().toFixed(3), ...entry });
}

export function describe(title, fn) {
	const ctx = { title, hooks: [] };
	stack.push(ctx);
	try {
		fn();
	} finally {
		stack.pop();
	}
}

export function beforeEach(fn) {
	if (!stack.length) throw new Error("beforeEach outside describe");
	stack.at(-1).hooks.push(fn);
}

export function it(title, fn) {
	const ctxs = [...stack];
	tasks.push({
		index: tasks.length,
		title,
		fullName: [...ctxs.map((c) => c.title), title].join(" > "),
		hooks: ctxs.flatMap((c) => c.hooks),
		fn,
	});
}

export const test = it;

export async function runCases() {
	for (const task of tasks) {
		current = task;
		const ctx = {};
		const start = now();
		current.startedAt = start;
		for (const hook of task.hooks) await hook.call(ctx);
		await task.fn.call(ctx);
		current.finishedAt = now();
	}
	current = null;
	return log;
}

export { tasks };

// The suite's local `wait` helper is rewritten to call this hook. Recording the
// wait boundary lets the Rust replay advance timers only where the JavaScript
// event loop actually yielded; wall-clock pauses inside synchronous test bodies
// must not flush pending timeouts.
globalThis.__stdinWait = async (ms) => {
	rec({ op: "wait-start", ms: Number(ms) });
	await new Promise((resolve) => setTimeout(resolve, ms));
	rec({ op: "wait-end", ms: Number(ms) });
};
