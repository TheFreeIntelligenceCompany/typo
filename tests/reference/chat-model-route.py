"""Probe the model object passed to the SDK and registry chat entry points."""
import argparse
import json
import os
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


class Recorder(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.routes.append((self.path, payload.get("model"), self.headers.get("Authorization"),
                                   self.headers.get("X-Route-Model"), self.headers.get("X-Route-Call")))
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        data = {"choices": [{"index": 0, "delta": {"role": "assistant", "content": "reply"}, "finish_reason": "stop"}]}
        self.wfile.write(f"data: {json.dumps(data)}\n\ndata: [DONE]\n\n".encode())


EXTENSION = '''
import {AssistantMessageEventStream, EventStream, stream, streamSimple} from "@earendil-works/pi-ai";
import {writeFileSync} from "node:fs";
export default pi => pi.on("session_start", async (_event, ctx) => {
    const catalog = ctx.modelRegistry.find("openai", "gpt-4.1");
    const model = {...catalog, id:"caller-supplied", api:"openai-completions",
        baseUrl:process.env.FIXTURE_URL + "/caller", headers:{"X-Route-Model":"$HEADER_FIXTURE"}};
    const context = {messages:[{role:"user", content:"check", timestamp:1}]};
    const results = [];
    for (const call of [
        () => stream(model, context, {apiKey:"per-operation",headers:{"X-Route-Call":"sdk"}}),
        () => streamSimple(model, context, {headers:{"X-Route-Call":"sdk-simple"}}),
        () => ctx.modelRegistry.stream(model, context, {headers:{"X-Route-Call":"registry"}}),
        () => ctx.modelRegistry.streamSimple(model, context, {headers:{"X-Route-Call":"registry-simple"}}),
        () => stream({...model, provider:"unlisted"}, context, {apiKey:"custom-key",headers:{"X-Route-Call":"custom"}}),
        () => ctx.modelRegistry.stream({...model, provider:"unlisted"}, context, {apiKey:"custom-key"}),
    ]) {
        const response = call();
        if (response.constructor !== AssistantMessageEventStream || !(response instanceof EventStream))
            throw Error("Unexpected SDK stream constructor for call " + results.length);
        const result = await response.result();
        results.push([result.api,result.model,result.stopReason,result.content?.[0]?.text ?? result.errorMessage]);
    }
    writeFileSync("observed.json", JSON.stringify(results));
});
'''


def probe(binary):
    with tempfile.TemporaryDirectory(prefix="pi-model-route-") as directory, \
            ThreadingHTTPServer(("127.0.0.1", 0), Recorder) as server:
        server.routes = []
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            root = Path(directory)
            base = f"http://127.0.0.1:{server.server_port}"
            provider = {"api":"openai-responses","baseUrl":base + "/catalog","apiKey":"registry-key",
                        "headers":{"X-Route-Model":"registry-default"},
                        "models":[{"id":"gpt-4.1","name":"Catalog model"}]}
            (root / "models.json").write_text(json.dumps({"providers":{"openai":provider}}))
            (root / "route.mjs").write_text(EXTENSION)
            env = {"PATH":os.environ["PATH"],"HOME":directory,"PI_CODING_AGENT_DIR":directory,
                   "PI_SKIP_VERSION_CHECK":"1","OPENAI_API_KEY":"environment-key",
                   "HEADER_FIXTURE":"expanded","FIXTURE_URL":base}
            proc = subprocess.run([binary,"--offline","--no-session","--mode","rpc","-e",str(root / "route.mjs")],
                                  cwd=root, env=env, input='{"type":"get_state","id":"s"}\n',
                                  text=True, capture_output=True, timeout=30)
            assert proc.returncode == 0, proc.stderr
            observations = root / "observed.json"
            assert observations.is_file(), (binary, proc.stdout, proc.stderr)
            answers = json.loads(observations.read_text())
            return {"routes":server.routes, "answers":answers}
        finally:
            server.shutdown()
            thread.join()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rust", type=Path)
    parser.add_argument("--pi", type=Path)
    args = parser.parse_args()
    calls = [
        ("Bearer per-operation", "sdk"),
        ("Bearer environment-key", "sdk-simple"),
        ("Bearer registry-key", "registry"),
        ("Bearer registry-key", "registry-simple"),
        ("Bearer custom-key", "custom"),
    ]
    expected = {
        "routes": [("/caller/chat/completions", "caller-supplied", auth, "$HEADER_FIXTURE", entry)
                   for auth, entry in calls],
        "answers": [["openai-completions", "caller-supplied", "stop", "reply"] for _ in calls]
                   + [["openai-completions", "caller-supplied", "error", "Unknown provider: unlisted"]],
    }
    for binary in filter(None, (args.pi, args.rust)):
        actual = probe(binary.resolve(strict=True))
        assert actual == expected, (binary, actual, expected)
        print(f"{binary.name}: verified caller-supplied models, routes and credentials", flush=True)
