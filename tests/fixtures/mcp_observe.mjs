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
    pi.on("agent_end", async () => {
        dump("agent_end");
        ends++;
        if (ends === 1 && process.env.MCP_WAIT_READY) {
            const deadline = Date.now() + Number(process.env.MCP_WAIT_TIMEOUT ?? 15000);
            while (!existsSync(process.env.MCP_WAIT_READY)) {
                if (Date.now() >= deadline) break;
                await sleep(10);
            }
        }
        if (ends === 1 && process.env.MCP_WAIT_TOOL) {
            const deadline = Date.now() + Number(process.env.MCP_WAIT_TIMEOUT ?? 15000);
            while (!pi.getAllTools().some((tool) => tool.name === process.env.MCP_WAIT_TOOL)) {
                if (Date.now() >= deadline) break;
                await sleep(10);
            }
        }
        if (ends === 1 && process.env.MCP_TURN_DELAY) await sleep(Number(process.env.MCP_TURN_DELAY));
    });
}
