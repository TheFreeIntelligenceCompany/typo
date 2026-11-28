import { writeFileSync } from "node:fs";
import { run } from "./work/harness.ts";

export default function (pi: any) {
    pi.registerCommand("rl-suite", {
        description: "Run the pinned resource-loader SDK suite",
        handler: async () => {
            const reportPath = process.env.PI_RL_REPORT;
            try {
                await import("./work/suite.ts");
                const report = await run();
                writeFileSync(reportPath, JSON.stringify(report, null, 2));
            } catch (error) {
                writeFileSync(reportPath, JSON.stringify({
                    fatal: error instanceof Error ? `${error.message}\n${error.stack ?? ""}` : String(error),
                }, null, 2));
            }
        },
    });
}
