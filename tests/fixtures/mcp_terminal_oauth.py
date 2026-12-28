"""Test MCP sign-in, logout, and cancellation against a local OAuth server."""
from pty_helpers import drain_wait

import http.server
import json
import os
import pathlib
import pty
import select
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.parse
import urllib.request

class Peer(http.server.BaseHTTPRequestHandler):

    def send(self, code, data=None, **headers):
        self.send_response(code)
        self.send_header('Content-Type', 'application/json')
        for k, v in headers.items():
            self.send_header(k.replace('_', '-'), v)
        self.end_headers()
        if data is not None:
            self.wfile.write(json.dumps(data).encode())

    def log_message(self, *a):
        pass

    def do_GET(self):
        if self.path.startswith('/.well-known/oauth-protected-resource'):
            self.send(200, dict(resource=base + '/mcp', authorization_servers=[base]))
        elif self.path == '/.well-known/oauth-authorization-server':
            self.send(200, dict(issuer=base, authorization_endpoint=base + '/authorize', token_endpoint=base + '/token', response_types_supported=['code'], code_challenge_methods_supported=['S256']))
        else:
            self.send(405)

    def do_POST(self):
        body = self.rfile.read(int(self.headers['Content-Length']))
        if self.path == '/token':
            assert urllib.parse.parse_qs(body.decode())['code'] == ['fixture-code']
            return self.send(200, dict(access_token='fixture-token', token_type='Bearer'))
        if self.headers.get('Authorization') != 'Bearer fixture-token':
            return self.send(401, WWW_Authenticate='Bearer resource_metadata="' + base + '/.well-known/oauth-protected-resource/mcp"')
        req = json.loads(body)
        if req['method'] == 'initialize':
            result = dict(protocolVersion=req['params']['protocolVersion'], capabilities=dict(tools={}), serverInfo=dict(name='fixture', version='1'))
        elif req['method'] == 'tools/list':
            result = dict(tools=[dict(name='echo', inputSchema=dict(type='object'))])
        else:
            return self.send(202)
        self.send(200, dict(jsonrpc='2.0', id=req['id'], result=result))
with socket.socket() as probe:
    try:
        probe.bind(('127.0.0.1', 0))
    except PermissionError:
        sys.exit(0)
with http.server.ThreadingHTTPServer(('127.0.0.1', 0), Peer) as server, tempfile.TemporaryDirectory() as d:
    base = 'http://127.0.0.1:' + str(server.server_port)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    root = pathlib.Path(d)
    (root / 'mcp.json').write_text(json.dumps(dict(mcpServers=dict(docs=dict(url=base + '/mcp', exposure='direct', oauth=dict(clientId='fixture-client'))))))
    for name in ['open', 'xdg-open']:
        p = root / name
        # The sign-in box wraps the link, so read it where the browser gets it.
        p.write_text('#!/bin/sh\nprintf %s "$1" > ' + d + '/opened.tmp && mv ' + d + '/opened.tmp ' + d + '/opened\n')
        p.chmod(448)
    env = dict(DISPLAY=':0', PATH=d + ':' + os.environ['PATH'], HOME=d, PI_CODING_AGENT_DIR=d, PI_OFFLINE='1', TERM='xterm', OPENROUTER_API_KEY='fixture')
    master, slave = pty.openpty()
    proc = subprocess.Popen([sys.argv[1], '--offline', '--tui-mode', 'regular', '--no-session', '--model', 'openrouter/openai/gpt-4o-mini'], cwd=root, env=env, stdin=slave, stdout=slave, stderr=slave)
    os.close(slave)
    buffer = b''

    def expect(text):
        global buffer
        end = time.monotonic() + 12
        while text not in buffer:
            assert select.select([master], [], [], max(0, end - time.monotonic()))[0], (text, buffer[-1400:])
            buffer += os.read(master, 32768)
        index = buffer.index(text) + len(text)
        out, buffer = (buffer[:index], buffer[index:])
        return out
    try:
        expect(b'\x1b[7m \x1b[0m')
        for mode in ['callback', 'paste']:
            os.write(master, b'/mcp login docs\r')
            expect(b'Sign in to MCP server docs')
            expect(b'/authorize')
            expect('\u256f'.encode())  # read the whole box, or the pty fills and blocks the sign-in
            end = time.monotonic() + 12
            while not (root / 'opened').exists():
                assert time.monotonic() < end
                time.sleep(0.02)
            url = (root / 'opened').read_text()
            (root / 'opened').unlink()
            params = urllib.parse.parse_qs(urllib.parse.urlsplit(url).query)
            redirect = params['redirect_uri'][0] + '?' + urllib.parse.urlencode(dict(state=params['state'][0], code='fixture-code'))
            if mode == 'callback':
                with urllib.request.urlopen(redirect, timeout=5) as callback:
                    assert callback.status == 200
            else:
                # A wrong paste keeps the box open, with the text there to correct.
                os.write(master, b'nonsense\r')
                expect(b'Paste the full address')
                expect('\u256f'.encode())
                os.write(master, b'\x15')
                # Identity providers can include lengthy state or auxiliary fields.
                os.write(master, redirect.encode() + b'&scope=' + b'x' * 640 + b'\r')
            expect(b'Signed in to MCP server "docs" (1 tools).')
            assert 'fixture-token' in (root / 'mcp-auth.json').read_text()
            expect(b'\x1b[7m \x1b[0m')
            os.write(master, b'/mcp logout docs\r')
            expect(b'Signed out')
            expect(b'\x1b[7m \x1b[0m')
        os.write(master, b'/mcp login docs\r')
        expect(b'Sign in to MCP server docs')
        expect('\u256f'.encode())
        os.write(master, b'\x1b')
        expect(b'Sign-in cancelled')
        expect(b'\x1b[7m \x1b[0m')
        assert 'fixture-token' not in (root / 'mcp-auth.json').read_text()
        os.write(master, b'/quit\r')
        assert drain_wait(proc, 8, master) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
        os.close(master)
