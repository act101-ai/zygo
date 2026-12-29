#!/usr/bin/env python3
"""Probe the handoff with disposable state and a loopback-only provider."""
import http.server
import json
import os
import pathlib
import pty
import secrets
import shutil
import subprocess
import sys
import tempfile
import threading
import time


PROMPT = "Read the zygo handoff file named at session start. Check the current state and continue the operator's work."


def record(root, event):
    # Each observation is one append, so concurrent hooks cannot interleave JSON.
    data = (json.dumps(event) + "\n").encode()
    fd = os.open(root / "events", os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    try:
        os.write(fd, data)
    finally:
        os.close(fd)


def hook():
    event = json.load(sys.stdin)
    root = pathlib.Path(os.environ["HANDOFF_ROOT"])
    name = event.get("hook_event_name", "unknown")
    observation = {"event": name, "source": event.get("source"),
                   "session_id": event.get("session_id"), "boundary": "enter", "pid": os.getpid()}
    if name == "UserPromptSubmit":
        observation["prompt_matches"] = event.get("prompt") == PROMPT
    record(root, observation)
    if name == "SessionStart" and event.get("source") == "clear":
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "SessionStart",
                         "additionalContext": "Handoff file: " + str(root / "handoff.md")}}), flush=True)
    # This is the last observation inside the hook, not proof its caller resumed.
    record(root, {**observation, "boundary": "output_complete"})


def text_blocks(content):
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(text_blocks(block) for block in content)
    if isinstance(content, dict):
        return text_blocks(content.get("text", content.get("content", "")))
    return ""


