// Custom node:test reporter used by run-markdown-suite.mjs. It records one
// JSON event per test instead of TAP so the driver can keep per-case evidence.
import fs from "node:fs";

function errorDetails(error) {
    if (!error) return null;
    const details = { message: error.message, name: error.name };
    for (const key of ["code", "operator", "actual", "expected"]) {
        if (error[key] !== undefined) details[key] = error[key];
    }
    if (error.cause) details.cause = String(error.cause.message ?? error.cause);
    return details;
}

export default async function* reporter(source) {
    const output = process.env.PI_MARKDOWN_EVENTS;
    for await (const event of source) {
        if (event.type !== "test:pass" && event.type !== "test:fail") continue;
        const data = event.data;
        const record = {
            type: event.type,
            name: data.name,
            skipped: Boolean(data.skip || data.todo),
            nesting: data.nesting,
            line: data.line,
            column: data.column,
            kind: data.details?.type,
            error: errorDetails(data.details?.error),
        };
        fs.appendFileSync(output, JSON.stringify(record) + "\n");
    }
}
