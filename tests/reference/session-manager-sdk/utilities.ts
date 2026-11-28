import {readFileSync} from "node:fs";

export function userMsg(text: string) {
    return {role: "user" as const, content: text, timestamp: Date.now()};
}

export function assistantMsg(text: string) {
    return {
        role: "assistant" as const,
        content: [{type: "text" as const, text}],
        api: "anthropic-messages" as const,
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
        stopReason: "stop" as const,
        timestamp: Date.now(),
    };
}

export function readSessionFileRoles(file: string): string[] {
    return readFileSync(file, "utf-8")
        .trim()
        .split("\n")
        .map((line) => {
            const record = JSON.parse(line);
            return record.message?.role ?? record.type;
        });
}
