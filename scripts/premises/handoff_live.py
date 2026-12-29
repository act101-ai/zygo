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
                   "session_id": event.get("session_id"), "boundary": "enter"}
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
        prompt_found = any(m.get("role") == "user" and PROMPT == text_blocks(m.get("content")).strip()
                           for m in messages)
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
                             for e in submissions) and prompt_found)
        phase = "successor" if successor else "original"
        request_class = self.headers.get("x-claude-code-request-class")
        if request_class not in (None, "main", "subagent", "auxiliary", "compaction"):
            request_class = "other"
        record(root, {"event": "provider", "phase": phase,
                      "mode": self.server.mode, "version": self.server.version,
                      "route": "/v1/messages" if self.path.split("?", 1)[0] == "/v1/messages" else "other",
                      "class": request_class,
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
        body = json.dumps({"id": "msg_local", "type": "message", "role": "assistant",
                           "model": request.get("model", "local"), "content": content,
                           "stop_reason": stop_reason, "stop_sequence": None,
                           "usage": {"input_tokens": 10, "output_tokens": 2}}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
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
        server.version = "unrecorded"
        server.challenge = challenge
        (home / ".claude.json").write_text(json.dumps({"hasCompletedOnboarding": True}))
        driver = pathlib.Path(__file__).resolve()
        command = f"{sys.executable} -I {driver} --hook"
        hooks = {name: [{"hooks": [{"type": "command", "command": command}]}]
                 for name in ("SessionStart", "Stop", "UserPromptSubmit")}
        (home / ".claude" / "settings.json").write_text(json.dumps({"hooks": hooks}))
        env = {"HOME": str(home), "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
               "HANDOFF_ROOT": str(root), "ANTHROPIC_API_KEY": "dummy",
               "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{server.server_port}",
               "DISABLE_TELEMETRY": "1", "DISABLE_ERROR_REPORTING": "1",
               "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "TERM": "xterm-256color"}
        socket = str(root / "tmux.sock")
        tmux = ["tmux", "-S", socket]
        client = None
        master = None
        last = "isolated provider started"
        try:
            subprocess.run(tmux + ["new-session", "-d", "-s", "probe", "-c", str(work),
                                   "claude --dangerously-skip-permissions"], env=env,
                           check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            last = "private tmux session started"
            master, slave = pty.openpty()
            client = subprocess.Popen(tmux + ["attach-session", "-t", "probe"], env=env,
                                      stdin=slave, stdout=slave, stderr=slave, start_new_session=True)
            os.close(slave)
            last = "private client attach started"
            deadline = time.monotonic() + 3.5
            while time.monotonic() < deadline:
                if (root / "events").exists():
                    events = [json.loads(line) for line in (root / "events").read_text().splitlines()]
                    if any(e["event"] == "SessionStart" for e in events):
                        last = "main SessionStart observed"
                        break
                time.sleep(0.05)
            print(f"{mode}: unavailable; last observation: {last}; needed: ordered live handoff and action proof")
            return 1
        except (OSError, subprocess.SubprocessError) as error:
            print(f"{mode}: unavailable; last observation: {last}; needed: isolated terminal setup ({type(error).__name__})")
            return 1
        finally:
            subprocess.run(tmux + ["kill-server"], env=env, stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, check=False)
            if client:
                client.terminate()
                client.wait(timeout=1)
            if master is not None:
                os.close(master)
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    if sys.argv[1:] == ["--hook"]:
        hook()
    elif len(sys.argv) == 2 and sys.argv[1] in ("outside", "inside"):
        sys.exit(main(sys.argv[1]))
    else:
        print("usage: handoff_live.py <outside|inside>", file=sys.stderr)
        sys.exit(2)
