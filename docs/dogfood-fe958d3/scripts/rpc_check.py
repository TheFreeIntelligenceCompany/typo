#!/usr/bin/env python3
"""Exercise Pi's documented RPC commands against pi-port (live model)."""
import json, os, subprocess, sys, threading, time, queue, tempfile
env = dict(os.environ, PI_CODING_AGENT_DIR=os.environ["PI_AGENT"],
           MORPH_API_KEY=open(os.environ["PI_KEYFILE"]).read())
p = subprocess.Popen([os.environ["PI_BIN"], "--mode", "rpc", "--provider", "morph", "--model", "morph-dsv41flash",
    "--session-dir", tempfile.mkdtemp()], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, cwd=os.environ["PI_PROJ"], env=env)
q = queue.Queue()
threading.Thread(target=lambda: [q.put(json.loads(l)) for l in p.stdout], daemon=True).start()
def send(d): p.stdin.write(json.dumps(d) + "\n"); p.stdin.flush()
log = []
def wait(pred, t=60):
    end = time.time() + t
    while time.time() < end:
        try: e = q.get(timeout=0.5)
        except queue.Empty: continue
        log.append(e)
        if pred(e): return e
def call(type, t=60, **kw):
    send(dict(id=type, type=type, **kw))
    r = wait(lambda e: e.get("type") == "response" and e.get("id") == type, t)
    ok = bool(r and r.get("success"))
    print("PASS" if ok else "FAIL", type, "" if ok else json.dumps(r)[:250])
    return (r or {}).get("data")
settled = lambda: wait(lambda e: e.get("type") == "agent_settled", 90)
for c in ["get_state", "get_available_models", "get_commands", "get_messages"]: call(c)
call("prompt", message="Reply OK"); settled()
call("set_session_name", name="rpc-dog"); call("get_session_stats"); call("get_last_assistant_text")
call("set_thinking_level", level="low"); call("cycle_thinking_level"); call("get_available_thinking_levels")
call("set_model", provider="morph", modelId="morph-kimik31"); call("cycle_model")
call("set_model", provider="morph", modelId="morph-dsv41flash")
call("set_steering_mode", mode="all"); call("set_follow_up_mode", mode="all")
call("set_auto_compaction", enabled=True); call("set_auto_retry", enabled=True); call("abort_retry")
call("bash", command="echo rpc-bash"); call("abort_bash")
msgs = call("get_fork_messages"); call("get_entries"); call("get_tree"); call("export_html")
# abort a running tool
call("prompt", message="Use bash to run exactly: sleep 40")
wait(lambda e: e.get("type") == "tool_execution_start", 40); time.sleep(1); n = len(log); t0 = time.time(); call("abort", 20)
if not any(e.get("type") == "agent_settled" for e in log[n:]): settled()
dt = time.time() - t0
print("PASS" if dt < 10 else "FAIL", "abort settled in %.1fs" % dt)
time.sleep(0.5)
print("PASS" if subprocess.run(["pgrep", "-f", "sleep 40"], capture_output=True).returncode else "FAIL", "abort kills tool process")
# steer + follow-up while busy
call("prompt", message="Use bash to run exactly: sleep 6 . Then reply FIRST.")
wait(lambda e: e.get("type") == "tool_execution_start", 40)
call("steer", message="Include the word STEERED in your next reply."); call("follow_up", message="Now reply with only FOLLOWED."); settled()
t = json.dumps(call("get_messages"))
print("PASS" if "STEERED" in t and "FOLLOWED" in t else "FAIL", "steer/follow_up delivered")
call("compact", 90); call("clone")
if msgs and msgs.get("messages"): call("fork", entryId=msgs["messages"][0]["entryId"])
state = call("get_state"); call("new_session"); call("switch_session", sessionPath=state["sessionFile"]); call("clear_queue")
send({"id": "bad", "type": "nonsense"}); r = wait(lambda e: e.get("id") == "bad" or e.get("command") == "nonsense", 10); print("unknown cmd ->", json.dumps(r)[:200])
p.stdin.write("not json\n"); p.stdin.flush(); r = wait(lambda e: e.get("success") is False, 10); print("bad json ->", json.dumps(r)[:200])
p.stdin.close(); print("exit", p.wait(20))
