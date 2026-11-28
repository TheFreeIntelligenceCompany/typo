// Minimal sequential replacement for node:test used by the editor-suite
// exporter. The upstream editor.test.ts is imported unchanged; this harness
// only collects describe/it callbacks so the exporter can run them in order
// and record the Editor object API calls each case makes.
const stack = [];

export function describe(name, fn) {
	stack.push(name);
	try {
		fn();
	} finally {
		stack.pop();
	}
}

export function it(name, fn) {
	globalThis.__editorSuite.tests.push({
		name: [...stack, name].join(" > "),
		fn,
	});
}
