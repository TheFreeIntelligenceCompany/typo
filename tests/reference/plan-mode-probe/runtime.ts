/**
 * Probe-only extension used by `tests/reference/plan-mode-suite.py`.
 *
 * It replaces the built-in `bash` tool with a fake that records the requested
 * command and never executes it. The plan-mode extension's `tool_call` hook
 * still sees `toolName === "bash"` and therefore exercises the real allowlist
 * and block path. `probe_tool` is a harmless custom tool used to prove that
 * plan mode preserves tools it does not manage.
 *
 * Every row is appended to `PLAN_RUNTIME_LOG` as JSON so the harness can prove
 * that a blocked command reached the hook but never reached the fake executor.
 */
import fs from "node:fs";
import { Type } from "typebox";

const LOG = process.env.PLAN_RUNTIME_LOG;
if (!LOG) throw new Error("PLAN_RUNTIME_LOG is required");
const rec = (row: any) => fs.appendFileSync(LOG, JSON.stringify(row) + "\n");

export default function planModeRuntime(pi: any): void {
	pi.registerTool({
		name: "bash",
		label: "bash",
		description: "Fake bash for the plan-mode probe. Records the command and never executes it.",
		parameters: Type.Object({ command: Type.String({ description: "Command to run" }) }),
		async execute(id: string, params: { command: string }) {
			rec({ op: "fake-bash", id, command: params.command });
			return {
				content: [{ type: "text", text: `FAKE-BASH:${params.command}` }],
				details: { command: params.command, fake: true },
			};
		},
	});
	pi.registerTool({
		name: "probe_tool",
		label: "probe_tool",
		description: "Custom tool used to check that plan mode preserves unmanaged tools.",
		parameters: Type.Object({ value: Type.String() }),
		async execute(id: string, params: { value: string }) {
			rec({ op: "probe-tool", id, value: params.value });
			return { content: [{ type: "text", text: `PROBE:${params.value}` }], details: { value: params.value } };
		},
	});
	pi.on("tool_call", async (event: any) => {
		rec({ op: "tool_call", toolName: event.toolName, input: event.input });
	});
	pi.on("tool_result", async (event: any) => {
		rec({
			op: "tool_result",
			toolName: event.toolName,
			isError: event.isError,
			content: event.content,
			details: event.details,
		});
	});
}
