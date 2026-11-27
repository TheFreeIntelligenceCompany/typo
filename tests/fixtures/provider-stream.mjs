// Implements the streamSimple interface used by Pi's custom-provider examples.
import {
    calculateCost, collapseSystemMessages, createAssistantMessageEventStream,
    getCurrentSystemPrompt, getCurrentTools,
} from "@earendil-works/pi-ai";

export default function extension(pi) {
    pi.registerProvider("scripted", {
        api: "fixture-stream", baseUrl: "fixture://local", apiKey: "fixture-key",
        headers: {"X-Fixture":"configured"}, models: [{
            id:"demo", name:"Demo", reasoning:true, input:["text"],
            cost:{input:1,output:2,cacheRead:0,cacheWrite:0}, contextWindow:8192,maxTokens:512
        }],
        streamSimple(model, context, options) {
            const messages = collapseSystemMessages(context).messages;
            if (!getCurrentSystemPrompt(messages) || !getCurrentTools(messages).some(t=>t.name==="read")) throw Error("missing prompt or read tool");
            if (options.apiKey!=="fixture-key" || options.headers["X-Fixture"]!=="configured") throw Error("missing authentication options");
            const last = messages.at(-1);
            const text = typeof last.content==="string" ? last.content : last.content.map(b=>b.text).join("");
            if (text === "throw") throw Error("synchronous fixture failure");
            const stream = createAssistantMessageEventStream();
            const output = {role:"assistant", content:[], api:model.api, provider:model.provider, model:model.id,
                timestamp:Date.now(), usage:{input:10,output:4,cacheRead:0,cacheWrite:0,totalTokens:14,cost:{}},stopReason:"stop"};
            calculateCost(model,output.usage);
            (async()=>{
                stream.push({type:"start",partial:output});
                if (text === "tool") {
                    const call = {type:"toolCall",id:"read-one",name:"read",arguments:{}};
                    output.content.push(call);
                    stream.push({type:"toolcall_start",contentIndex:0,partial:output});
                    call.arguments={path:"note"};
                    stream.push({type:"toolcall_delta",contentIndex:0,delta:JSON.stringify(call.arguments),partial:output});
                    stream.push({type:"toolcall_end",contentIndex:0,toolCall:call,partial:output});
                    output.stopReason="toolUse";
                } else {
                    if (text === "show reasoning") {
                        output.content.push({type:"thinking",thinking:"fixture reasoning"});
                        stream.push({type:"thinking_start",contentIndex:0,partial:output});
                        stream.push({type:"thinking_delta",contentIndex:0,delta:"fixture reasoning",partial:output});
                        stream.push({type:"thinking_end",contentIndex:0,content:"fixture reasoning",partial:output});
                    }
                    const contentIndex = output.content.length;
                    const block = {type:"text",text:""};
                    output.content.push(block);
                    stream.push({type:"text_start",contentIndex,partial:output});
                    let delta = last.role === "toolResult" ? "Read " + text : "partial";
                    if (text === "check restored image") {
                        delta = messages.some(message=>Array.isArray(message.content) &&
                            message.content.some(block=>block.type==="image"))
                            ? "received image bytes"
                            : messages.some(message=>Array.isArray(message.content) &&
                                message.content.some(block=>block.text==="(image omitted: model does not support images)"))
                                ? "received image placeholder" : "missing image placeholder";
                    }
                    if (text === "which transport") delta = "request transport = " + options.transport;
                    block.text+=delta;
                    stream.push({type:"text_delta",contentIndex,delta,partial:output});
                    if (text === "cancel" || text === "error") {
                        if (text === "cancel" && !options.signal.aborted) await new Promise(resolve=>options.signal.addEventListener("abort",resolve,{once:true}));
                        output.stopReason = options.signal.aborted ? "aborted" : "error";
                        output.errorMessage = options.signal.aborted ? "fixture observed abort" : "provider reported failure";
                        stream.push({type:"error",reason:output.stopReason,error:output}); stream.end(); return;
                    }
                    stream.push({type:"text_end",contentIndex,content:block.text,partial:output});
                }
                stream.push({type:"done",reason:output.stopReason,message:output});
                stream.end();
            })();
            return stream;
        }
    });
}
