import { runCases, tasks } from "./record.mjs";
import fs from "node:fs";

await import("./test/body.ts");
const log = await runCases();
fs.writeFileSync(
	process.argv[2] || "/tmp/stdin-buffer-trace.json",
	JSON.stringify(
		{
			tasks: tasks.map((task) => ({
				index: task.index,
				title: task.title,
				fullName: task.fullName,
				startedAt: task.startedAt,
				finishedAt: task.finishedAt,
			})),
			log,
		},
		null,
		2,
	),
);
console.log("cases", tasks.length, "log", log.length);
