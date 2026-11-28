import {appendFileSync} from "node:fs";
import {createAssistantMessageEventStream} from "@earendil-works/pi-ai";

export default function registerFollowupProvider(pi) {
    const url = process.env.FOLLOWUP_PROVIDER_URL;
    pi.registerProvider("local", {
        api: "fixture-custom", apiKey: "fixture", baseUrl: url,
        models: [{id: "small", name: "Small", contextWindow: 20000, maxTokens: 1024,
            input: ["text"], reasoning: false, cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0}}],
        streamSimple(model, context, options) {
            appendFileSync("custom-stream-started", "started\n");
            const stream = createAssistantMessageEventStream();
            const message = {
                role: "assistant", api: model.api, provider: model.provider, model: model.id,
                timestamp: Date.now(), content: [], stopReason: "stop",
                usage: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0, totalTokens: 0,
                    cost: {input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0}},
            };
            async function respond() {
                try {
                    const messages = [{role: "system", content: context.systemPrompt || ""}, ...context.messages];
                    const response = await fetch(url, {
                        method: "POST", body: JSON.stringify({messages}), signal: options.signal,
                    });
                    const [frame] = (await response.text()).split("\n");
                    const data = JSON.parse(frame.slice("data: ".length));
                    Object.assign(message.usage, {input: data.usage.prompt_tokens, output: data.usage.completion_tokens,
                        totalTokens: data.usage.total_tokens});
                    stream.push({type: "start", partial: message});
                    message.content.push({type: "text", text: data.choices[0].delta.content});
                    stream.push({type: "done", reason: "stop", message});
                } catch (error) {
                    message.stopReason = options.signal?.aborted ? "aborted" : "error";
                    message.errorMessage = String(error);
                    stream.push({type: "error", reason: message.stopReason, error: message});
                } finally {
                    stream.end();
                }
            }
            void respond();
            return stream;
        },
    });
}
