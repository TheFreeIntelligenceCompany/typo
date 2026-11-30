"""A model-only gateway. Read the key once from stdin; log timing metadata only."""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import http.client
import json
import sys
import time
from urllib.parse import urlsplit

MODEL = "deepseek/deepseek-v4.1-flash-1017"
KEY = sys.stdin.readline().strip()
if not KEY:
    raise SystemExit("Missing OpenRouter key")


class Gateway(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        route = urlsplit(self.path).path
        if route not in (
            "/v1/messages",
            "/v1/responses",
            "/v1/chat/completions",
            "/v1/messages/count_tokens",
        ):
            print(json.dumps({"unsupported": route}), flush=True)
            return self.send_error(404)
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        data.update(
            model=MODEL, provider={"only": ["baseten"], "allow_fallbacks": False}
        )
        if route == "/v1/messages":
            data.pop("output_config", None)
        connection = http.client.HTTPSConnection("openrouter.ai", timeout=180)
        started = time.time()
        status = 0
        try:
            headers = {
                "Authorization": "Bearer " + KEY,
                "Content-Type": "application/json",
                "anthropic-version": "2023-06-01",
            }
            connection.request("POST", "/api" + route, json.dumps(data), headers)
            response = connection.getresponse()
            status = response.status
            self.send_response(status)
            self.send_header(
                "Content-Type", response.getheader("Content-Type", "application/json")
            )
            self.end_headers()
            if "event-stream" in response.getheader("Content-Type", ""):
                for line in response:
                    self.wfile.write(line)
                    self.wfile.flush()
            else:
                self.wfile.write(response.read())
        except (OSError, http.client.HTTPException) as error:
            print(json.dumps({"transport_error": type(error).__name__}), flush=True)
        finally:
            connection.close()
            print(
                json.dumps(
                    dict(
                        route=route,
                        client=self.client_address[0],
                        start=started,
                        end=time.time(),
                        status=status,
                    )
                ),
                flush=True,
            )

    def do_GET(self):
        print(json.dumps({"GET": urlsplit(self.path).path}), flush=True)
        self.send_error(404)


ThreadingHTTPServer(("0.0.0.0", 8080), Gateway).serve_forever()
