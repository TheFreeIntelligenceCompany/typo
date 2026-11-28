import {appendFileSync, existsSync, writeFileSync} from "node:fs";
import {setTimeout as sleep} from "node:timers/promises";
export default function extension(pi) {
    const dump = (label) => {
        const tools = pi.getAllTools().map((tool) => ({
            name: tool.name,
            description: tool.description,
            exposure: tool.exposure,
            ...(tool.namespace ? {namespace: tool.namespace} : {}),
            ...(tool.annotations ? {annotations: tool.annotations} : {}),
        }));
        appendFileSync(process.env.MCP_OBSERVE, JSON.stringify({label, active: pi.getActiveTools(), tools}) + "\n");
    };
    let starts = 0;
    const steps = (process.env.MCP_PHASE_STEPS ?? "").split(",").filter(Boolean);
    pi.on("before_agent_start", async () => {
        dump("before_agent_start");
        if (starts > 0 && starts <= steps.length) {
            writeFileSync(process.env.MCP_PHASE, steps[starts - 1]);
            await sleep(250);
        }
        starts++;
    });
    let ends = 0;
    pi.on("session_start", () => dump("session_start"));
    const waitForTool = async (label, target, hold) => {
        const started = Date.now();
        const deadline = started + Number(process.env.MCP_WAIT_TIMEOUT ?? 15000);
        let found = pi.getAllTools().some((tool) => tool.name === target);
        while (!found) {
            if (Date.now() >= deadline) break;
            await sleep(10);
            found = pi.getAllTools().some((tool) => tool.name === target);
        }
        appendFileSync(process.env.MCP_OBSERVE, JSON.stringify({
            label, tool: target, found, held: hold,
            waitedMs: Date.now() - started,
            tools: pi.getAllTools().map((tool) => tool.name),
        }) + "\n");
        return found;
    };
    pi.on("agent_end", async () => {
        dump("agent_end");
        const first = ends === 0;
        ends++;
        // Observe the catalog before releasing the initialize, then let it
        // finish while this hook (or the idle RPC session) is still waiting.
        if (first && process.env.MCP_RELEASE_FILE) {
            writeFileSync(process.env.MCP_RELEASE_FILE, "release");
        }
        if (first && process.env.MCP_WAIT_READY) {
            const deadline = Date.now() + Number(process.env.MCP_WAIT_TIMEOUT ?? 15000);
            while (!existsSync(process.env.MCP_WAIT_READY)) {
                if (Date.now() >= deadline) break;
                await sleep(10);
            }
        }
        if (first && process.env.MCP_WAIT_TOOL) {
            await waitForTool("agent_end_wait", process.env.MCP_WAIT_TOOL, true);
        }
        if (first && process.env.MCP_IDLE_WAIT_TOOL) {
            // Do not hold the hook: observe the catalog while the RPC session
            // is idle instead.
            void waitForTool("idle_wait", process.env.MCP_IDLE_WAIT_TOOL, false);
        }
        if (first && process.env.MCP_TURN_DELAY) await sleep(Number(process.env.MCP_TURN_DELAY));
    });
}
