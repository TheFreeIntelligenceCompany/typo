/**
 * Loads the pinned plan-mode utility suite as an extension.
 *
 * `PLAN_PROBE_OUT` receives the JSON result. The module is loaded through the
 * host's normal `-e` extension path: official Pi evaluates it with Bun, and the
 * Rust host strips the TypeScript types and evaluates it with Node.
 *
 * The test file and the three plan-mode assets are copied from the pinned Pi
 * checkout by `tests/reference/plan-mode-suite.py`. Only the test's vitest
 * import is changed (to `../vitest-shim.ts`). This loader does not import or
 * call any Rust module.
 */
import fs from "node:fs";
import "./test/plan-mode-utils.test.ts";
import { cases, expect } from "./vitest-shim.ts";

let control: { passed: boolean; error?: string } = { passed: false };
try {
	expect("probe-control").toBe("deliberately-different");
	control = { passed: false, error: "the shim accepted a known-wrong expectation" };
} catch (error) {
	control = { passed: true, error: String((error as any)?.message ?? error) };
}

export default function planModeProbe(pi: any): void {
	const out = process.env.PLAN_PROBE_OUT;
	if (!out) throw new Error("PLAN_PROBE_OUT is required");
	fs.writeFileSync(
		out,
		JSON.stringify(
			{
				host: process.env.PLAN_PROBE_HOST ?? "unknown",
				count: cases.length,
				passed: cases.filter((row) => row.status === "passed").length,
				failed: cases.filter((row) => row.status === "failed").length,
				control,
				cases,
			},
			null,
			2,
		) + "\n",
	);
	pi.registerCommand("plan-utils-probe", {
		description: "No-op command that marks the plan-mode utility probe as loaded.",
		handler: async () => {},
	});
}