class Provider(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        request = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
        root = self.server.root
        messages = request.get("messages", [])
        user_blocks = [block for m in messages if m.get("role") == "user"
                       for block in (m.get("content") if isinstance(m.get("content"), list)
                                     else [m.get("content")])]
        texts = [b if isinstance(b, str) else b.get("text", "")
                 for b in user_blocks if isinstance(b, (str, dict))]
        prompt_found = PROMPT in texts
        path_found = str(root / "handoff.md") in text_blocks(request.get("system")) or any(
            str(root / "handoff.md") in text_blocks(m.get("content")) for m in messages)
        original_found = "Reply ready." in texts
        events = []
        if (root / "events").exists():
            events = [json.loads(line) for line in (root / "events").read_text().splitlines()]
        starts = [e for e in events if e["event"] == "SessionStart" and e["boundary"] == "enter"]
        submissions = [e for e in events if e["event"] == "UserPromptSubmit"
                       and e["boundary"] == "enter" and e.get("prompt_matches")]
        successor = (len(starts) >= 2 and starts[-1].get("source") == "clear"
                     and bool(starts[0].get("session_id")) and bool(starts[-1].get("session_id"))
                     and starts[-1].get("session_id") != starts[0].get("session_id")
                     and any(e.get("session_id") == starts[-1].get("session_id")
                             for e in submissions) and prompt_found and path_found)
        phase = "successor" if successor else "original" if original_found else "unrecognized"
        request_class = self.headers.get("x-claude-code-request-class")
        if request_class not in (None, "main", "subagent", "auxiliary", "compaction"):
            request_class = "other"
        record(root, {"event": "provider", "phase": phase,
                      "mode": self.server.mode, "version": self.server.version,
                      "route": "/v1/messages" if self.path.split("?", 1)[0] == "/v1/messages" else "other",
                      "class": request_class, "after_submission": bool(submissions),
                      "prompt_match": prompt_found, "path_present": path_found,
                      "stream": bool(request.get("stream")),
                      "worker_marker_present": bool(self.headers.get("x-claude-code-agent-id")
                                                    or self.headers.get("x-claude-code-agent-type"))})
        content = [{"type": "text", "text": "Ready."}]
        stop_reason = "end_turn"
        if successor:
            blocks = [block for message in messages for block in
                      (message.get("content") if isinstance(message.get("content"), list) else [])]
            read_call = next((b for b in blocks if b.get("type") == "tool_use"
                              and b.get("id") == "handoff_read"), None)
            read_result = next((b for b in blocks if b.get("type") == "tool_result"
                                and b.get("tool_use_id") == "handoff_read"
                                and not b.get("is_error")), None)
            write_call = any(b.get("type") == "tool_use" and b.get("id") == "handoff_write"
                             for b in blocks)
            if write_call:
                content = [{"type": "text", "text": "Done."}]
            elif read_call and read_result and self.server.challenge in text_blocks(read_result):
                content = [{"type": "tool_use", "id": "handoff_write", "name": "Write",
                            "input": {"file_path": str(root / "work" / "handoff-proof"),
                                      "content": text_blocks(read_result)}}]
                stop_reason = "tool_use"
            elif not read_call:
                content = [{"type": "tool_use", "id": "handoff_read", "name": "Read",
                            "input": {"file_path": str(root / "handoff.md")}}]
                stop_reason = "tool_use"
            else:
                self.send_error(400, "handoff read did not return the challenge")
                return
        message = {"id": "msg_local", "type": "message", "role": "assistant",
                   "model": request.get("model", "local"), "content": content,
                   "stop_reason": stop_reason, "stop_sequence": None,
                   "usage": {"input_tokens": 10, "output_tokens": 2}}
        stage = content[0].get("name", "text")
        record(root, {"event": "tool_stage", "stage": stage})
        if request.get("stream"):
            block = content[0]
            initial = ({"type": "tool_use", "id": block["id"], "name": block["name"], "input": {}}
                       if block["type"] == "tool_use" else {"type": "text", "text": ""})
            delta = ({"type": "input_json_delta", "partial_json": json.dumps(block["input"])}
                     if block["type"] == "tool_use" else {"type": "text_delta", "text": block["text"]})
            events_out = [("message_start", {"type": "message_start", "message": {**message, "content": [], "stop_reason": None}}),
                          ("content_block_start", {"type": "content_block_start", "index": 0, "content_block": initial}),
                          ("content_block_delta", {"type": "content_block_delta", "index": 0, "delta": delta}),
                          ("content_block_stop", {"type": "content_block_stop", "index": 0}),
                          ("message_delta", {"type": "message_delta", "delta": {"stop_reason": stop_reason, "stop_sequence": None}, "usage": {"output_tokens": 2}}),
                          ("message_stop", {"type": "message_stop"})]
            body = "".join(f"event: {name}\ndata: {json.dumps(data)}\n\n" for name, data in events_out).encode()
        else:
            body = json.dumps(message).encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream" if request.get("stream") else "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def main(mode):
    missing = [name for name in ("claude", "tmux") if not shutil.which(name)]
    if missing:
        print(f"{mode}: unavailable; last observation: binaries checked; needed: {', '.join(missing)}")
        return 1
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    with tempfile.TemporaryDirectory(prefix="zygo-handoff-") as tmp:
        root = pathlib.Path(tmp)
        home = root / "home"
        work = root / "work"
        (home / ".claude").mkdir(parents=True)
        work.mkdir()
        challenge = secrets.token_hex(32)
        handoff = root / "handoff.md"
        handoff.write_text("Private handoff challenge: " + challenge + "\n")
        handoff.chmod(0o600)
        server.root = root
        server.mode = mode
        server.version = "unavailable"
        server.challenge = challenge
        project = {"hasTrustDialogAccepted": True, "hasCompletedProjectOnboarding": True}
        (home / ".claude" / ".claude.json").write_text(json.dumps({
            "hasCompletedOnboarding": True, "numStartups": 5, "theme": "dark",
            "customApiKeyResponses": {"approved": ["dummy"], "rejected": []},
            "projects": {str(work.resolve()): project, str(work): project}}))
        driver = pathlib.Path(__file__).resolve()
        command = f"{sys.executable} -I {driver} --hook"
        hooks = {name: [{"hooks": [{"type": "command", "command": command}]}]
                 for name in ("SessionStart", "Stop", "UserPromptSubmit")}
        (home / ".claude" / "settings.json").write_text(json.dumps({
            "hooks": hooks, "permissions": {"allow": [
                f"Read({handoff})", f"Write({work / 'handoff-proof'})"]}}))
        env = {"HOME": str(home), "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
               "CLAUDE_CONFIG_DIR": str(home / ".claude"),
               "CLAUDE_CODE_GATEWAY_HINT_HEADERS": "1",
               "HANDOFF_ROOT": str(root), "ANTHROPIC_API_KEY": "dummy",
               "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}",
               "DISABLE_TELEMETRY": "1", "DISABLE_ERROR_REPORTING": "1",
               "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "TERM": "xterm-256color"}
        socket = str(pathlib.Path(os.environ.get("HANDOFF_SOCKET_DIR", str(root))) / "tmux.sock")
        tmux = ["tmux", "-S", socket]
        client = None
        master = None
        pane_pid = None
        server_started = False
        last = "isolated provider started"
        deadline = time.monotonic() + 8.5
        observations = []

        def tm(*args):
            return subprocess.check_output(tmux + list(args), env=env, text=True, stderr=subprocess.DEVNULL).strip()

        def events():
            path = root / "events"
            return [json.loads(line) for line in path.read_text().splitlines()] if path.exists() else []

        startup_labels = []

        def observe_startup():
            try:
                pane = tm("capture-pane", "-p", "-t", "probe").lower()
                dead = tm("display-message", "-p", "-t", "probe", "#{pane_dead}") == "1"
                if dead:
                    label = "exited"
                elif "trust" in pane and ("folder" in pane or "workspace" in pane):
                    label = "trust dialog"
                elif "api key" in pane and ("approve" in pane or "use this" in pane):
                    label = "key approval"
                elif "onboarding" in pane or "choose the text style" in pane or "select login method" in pane:
                    label = "onboarding"
                elif "❯" in pane:
                    label = "ready"
                else:
                    label = "other"
            except subprocess.SubprocessError:
                label = "exited"
            labels = [label]
            for event in events():
                if event.get("event") == "SessionStart":
                    if event.get("boundary") == "enter":
                        labels.append("hook entry")
                    elif event.get("boundary") == "output_complete":
                        labels.append("hook output")
            for item in labels:
                if item not in startup_labels:
                    startup_labels.append(item)

        def wait_for(predicate, label):
            nonlocal last
            while time.monotonic() < deadline:
                if label in ("original hook returned", "original pane ready"):
                    observe_startup()
                value = predicate()
                if value:
                    last = label
                    observations.append(label)
                    return value
                time.sleep(0.03)
            raise TimeoutError(label)

        def returned(event):
            try:
                os.kill(event["pid"], 0)
                return False
            except ProcessLookupError:
                return True

        def hook_done(name, source=None):
            found = [e for e in events() if e["event"] == name and e.get("boundary") == "output_complete"
                     and (source is None or e.get("source") == source)]
            return found[-1] if found and returned(found[-1]) else None

        def identity():
            pane = tm("display-message", "-p", "-t", "probe", "#{socket_path}|#{session_id}|#{window_id}|#{pane_id}|#{pane_pid}|#{pane_current_path}")
            clients = tm("list-clients", "-F", "#{client_pid}|#{client_tty}|#{session_id}")
            pid = pane.split("|")[4]
            process = subprocess.check_output(["ps", "-p", pid, "-o", "args="], env=env, text=True).strip()
            if not process or "claude" not in pathlib.Path(process.split()[0]).name:
                raise RuntimeError("pane process is not the agent")
            return pane, clients, process

        def send(text):
            tm("send-keys", "-t", "probe", "-l", "--", text)
            tm("send-keys", "-t", "probe", "Enter")

        try:
            server.version = subprocess.check_output(["claude", "--version"], env=env, text=True, timeout=1, stderr=subprocess.DEVNULL).strip()
            subprocess.run(tmux + ["new-session", "-d", "-s", "probe", "-c", str(work),
                                   "claude", "--verbose"], env=env,
                           check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            server_started = True
            pane_pid = int(tm("display-message", "-p", "-t", "probe", "#{pane_pid}"))
            if mode == "inside":
                tm("new-session", "-d", "-s", "staging", "-c", str(work))
            master, slave = pty.openpty()
            client = subprocess.Popen(tmux + ["attach-session", "-t", "staging" if mode == "inside" else "probe"], env=env,
                                      stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
            os.close(slave)
            wait_for(lambda: tm("list-clients", "-F", "#{client_tty}") or None, "client attached")
            if mode == "inside":
                tm("switch-client", "-t", "probe")
            start = wait_for(lambda: hook_done("SessionStart"), "original hook returned")
            wait_for(lambda: "❯" in tm("capture-pane", "-p", "-t", "probe"), "original pane ready")
            before = identity()
            if len(before[1].splitlines()) != 1:
                raise RuntimeError("expected one attached client")
            send("Reply ready.")
            stop = wait_for(lambda: hook_done("Stop"), "original Stop hook returned")
            if stop.get("session_id") != start.get("session_id") or not start.get("session_id"):
                raise RuntimeError("original session identity mismatch")
            wait_for(lambda: "❯" in tm("capture-pane", "-p", "-t", "probe"), "original turn ready")
            send("/clear")
            observations.append("clear literal and Enter sent")
            successor = wait_for(lambda: hook_done("SessionStart", "clear"), "clear hook returned")
            if not successor.get("session_id") or successor["session_id"] == start["session_id"]:
                raise RuntimeError("successor session identity mismatch")
            wait_for(lambda: "❯" in tm("capture-pane", "-p", "-t", "probe"), "successor pane ready")
            if identity() != before:
                raise RuntimeError("terminal identity changed")
            send(PROMPT)
            observations.append("resume literal and Enter sent")
            submission = wait_for(lambda: hook_done("UserPromptSubmit") if any(e.get("prompt_matches") for e in events()) else None,
                                  "resume submission hook returned")
            if not submission.get("prompt_matches") or submission.get("session_id") != successor["session_id"]:
                raise RuntimeError("resume submission mismatch")
            proof = work / "handoff-proof"
            wait_for(lambda: proof.exists() and challenge in proof.read_text(), "successor action verified")
            if identity() != before:
                raise RuntimeError("terminal identity changed after action")
            trace = events()
            relevant = [e for e in trace if e.get("boundary") == "enter"]
            names = [(e["event"], e.get("source")) for e in relevant]
            expected = [("SessionStart", start.get("source")), ("UserPromptSubmit", None),
                        ("Stop", None), ("SessionStart", "clear"), ("UserPromptSubmit", None)]
            if names[:len(expected)] != expected:
                raise RuntimeError("hook event order mismatch")
            leads = [{k: e[k] for k in ("mode", "phase", "version", "route", "class", "worker_marker_present")}
                     for e in trace if e["event"] == "provider"]
            if not {"original", "successor"}.issubset({e["phase"] for e in leads}):
                raise RuntimeError("missing lead request classification")
            result = {"mode": mode, "outcome": "pass", "version": server.version,
                      "observations": observations, "startup_labels": startup_labels, "lead_shape": leads}
            status = 0
        except (OSError, subprocess.SubprocessError, RuntimeError, TimeoutError) as error:
            result = {"mode": mode, "outcome": "unavailable", "last_observation": last, "observations": observations, "startup_labels": startup_labels, "version": server.version, "needed": str(error) if isinstance(error, (RuntimeError, TimeoutError)) else type(error).__name__, "lead_shape": [{k: e[k] for k in ("mode", "phase", "version", "route", "class", "worker_marker_present", "after_submission", "prompt_match", "path_present", "stream")} for e in events() if e["event"] == "provider"], "tool_stages": [e["stage"] for e in events() if e["event"] == "tool_stage"]}
            status = 1
        finally:
            if server_started:
                subprocess.run(tmux + ["kill-server"], env=env, stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL, check=True)
            if client:
                client.wait(timeout=1)
            if pane_pid is not None:
                while time.monotonic() < deadline:
                    state = subprocess.run(["ps", "-p", str(pane_pid), "-o", "stat="], env=env,
                                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
                    if state.returncode == 1 or (state.returncode == 0 and state.stdout.strip().startswith("Z")):
                        break
                    if state.returncode != 0:
                        raise RuntimeError("pane exit check failed")
                    time.sleep(0.03)
                else:
                    raise TimeoutError("pane exit")
            if master is not None:
                os.close(master)
            server.shutdown()
            server.server_close()
    print(json.dumps(result))
    return status


if __name__ == "__main__":
    if sys.argv[1:] == ["--hook"]:
        hook()
    elif len(sys.argv) == 2 and sys.argv[1] in ("outside", "inside"):
        try:
            sys.exit(main(sys.argv[1]))
        except (OSError, subprocess.SubprocessError, RuntimeError, TimeoutError) as error:
            print(json.dumps({"mode": sys.argv[1], "outcome": "unavailable",
                              "needed": "cleanup " + type(error).__name__}))
            sys.exit(1)
    else:
        print("usage: handoff_live.py <outside|inside>", file=sys.stderr)
        sys.exit(2)
