#!/usr/bin/env python3
"""Drive pi-port inside tmux.  Usage: tui.py SESSION STEP...
Steps: start[:args]  t:TEXT (literal)  k:KEY (tmux key name)  w:REGEX[@secs]
       s:SECS  c (capture)  cs (capture with scrollback)  size:WxH  kill
Env: PI_BIN, PI_PROJ (cwd), PI_AGENT (agent dir), MORPH_API_KEY."""
import os, re, shlex, subprocess, sys, time
SOCK = "pidog"
def tm(*a):
    return subprocess.run(["tmux", "-L", SOCK, *a], capture_output=True, text=True)
def screen(n, back=False):
    r = tm("capture-pane", "-p", "-t", n, *(["-S", "-2000"] if back else []))
    return r.stdout.rstrip() if r.returncode == 0 else "<no pane: %s>" % r.stderr.strip()
name, steps = sys.argv[1], sys.argv[2:]
rc = 0
for st in steps:
    op, _, arg = st.partition(":")
    if op == "start":
        env = " ".join("%s=%s" % (k, shlex.quote(v)) for k, v in
                       [("PI_CODING_AGENT_DIR", os.environ["PI_AGENT"])])
        # key is inherited through a 0600 file, never placed on a command line
        cmd = 'MORPH_API_KEY="$(cat %s)" %s %s %s; echo "[exit $?]"; exec cat' % (
            shlex.quote(os.environ["PI_KEYFILE"]), env, shlex.quote(os.environ["PI_BIN"]), arg)
        tm("kill-session", "-t", name)
        r = tm("-f", "/dev/null", "new-session", "-d", "-s", name, "-x", "120", "-y", "40",
               "-c", os.environ["PI_PROJ"], "sh", "-c", cmd)
        if r.returncode: print(r.stderr)
        time.sleep(1.5)
    elif op == "t": tm("send-keys", "-t", name, "-l", "--", arg); time.sleep(0.4)
    elif op == "k": tm("send-keys", "-t", name, arg); time.sleep(0.5)
    elif op == "s": time.sleep(float(arg))
    elif op == "w":
        pat, _, to = arg.partition("@")
        end = time.time() + float(to or 60)
        while time.time() < end and not re.search(pat, screen(name)): time.sleep(0.3)
        if not re.search(pat, screen(name)):
            print("!! TIMEOUT waiting for %r" % pat); rc = 1
    elif op in ("c", "cs"): print("----- %s -----\n%s" % (name, re.sub(r"\n{3,}", "\n\n", screen(name, op == "cs"))))
    elif op == "size":
        w, h = arg.split("x"); tm("resize-window", "-t", name, "-x", w, "-y", h); time.sleep(0.8)
    elif op == "kill": tm("kill-session", "-t", name)
sys.exit(rc)
