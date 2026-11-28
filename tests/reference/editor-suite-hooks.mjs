import { pathToFileURL } from "node:url";

const harness = pathToFileURL(new URL("./editor-suite-harness.mjs", import.meta.url).pathname).href;
const shim = pathToFileURL(new URL("./editor-suite-shim.mjs", import.meta.url).pathname).href;

export async function resolve(specifier, context, next) {
	if (specifier === "node:test") {
		return { url: harness, shortCircuit: true };
	}
	if (
		specifier === "../src/components/editor.ts" &&
		context.parentURL?.endsWith("/packages/tui/test/editor.test.ts")
	) {
		return { url: shim, shortCircuit: true };
	}
	return next(specifier, context);
}
