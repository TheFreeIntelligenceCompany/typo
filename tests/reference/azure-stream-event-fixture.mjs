import assert from "node:assert/strict";
import { writeFileSync } from "node:fs";
import { getModel, stream } from "@earendil-works/pi-ai";

export default pi => pi.on("session_start", async () => {
    const model = { ...getModel("azure-openai-responses", "gpt-4o-mini"), baseUrl: "http://127.0.0.1:1" };
    const context = { messages: [{ role: "user", content: "hi", timestamp: 1 }] };
    const fixture = [
        { type: "response.created", sequence_number: 0, response: { id: "resp_azure" } },
        { type: "response.completed", sequence_number: 1, response: { id: "resp_azure", status: "completed" } },
    ];
    const ids = [];
    for (const mutate of [false, true]) {
        const received = [];
        let calls = 0;
        const result = await stream(model, context, {
            apiKey: "fixture",
            fetch: async () => {
                calls++;
                const body = fixture.map(event => `data: ${JSON.stringify(event)}\n\n`).join("");
                return new Response(body, { headers: { "content-type": "text/event-stream" } });
            },
            onProviderStreamEvent: async (event, eventModel) => {
                await Promise.resolve();
                assert.deepEqual(eventModel, model);
                received.push(structuredClone(event));
                if (mutate) event.response.id = "resp_hook";
            },
        }).result();
        assert.equal(calls, 1);
        assert.deepEqual(received, fixture);
        assert.equal(result.stopReason, "stop");
        ids.push(result.responseId);
    }
    writeFileSync("results.json", JSON.stringify(ids));
});
