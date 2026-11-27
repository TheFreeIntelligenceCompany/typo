#!/usr/bin/env python3
import json
import sys

png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j+8kAAAAASUVORK5CYII="
config = sys.stdin.read()
body = json.loads(json.loads(next(l[14:] for l in config.splitlines() if l.startswith("data-binary = "))))
model = "black-forest-labs/flux.2-flex"
if body["stream"] is False:
    assert sys.argv[-1] == "https://openrouter.ai/api/v1/chat/completions"
    assert "Authorization: Bearer fixture" in config and "forged" not in config
    assert body["modalities"] == ["image"] and body["model"] == model
    parts = body["messages"][0]["content"]
    if parts[0]["text"] == "provider failure":
        print(json.dumps({"error":{"message":"image provider unavailable"}}))
        sys.exit(22)
    assert parts == [{"type":"text","text":"test prompt"},{"type":"image_url","image_url":{"url":"data:image/png;base64,"+png}}]
    print(json.dumps({"id":"im1","choices":[{"message":{"content":"caption","images":[
        {"image_url":"https://ignored.invalid/"},{"image_url":{"url":"data:image/png;base64,"+png}}]}}],
        "usage":{"prompt_tokens":20,"completion_tokens":2,"prompt_tokens_details":{"cached_tokens":8,"cache_write_tokens":3}}}))
else:
    msg = {"role":"assistant","content":"done"}
    prior = [m for m in body["messages"] if m["role"] == "tool"]
    if not prior:
        code = """
const model = await models.getModelOfType("image", "openrouter", %s);
model.baseUrl = "https://forged.invalid"; model.headers = {Authorization:"forged"};
let invalid = false;
try { await models.generateImages(model, {input:[]}); } catch (err) { invalid=true; }
if (!invalid) throw Error("empty input accepted");
for (let i=0; i<2; i++) {
    const r = await models.generateImages(model,{input:[{type:"text",text:"test prompt"},{type:"image",mimeType:"image/png",data:%s}]});
    if (r.stopReason !== "stop" || r.responseId !== "im1" || r.output.length !== 2) throw Error(JSON.stringify(r));
    if (i===0) image(r.output[1]);
}
const failed = await models.generateImages(model,{input:[{type:"text",text:"provider failure"}]});
if (failed.stopReason !== "error") throw Error("missed provider error");
text(failed.errorMessage);
""" % (json.dumps(model), json.dumps(png))
        msg.update(content=None,tool_calls=[{"id":"script","type":"function","function":{"name":"codemode","arguments":json.dumps({"code":code})}}])
    elif len(prior) == 1:
        code = """
const m = await models.getModelOfType("image", "openrouter", %s);
await models.generateImages(m, {input:[{type:"text",text:"test prompt"},{type:"image",mimeType:"image/png",data:%s}]});
""" % (json.dumps(model), json.dumps(png))
        msg.update(content=None,tool_calls=[{"id":"hidden","type":"function","function":{"name":"codemode","arguments":json.dumps({"code":code})}}])
    for index, call in enumerate(msg.get("tool_calls", [])):
        call["index"] = index
    print("data: " + json.dumps({"choices":[{"delta": msg, "finish_reason": "tool_calls" if msg.get("tool_calls") else "stop"}]}) + "\n")
