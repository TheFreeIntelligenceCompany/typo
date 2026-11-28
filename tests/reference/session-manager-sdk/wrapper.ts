import {writeFileSync} from "node:fs";
import * as sdk from "@earendil-works/pi-coding-agent";
import {blockedTitles} from "./work/blocked.ts";
import {run, skipTests} from "./work/harness.ts";

// Record that the suite runs against the host's public SDK class, not a copy.
function probeHost() {
    const names = [
        "SessionManager",
        "buildContextEntries",
        "buildSessionProjection",
        "buildSessionContext",
        "loadEntriesFromFile",
        "findMostRecentSession",
    ];
    const exports = Object.fromEntries(names.map((name) => [name, typeof (sdk as any)[name]]));

    let probe: Record<string, unknown> | undefined;
    if (typeof (sdk as any).SessionManager === "function") {
        const session = (sdk as any).SessionManager.inMemory("/tmp/pi-session-manager-probe");
        const firstId = session.appendMessage({role: "user", content: "probe", timestamp: 1});
        session.appendThinkingLevelChange("high");
        session.appendMessage({
            role: "assistant",
            content: [{type: "text", text: "reply"}],
            api: "anthropic-messages",
            provider: "anthropic",
            model: "test",
            usage: {
                input: 1,
                output: 1,
                cacheRead: 0,
                cacheWrite: 0,
                totalTokens: 2,
                cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0},
            },
            stopReason: "stop",
            timestamp: 2,
        });
        probe = {
            isClass: typeof (sdk as any).SessionManager === "function",
            isPersisted: session.isPersisted(),
            cwd: session.getCwd(),
            firstIdType: typeof firstId,
            leafId: session.getLeafId(),
            entryTypes: session.getEntries().map((entry: {type: string}) => entry.type),
            treeRoots: session.getTree().length,
            branchLength: session.getBranch(firstId).length,
            contextRoles: session.buildSessionContext().messages.map((message: {role: string}) => message.role),
        };
    }
    return {exports, probe};
}

export default function (pi: any) {
    pi.registerCommand("sm-suite", {
        description: "Run the pinned session-manager SDK suites",
        handler: async () => {
            const reportPath = process.env.PI_SM_REPORT;
            try {
                const provenance = probeHost();
                skipTests(blockedTitles);
                await import("./work/suite.ts");
                await import("./work/supplemental.ts");
                const report = await run();
                writeFileSync(reportPath!, JSON.stringify({...report, provenance}, null, 2));
            } catch (error) {
                writeFileSync(
                    reportPath!,
                    JSON.stringify(
                        {fatal: error instanceof Error ? `${error.message}\n${error.stack ?? ""}` : String(error)},
                        null,
                        2,
                    ),
                );
            }
        },
    });
}
