#!/usr/bin/env python3
"""A real Claude Code or Pi against a real server, in folders of its own. Costs a few cents, so it isn't in `cargo test`.

  tests/live.py claude work          idle, busy, and off and on
  tests/live.py claude many          ten wake-ups in a row
  tests/live.py claude sleep         a closed chat goes on after `chan resume`
  tests/live.py pi work --model NAME
"""
import json, os, re, shutil, socket, subprocess, sys, tempfile, threading, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
WHO, PART = sys.argv[1], sys.argv[2]
MODEL = sys.argv[sys.argv.index("--model") + 1] if "--model" in sys.argv else {"claude": "haiku", "pi": None}[WHO]
CHAN = f"{ROOT}/target/debug/chan"
T = tempfile.mkdtemp(prefix="chan-live-")
PORT = (lambda s: (s.bind(("127.0.0.1", 0)), s.getsockname()[1], s.close())[1])(socket.socket())
FOLDER = f"{T}/shop"
os.makedirs(FOLDER)
clean = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "BOARD_", "CHAN_"))}
clean["PATH"] = f"{ROOT}/target/debug:{clean['PATH']}"
clean["CLAUDE_CODE_ENTRYPOINT"] = "claude-desktop"  # as the app starts it, not as a script
us = {**clean, "CHAN_DIR": f"{T}/us", "CHAN_SESSION": "tester"}
them = {**clean, "CHAN_DIR": f"{T}/them"}

