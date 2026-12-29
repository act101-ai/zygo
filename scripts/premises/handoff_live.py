#!/usr/bin/env python3
"""Probe the handoff with disposable state and a loopback-only provider."""
import http.server
import json
import os
import pathlib
import pty
import shutil
import subprocess
import sys
import tempfile
import threading
import time


def hook():
    event = json.load(sys.stdin)
    root = pathlib.Path(os.environ["HANDOFF_ROOT"])
    name = event.get("hook_event_name", "unknown")
    with (root / "events").open("a") as out:
        out.write(json.dumps({"event": name, "source": event.get("source"),
                              "session_id": event.get("session_id")}) + "\n")
    if name == "SessionStart" and event.get("source") == "clear":
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "SessionStart",
                         "additionalContext": "Handoff file: " + str(root / "handoff.md")}}))


class Provider(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", "0")))
        body = json.dumps({"id": "msg_local", "type": "message", "role": "assistant",
                           "model": "local", "content": [{"type": "text", "text": "Ready."}],
                           "stop_reason": "end_turn", "stop_sequence": None,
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
        (root / "handoff.md").write_text("Private handoff; proof is not yet configured.\n")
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
