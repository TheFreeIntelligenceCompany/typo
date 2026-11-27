// Turn native provider deltas into snapshots for Pi's extension stream API.
export function publishModelDelta(stream, state, event, args, signatureInPartial, toolCall) {
    if (event.partial) {
        state.partial = structuredClone(event.partial);
        stream.push(event);
        return;
    }
    const partial = state.partial;
    if (!partial || !Number.isInteger(event.contentIndex)) return;
    const index = event.contentIndex;
    const content = partial.content;
    if (event.type === "text_start") content[index] = {type:"text", text:event.content ?? ""};
    if (event.type === "thinking_start") content[index] = {type:"thinking", thinking:event.content ?? ""};
    if (event.type === "toolcall_start") {
        content[index] = {type:"toolCall", id:event.id, name:event.toolName, arguments:{}};
    }
    const block = content[index];
    if (block) {
        switch (event.type) {
            case "text_delta": block.text += event.delta; break;
            case "text_end":
                block.text = event.content;
                if (event.contentSignature !== undefined) block.textSignature = event.contentSignature;
                break;
            case "thinking_delta": block.thinking += event.delta; break;
            case "thinking_end":
                block.thinking = event.content;
                if (event.contentSignature !== undefined) block.thinkingSignature = event.contentSignature;
                if (event.redacted !== undefined) block.redacted = event.redacted;
                break;
            case "toolcall_delta":
                if (toolCall !== undefined) content[index] = toolCall;
                else if (args !== undefined) block.arguments = args;
                break;
            case "toolcall_end":
                content[index] = event.toolCall;
                break;
        }
    }
    if (signatureInPartial && event.contentSignature !== undefined) delete event.contentSignature;
    stream.push({...event, partial:structuredClone(partial)});
}
