"""Model-only benchmark gateway. Read the OpenRouter key from stdin."""
from http.server import BaseHTTPRequestHandler,ThreadingHTTPServer
import http.client
import json
import sys

MODEL='deepseek/deepseek-v4.1-flash-1017'
KEY=sys.stdin.readline().strip()
if not KEY: raise SystemExit('Missing OpenRouter key')
class Gateway(BaseHTTPRequestHandler):
    protocol_version='HTTP/1.0'
    def log_message(self,*args): pass
    def do_POST(self):
        if self.path not in ('/v1/messages','/v1/responses','/v1/chat/completions'):
            return self.send_error(404)
        data=json.loads(self.rfile.read(int(self.headers['Content-Length'])))
        data.update(model=MODEL,provider={'only':['baseten'],'allow_fallbacks':False})
        if self.path=='/v1/messages':
            data.pop('output_config',None)
        conn=http.client.HTTPSConnection('openrouter.ai',timeout=180)
        try:
            headers={'Authorization':'Bearer '+KEY,'Content-Type':'application/json','anthropic-version':'2023-06-01'}
            conn.request('POST','/api'+self.path,json.dumps(data),headers)
            r=conn.getresponse()
            self.send_response(r.status);self.send_header('Content-Type',r.getheader('Content-Type','application/json'));self.end_headers()
            print(self.path,r.status,flush=True)
            if 'event-stream' in r.getheader('Content-Type',''):
                for line in r:
                    self.wfile.write(line);self.wfile.flush()
            else:self.wfile.write(r.read())
        except (OSError,http.client.HTTPException) as e:
            print(type(e).__name__,flush=True)
        finally:conn.close()
ThreadingHTTPServer(('0.0.0.0',8080),Gateway).serve_forever()