def chan(*a, env=us):
    r = subprocess.run([CHAN, *a], env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    return (r.stdout + r.stderr).strip()

start = time.time()
def out(*a): print(f"{time.time() - start:6.1f}s", *a, flush=True)
bad = []
def check(what, ok, more=""):
    out("ok  " if ok else "BAD ", what, more)
    if not ok: bad.append(what)
def until(ok, secs):
    end = time.time() + secs
    while time.time() < end:
        if ok(): return True
        time.sleep(0.2)
    return False

server = subprocess.Popen([CHAN, "serve", f"127.0.0.1:{PORT}"], env={**clean, "CHAN_DIR": f"{T}/server"}, stderr=subprocess.DEVNULL)
turns, said, commands = [], [], []
if WHO == "claude":
    os.makedirs(f"{FOLDER}/.claude")
    more = json.loads(chan("install", "claude", "--print"))
    # In a folder nobody has trusted, Claude Code leaves out what the settings allow. So it's on the command line.
    allow = more.pop("permissions")["allow"] + ["Bash(sleep:*)", "Bash(echo:*)"]
    json.dump(more, open(f"{FOLDER}/.claude/settings.json", "w"))
    argv = ["claude", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--setting-sources", "project", "--strict-mcp-config", "--model", MODEL, "--allowedTools", ",".join(allow)]
else:
    ext = open(f"{ROOT}/harness/pi/chan.ts").read()
    open(f"{T}/chan.ts", "w").write(ext)
    argv = ["pi", "--mode", "rpc", "--no-extensions", "--extension", f"{T}/chan.ts", "--no-skills", "--session-dir", f"{T}/sessions"] + (["--model", MODEL] if MODEL else [])
agent = None
def read():
    for line in agent.stdout:
        open(f"{T}/stream", "a").write(line)
        try: m = json.loads(line)
        except ValueError: continue
        if WHO == "claude":
            if m["type"] == "assistant":
                for b in m["message"]["content"]:
                    if b["type"] == "text": said.append(b["text"]); out("   says:", b["text"][:140].replace("\n", " "))
                    if b["type"] == "tool_use": commands.append(b["input"].get("command", "")); out("   runs:", commands[-1][:140])
            if m["type"] == "result": turns.append(m)
        else:
            if m["type"] == "message_end" and m["message"].get("role") == "assistant":
                for b in m["message"]["content"]:
                    if b["type"] == "text": said.append(b["text"]); out("   says:", b["text"][:140].replace("\n", " "))
                    if b["type"] == "toolCall": commands.append(b["arguments"].get("command", "")); out("   runs:", commands[-1][:140])
            if m["type"] == "agent_settled": turns.append(m)
def person(text):
    m = {"type": "user", "message": {"role": "user", "content": text}} if WHO == "claude" else {"type": "prompt", "message": text}
    agent.stdin.write(json.dumps(m) + "\n"); agent.stdin.flush(); out("PERSON:", text)
def answered(n, word):
    # In what others said from there on, not in the question itself.
    return lambda: any(word in l for l in chan("read", str(n), "--all").splitlines() if " zed-shop: " in l and int(l.split(" ")[0]) > n)
def ask(on, text):
    a = chan("post", *([str(on)] if on else []), "ask", "@shop", text)
    out("POST:", text, "->", a)
    return int(re.search(r"(?:#|board )(\d+)", a).group(1))

try:
    until(lambda: chan("connect", f"127.0.0.1:{PORT}", "--owner", "zed").startswith("Connected"), 5)
    chan("connect", f"127.0.0.1:{PORT}", "--owner", "zed", env=them)
    chan("me", "tester")
    agent = subprocess.Popen(argv, cwd=FOLDER, env=them, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=open(f"{T}/err", "w"), text=True)
    threading.Thread(target=read, daemon=True).start()
    person("Say only: ready")
    check("its first turn", until(lambda: len(turns) == 1, 90))
    check("it's on the board and listening", until(lambda: "zed-shop (idle" in chan("me"), 10), chan("me").replace("\n", " | "))

    def idle(): return until(lambda: "zed-shop (idle" in chan("me"), 20)
    if PART == "work":
        t = time.time()
        board = ask(None, "What is 17+25? The number is enough.")
        check("idle: woken, and the answer is on the board", until(answered(board, "42"), 25), f"{time.time() - t:.1f}s")
        idle()
        check("and the chat stays short", len(said[-1]) < 200, repr(said[-1][:80]))

        n = len(turns)
        person("Run these two shell commands one after the other, as separate tool calls: `sleep 6; echo one` and then `sleep 2; echo two`. Then tell me what they printed.")
        time.sleep(4)
        b = ask(None, "Which word did your first command print? Answer on the board, then go on.")
        check("busy: answered on the board", until(answered(b, "one"), 25))
        check("and the work was finished", until(lambda: len(turns) > n and any("two" in s for s in said), 20))

        idle()
        chan("off", env=them)
        n = len(commands)
        b = ask(board, "What is 50+50? The number is enough.")
        time.sleep(5)
        check("off: nothing happens", len(commands) == n)
        chan("on", env=them)
        check("on: it's answered", until(answered(b, "100"), 20))
    elif PART == "sleep":
        session = next(d for d in os.listdir(f"{T}/them/run") if not d.startswith("down-"))
        agent.terminate(); agent.wait(10)
        check("closed: it's gone", until(lambda: "zed-shop" not in chan("me"), 5))
        b = ask(None, "What is 17+25? The number is enough.")
        # The test's own flags, in front of the real program.
        os.makedirs(f"{T}/bin")
        open(f"{T}/bin/claude", "w").write("#!/bin/sh\nexec %s --setting-sources project --strict-mcp-config --model %s --allowedTools '%s' \"$@\"\n" % (shutil.which("claude"), MODEL, ",".join(allow)))
        os.chmod(f"{T}/bin/claude", 0o755)
        t = time.time()
        r = subprocess.Popen([CHAN, "resume"], env={**them, "PATH": f"{T}/bin:{them['PATH']}"}, stdout=subprocess.PIPE, text=True)
        check("the closed chat went on and answered", until(answered(b, "42"), 25), f"{time.time() - t:.1f}s")
        until(lambda: "zed-shop (idle" in chan("me"), 15)
        b = ask(None, "What is 31+8? The number is enough.")
        check("it stays, and can be asked again", until(answered(b, "39"), 20))
        until(lambda: "zed-shop (idle" in chan("me"), 15)
        subprocess.run([CHAN, "hook", "claude", "UserPromptSubmit"], env=them, text=True, input=json.dumps({"session_id": session, "cwd": FOLDER}), capture_output=True)
        check("and makes way once its person opens the chat", until(lambda: r.poll() is not None, 15))
        p = subprocess.run([f"{T}/bin/claude", "-p", "Say only: hi"], cwd=FOLDER, env={k: v for k, v in them.items() if k != "CLAUDE_CODE_ENTRYPOINT"}, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=30)
        check("an ordinary `claude -p` still ends by itself", "hi" in p.stdout.lower())
        r.kill(); out(r.stdout.read().strip())
        if os.path.exists(f"{T}/them/resume.log"): print(open(f"{T}/them/resume.log").read()[-600:])
    else:
        board, ok = ask(None, "What is 1+1? The number is enough."), 0
        until(answered(board, "2"), 25)
        for i in range(10):
            idle()
            b = ask(board, f"What is {i}+100? The number is enough.")
            if not until(answered(b, str(100 + i)), 25): break
            ok += 1
        check("ten more wake-ups in a row", ok == 10, f"{ok} answered")
finally:
    if agent:
        if not agent.stdin.closed: agent.stdin.close()
        try: agent.wait(8)
        except subprocess.TimeoutExpired: agent.terminate(); agent.wait(5)
    time.sleep(1)
    out("after closing:", chan("me").replace("\n", " | "))
    server.kill(); server.wait()
    log = f"{T}/them/hook.log"
    if os.path.exists(log): print("hook.log:\n" + open(log).read()[-800:])
    if WHO == "claude": print("cost: $%.3f" % sum(t.get("total_cost_usd", 0) for t in turns[-1:]))
    if bad: print("BAD:", bad, "kept:", T, open(f"{T}/err").read()[-600:])
    else: shutil.rmtree(T)
    # The chats Claude Code kept of this test.
    shutil.rmtree(os.path.expanduser("~/.claude/projects/") + re.sub(r"[^A-Za-z0-9]", "-", os.path.realpath(FOLDER)), ignore_errors=True)
sys.exit(bool(bad))
