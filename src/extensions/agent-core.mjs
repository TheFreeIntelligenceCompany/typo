// Extension-facing tool callback API from Pi 1.0.0, packages/agent/src/agent-loop.ts (MIT).
// The extension host supplies the same argument validator used by its pi-ai module.
function failedToolResult(message) {
    return {content: [{type: "text", text: message}], details: {}};
}

export async function runToolCall(toolCall, options) {
    const {assistantMessage, context, signal} = options;
    const fail = message => ({toolCall, isError: true, result: failedToolResult(message)});
    const tool = (options.tools ?? context.tools ?? []).find(candidate => candidate.name === toolCall.name);
    if (!tool) return fail(`Tool ${toolCall.name} not found`);

    let args;
    try {
        const raw = tool.prepareArguments ? tool.prepareArguments(toolCall.arguments) : toolCall.arguments;
        args = validateToolArguments(tool, raw === toolCall.arguments ? toolCall : {...toolCall, arguments: raw});
        if (options.beforeToolCall) {
            const decision = await options.beforeToolCall({assistantMessage, toolCall, args, context}, signal);
            if (signal?.aborted) return fail("Operation aborted");
            if (decision?.block) {
                const outcome = fail(decision.reason || "Tool execution was blocked");
                if (decision.terminate === true) outcome.result.terminate = true;
                return outcome;
            }
        }
        if (signal?.aborted) return fail("Operation aborted");
    } catch (error) {
        return fail(error instanceof Error ? error.message : String(error));
    }

    const updates = [];
    const onUpdate = options.onUpdate ?? (() => {});
    let acceptingUpdates = true;
    let result, isError;
    try {
        result = await tool.execute(toolCall.id, args, signal, partial => {
            if (acceptingUpdates) updates.push(Promise.resolve(onUpdate(partial)));
        });
        acceptingUpdates = false;
        await Promise.all(updates);
        isError = result.isError === true;
    } catch (error) {
        acceptingUpdates = false;
        await Promise.all(updates);
        result = failedToolResult(error instanceof Error ? error.message : String(error));
        isError = true;
    }
    if (options.afterToolCall) {
        try {
            const patch = await options.afterToolCall({assistantMessage, toolCall, args, result, isError, context}, signal);
            if (patch) {
                const structured = patch.structuredContent ?? (patch.content ? undefined : result.structuredContent);
                result = {...result, content: patch.content ?? result.content, details: patch.details ?? result.details,
                          usage: patch.usage ?? result.usage, terminate: patch.terminate ?? result.terminate};
                if (structured === undefined) delete result.structuredContent;
                else result.structuredContent = structured;
                isError = patch.isError ?? isError;
            }
        } catch (error) {
            return fail(error instanceof Error ? error.message : String(error));
        }
    }
    return {toolCall, result, isError};
}
