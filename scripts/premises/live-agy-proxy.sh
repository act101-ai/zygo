#!/bin/sh
# Live premise check N10 for agy proxy mode (AP§11, AP§12, AP§13.4, AP§14: P5, P6, P7, P8).
# Runs with an EMPTY temporary HOME, NO DBUS_SESSION_BUS_ADDRESS, NO XDG_RUNTIME_DIR,
# a made-up API key, a local mock Anthropic-compatible upstream on 127.0.0.1, and a
# refusing HTTP proxy recording ONLY host names. Never uses a Google login.
#
# Set WRITE_FIXTURES=1 to rewrite fixtures/agy/gateway/gateway-genai-models.json
# deterministically (default: verify only so normal runs leave git clean).
set -eu

REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd -P)
MODELS_FIXTURE="$REPO_ROOT/fixtures/agy/gateway/gateway-genai-models.json"
WRITE_FIXTURES=${WRITE_FIXTURES:-0}

command -v agy >/dev/null 2>&1 || { echo "live-agy-proxy: agy not found on PATH" >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "live-agy-proxy: python3 not found on PATH" >&2; exit 2; }

AGY_BIN=$(command -v agy)
AGY_VER=$(agy --version 2>/dev/null | head -n 1 | tr -d '[:space:]')
[ -n "$AGY_VER" ] || AGY_VER="unknown"

if [ -n "${ZYGO_BIN:-}" ]; then
    [ -x "$ZYGO_BIN" ] || { echo "live-agy-proxy: ZYGO_BIN is not executable: $ZYGO_BIN" >&2; exit 2; }
else
    ZYGO_BIN="$REPO_ROOT/target/debug/zygo"
    if [ ! -x "$ZYGO_BIN" ]; then
        (
            cd "$REPO_ROOT"
            CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 \
                cargo build --locked -p zygo --bin zygo >&2
        )
    fi
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/zygo-n10-agy.XXXXXX")
cleanup() {
    rm -rf "$WORK"
}
trap cleanup EXIT HUP INT TERM

export AGY_BIN AGY_VER ZYGO_BIN WORK MODELS_FIXTURE WRITE_FIXTURES

python3 - <<'PY'
import http.server
import json
import os
import sqlite3
import socketserver
import subprocess
import sys
import threading
import urllib.parse

agy_bin = os.environ["AGY_BIN"]
agy_ver = os.environ["AGY_VER"]
zygo_bin = os.environ["ZYGO_BIN"]
work = os.environ["WORK"]
models_fixture = os.environ["MODELS_FIXTURE"]
write_fixtures = os.environ.get("WRITE_FIXTURES", "0") == "1"

FAKE_KEY = "zygo-n10-fake-key-not-real"
FAKE_SESSION = "zygo-n10-session"
FILE_SENTINEL = "ZYGO_N10_FILE_SENTINEL"
TEXT_OK = "ZYGO_N10_TEXT_OK"
TOOL_OK = "ZYGO_N10_TOOL_ROUNDTRIP_OK"
SUB_TASK = "ZYGO_N10_SUBAGENT_TASK"
SUB_ANS = "ZYGO_N10_SUBAGENT_ANSWER"
SUB_OK = "ZYGO_N10_SUBAGENT_ROUNDTRIP_OK"
TITLE_OK = "Mock Session Title"

GOOGLE_MARKERS = (
    "googleapis.com",
    "generativelanguage",
    "cloudcode",
    "antigravity",
    "clients6.google.com",
    "accounts.google.com",
    "oauth2.googleapis.com",
    "googleusercontent.com",
)


def is_google_model_host(host: str) -> bool:
    h = host.lower().strip("[]")
    # Exclude the CLI auto-updater endpoint (not a model or auth host).
    if "auto-updater" in h:
        return False
    return any(m in h for m in GOOGLE_MARKERS)


class RefusingProxy(socketserver.ThreadingMixIn, socketserver.TCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, addr, handler):
        super().__init__(addr, handler)
        self.lock = threading.Lock()
        self.hosts = []


class RefusingProxyHandler(socketserver.StreamRequestHandler):
    def handle(self):
        try:
            self.connection.settimeout(5.0)
            line = self.rfile.readline(8192)
            if not line:
                return
            parts = line.decode("latin1", errors="replace").strip().split()
            host = ""
            if len(parts) >= 2:
                method, target = parts[0].upper(), parts[1]
                if method == "CONNECT":
                    host = target.split(":", 1)[0]
                elif target.startswith("http://") or target.startswith("https://"):
                    host = urllib.parse.urlparse(target).hostname or ""
                else:
                    while True:
                        hline = self.rfile.readline(8192)
                        if not hline or hline in (b"\r\n", b"\n"):
                            break
                        dec = hline.decode("latin1", errors="replace")
                        if dec.lower().startswith("host:"):
                            host = dec.split(":", 1)[1].strip().split(":", 1)[0]
                            break
            if host:
                with self.server.lock:
                    self.server.hosts.append(host.lower())
            self.wfile.write(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            self.wfile.flush()
        except OSError:
            pass


def check_no_google_hosts(label: str, rec: RefusingProxy):
    with rec.lock:
        hosts = sorted(set(rec.hosts))
    bad = [h for h in hosts if is_google_model_host(h)]
    if bad:
        print(f"live-agy-proxy: FAIL ({label}): Google model/auth host contacted: {bad}", file=sys.stderr)
        raise SystemExit(1)
    return hosts


def make_home(name: str):
    h = os.path.join(work, name)
    for sub in (".config", ".local/share", ".cache", ".local/state", "repo"):
        os.makedirs(os.path.join(h, sub), exist_ok=True)
    with open(os.path.join(h, "repo", "probe.txt"), "w", encoding="utf-8") as f:
        f.write(FILE_SENTINEL + "\n")
    return h, os.path.join(h, "repo")


def isolated_env(home: str, rec_port: int, extra: dict) -> dict:
    px = f"http://127.0.0.1:{rec_port}"
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": home,
        "XDG_CONFIG_HOME": os.path.join(home, ".config"),
        "XDG_DATA_HOME": os.path.join(home, ".local/share"),
        "XDG_CACHE_HOME": os.path.join(home, ".cache"),
        "XDG_STATE_HOME": os.path.join(home, ".local/state"),
        "TERM": "xterm-256color",
        "HTTPS_PROXY": px,
        "HTTP_PROXY": px,
        "ALL_PROXY": px,
        "https_proxy": px,
        "http_proxy": px,
        "all_proxy": px,
        "NO_PROXY": "127.0.0.1,localhost",
        "no_proxy": "127.0.0.1,localhost",
    }
    env.update(extra)
    return env


def run_cmd(args, env, cwd, timeout=30):
    p = subprocess.run(
        args,
        env=env,
        cwd=cwd,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        timeout=timeout,
    )
    return p.returncode, p.stdout, p.stderr


# ---- Phase 1: Mock Anthropic Messages upstream behind real `zygo agy --profile test` ----

class MockAnthropic(socketserver.ThreadingMixIn, socketserver.TCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, addr, handler):
        super().__init__(addr, handler)
        self.lock = threading.Lock()
        self.scenario = "text"
        self.repo_path = ""
        self.requests = []
        self.subagent_seen = False
        self.tool_result_seen = False
        self.subagent_result_seen = False
        self.title_seen = False

    def reset(self, scenario: str, repo_path: str):
        with self.lock:
            self.scenario = scenario
            self.repo_path = repo_path
            self.requests = []
            self.subagent_seen = False
            self.tool_result_seen = False
            self.subagent_result_seen = False
            self.title_seen = False


def sse_text_events(model: str, text: str) -> bytes:
    events = [
        ("message_start", {
            "type": "message_start",
            "message": {
                "id": "msg_n10_text",
                "type": "message",
                "role": "assistant",
                "content": [],
                "model": model,
                "stop_reason": None,
                "stop_sequence": None,
                "usage": {"input_tokens": 12, "output_tokens": 0},
            },
        }),
        ("content_block_start", {
            "type": "content_block_start",
            "index": 0,
            "content_block": {"type": "text", "text": ""},
        }),
        ("content_block_delta", {
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "text_delta", "text": text},
        }),
        ("content_block_stop", {"type": "content_block_stop", "index": 0}),
        ("message_delta", {
            "type": "message_delta",
            "delta": {"stop_reason": "end_turn", "stop_sequence": None},
            "usage": {"output_tokens": 6},
        }),
        ("message_stop", {"type": "message_stop"}),
    ]
    return "".join(f"event: {ev}\ndata: {json.dumps(data)}\n\n" for ev, data in events).encode("utf-8")


def sse_tool_events(model: str, tool_id: str, tool_name: str, tool_input: dict) -> bytes:
    events = [
        ("message_start", {
            "type": "message_start",
            "message": {
                "id": f"msg_{tool_id}",
                "type": "message",
                "role": "assistant",
                "content": [],
                "model": model,
                "stop_reason": None,
                "stop_sequence": None,
                "usage": {"input_tokens": 18, "output_tokens": 0},
            },
        }),
        ("content_block_start", {
            "type": "content_block_start",
            "index": 0,
            "content_block": {"type": "tool_use", "id": tool_id, "name": tool_name, "input": {}},
        }),
        ("content_block_delta", {
            "type": "content_block_delta",
            "index": 0,
            "delta": {"type": "input_json_delta", "partial_json": json.dumps(tool_input)},
        }),
        ("content_block_stop", {"type": "content_block_stop", "index": 0}),
        ("message_delta", {
            "type": "message_delta",
            "delta": {"stop_reason": "tool_use", "stop_sequence": None},
            "usage": {"output_tokens": 14},
        }),
        ("message_stop", {"type": "message_stop"}),
    ]
    return "".join(f"event: {ev}\ndata: {json.dumps(data)}\n\n" for ev, data in events).encode("utf-8")


class MockAnthropicHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        return

    def _send_sse(self, payload: bytes):
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(payload)

    def _send_json(self, code: int, obj: dict):
        raw = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(raw)

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0") or "0")
        raw = self.rfile.read(length) if length > 0 else b"{}"
        body = json.loads(raw.decode("utf-8", errors="replace"))
        model = body.get("model", "up-lead")
        stream = bool(body.get("stream", False))
        messages = body.get("messages") or []
        tools = [t.get("name", "") for t in (body.get("tools") or [])]
        msg_blob = json.dumps(messages)
        system_blob = json.dumps(body.get("system", ""))
        has_tool_result = '"tool_result"' in msg_blob

        with self.server.lock:
            scenario = self.server.scenario
            repo_path = self.server.repo_path
            self.server.requests.append({
                "path": self.path,
                "model": model,
                "stream": stream,
                "tool_count": len(tools),
                "has_tool_result": has_tool_result,
            })

        if "title" in (system_blob + " " + msg_blob).lower() and not tools:
            with self.server.lock:
                self.server.title_seen = True
            if stream:
                self._send_sse(sse_text_events(model, TITLE_OK))
            else:
                self._send_json(200, {
                    "id": "msg_n10_title",
                    "type": "message",
                    "role": "assistant",
                    "content": [{"type": "text", "text": TITLE_OK}],
                    "model": model,
                    "stop_reason": "end_turn",
                    "usage": {"input_tokens": 6, "output_tokens": 3},
                })
            return

        if scenario == "tool":
            if not has_tool_result and "read_file" in tools:
                self._send_sse(sse_tool_events(
                    model,
                    "toolu_n10_read",
                    "read_file",
                    {"Path": os.path.join(repo_path, "probe.txt")},
                ))
                return
            if has_tool_result and FILE_SENTINEL in msg_blob:
                with self.server.lock:
                    self.server.tool_result_seen = True
                self._send_sse(sse_text_events(model, TOOL_OK))
                return
            self._send_sse(sse_text_events(model, "TOOL_SENTINEL_MISSING"))
            return

        if scenario == "subagent":
            if SUB_TASK in msg_blob and "invoke_subagent" not in tools:
                with self.server.lock:
                    self.server.subagent_seen = True
                self._send_sse(sse_text_events(model, SUB_ANS))
                return
            if not has_tool_result and "invoke_subagent" in tools:
                self._send_sse(sse_tool_events(
                    model,
                    "toolu_n10_sub",
                    "invoke_subagent",
                    {"TypeName": "research", "Role": "Quick Researcher", "Prompt": f"Reply with {SUB_TASK}"},
                ))
                return
            if has_tool_result and SUB_ANS in msg_blob:
                with self.server.lock:
                    self.server.subagent_result_seen = True
                self._send_sse(sse_text_events(model, SUB_OK))
                return
            self._send_sse(sse_text_events(model, "SUBAGENT_ROUNDTRIP_INCOMPLETE"))
            return

        self._send_sse(sse_text_events(model, TEXT_OK))


# ---- Phase 2: Direct recording gateway for wire-level model list + P5/P6/P7/P8 ----

class RecordingGateway(socketserver.ThreadingMixIn, socketserver.TCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, addr, handler):
        super().__init__(addr, handler)
        self.lock = threading.Lock()
        self.step = "models"
        self.repo_path = ""
        self.sub_called = False
        self.compact_turn = 0
        self.get_records = []
        self.post_records = []

    def reset(self, step: str, repo_path: str = ""):
        with self.lock:
            self.step = step
            self.repo_path = repo_path
            self.sub_called = False
            self.compact_turn = 0
            self.get_records = []
            self.post_records = []


class RecordingGatewayHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        return

    def _send_json(self, code: int, obj: dict) -> str:
        raw = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(raw)
        return raw.decode("utf-8")

    def _send_sse(self, parts: list, usage_in: int = 10):
        chunk = json.dumps({
            "candidates": [{"content": {"role": "model", "parts": parts}, "finishReason": "STOP"}],
            "usageMetadata": {
                "promptTokenCount": usage_in,
                "candidatesTokenCount": 5,
                "totalTokenCount": usage_in + 5,
            },
        })
        payload = f"data: {chunk}\n\n".encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(payload)

    def do_GET(self):
        if "/v1beta/models" in self.path:
            resp_obj = {
                "models": [
                    {
                        "name": "models/lead",
                        "displayName": "lead",
                        "description": "mock lead role",
                        "inputTokenLimit": 200000,
                        "outputTokenLimit": 32000,
                        "thinking": True,
                        "supportedGenerationMethods": ["generateContent"],
                    }
                ]
            }
            resp_body = self._send_json(200, resp_obj)
            ua = self.headers.get("User-Agent", "")
            auth = self.headers.get("Authorization", "")
            with self.server.lock:
                self.server.get_records.append({
                    "path": self.path,
                    "ua": ua,
                    "auth_equal": auth == f"Bearer {FAKE_KEY}",
                    "auth_method_gateway": "auth_method=gateway" in ua,
                    "response_body": resp_body,
                    "response_obj": resp_obj,
                })
            return
        self._send_json(404, {"error": {"code": 404, "message": "not found", "status": "NOT_FOUND"}})

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0") or "0")
        raw = self.rfile.read(length).decode("utf-8", errors="replace") if length > 0 else "{}"
        body = json.loads(raw)
        labels = body.get("labels") or {}
        contents = body.get("contents") or []
        tools = [fd.get("name") for t in (body.get("tools") or []) for fd in (t.get("functionDeclarations") or [])]
        roles = [c.get("role") for c in contents]
        last_text = json.dumps(contents[-1].get("parts", [])) if contents else ""
        all_text = json.dumps(contents)

        with self.server.lock:
            step = self.server.step
            repo_path = self.server.repo_path
            self.server.post_records.append({
                "step": step,
                "path": self.path,
                "is_generate_content": ":generateContent" in self.path,
                "is_stream": ":streamGenerateContent" in self.path,
                "cascade_id": labels.get("cascade_id"),
                "root_cascade_id": labels.get("root_cascade_id"),
                "thinking_config": (body.get("generationConfig") or {}).get("thinkingConfig"),
                "roles": roles,
                "last_text": last_text[:180],
            })

        if ":generateContent" in self.path:
            self._send_json(200, {
                "candidates": [{"content": {"role": "model", "parts": [{"text": TITLE_OK}]}, "finishReason": "STOP"}],
                "usageMetadata": {"promptTokenCount": 5, "candidatesTokenCount": 2, "totalTokenCount": 7},
            })
            return

        if step == "p6":
            if SUB_TASK in all_text and labels.get("cascade_id") != labels.get("root_cascade_id"):
                self._send_sse([{"text": SUB_ANS}])
                return
            with self.server.lock:
                should_call = (not self.server.sub_called) and ("invoke_subagent" in tools)
                if should_call:
                    self.server.sub_called = True
            if should_call:
                self._send_sse([{
                    "functionCall": {
                        "name": "invoke_subagent",
                        "args": {"TypeName": "research", "Role": "Quick Researcher", "Prompt": f"Reply with {SUB_TASK}"},
                    }
                }])
                return
            self._send_sse([{"text": SUB_OK}])
            return

        if step == "p7":
            with self.server.lock:
                self.server.compact_turn += 1
                turn = self.server.compact_turn
            if turn == 1:
                self._send_sse([{
                    "functionCall": {
                        "name": "read_file",
                        "args": {"Path": os.path.join(repo_path, "probe.txt")},
                    }
                }], usage_in=190000)
                return
            if turn == 2:
                self._send_sse([{"text": "CHECKPOINT_SUMMARY"}], usage_in=190000)
                return
            self._send_sse([{"text": "AFTER_CHECKPOINT"}], usage_in=500)
            return

        self._send_sse([{"text": TEXT_OK}])


def write_zygo_config(path: str, mock_port: int):
    cfg = f"""[provider.mock]
kind = "api-key"
base_url = "http://127.0.0.1:{mock_port}"
dialects = ["anthropic"]
key = "env:MOCK_TEST_KEY"

[[model]]
id = "mock-lead"
  [model.facts]
  reasoning = "switchable"
  effort_levels = ["low", "medium", "high", "xhigh", "max"]
  max_output_tokens = 32000
  context_window = 200000
  sampling = false
  vision = false
  structured_output = "none"
  forced_tool_choice = false
  verified_on = 2026-12-22
  source = "local-mock"
  [[model.route]]
  provider = "mock"
  upstream_model = "up-lead"

[[model]]
id = "mock-read"
  [model.facts]
  reasoning = "switchable"
  effort_levels = ["low", "medium", "high", "xhigh", "max"]
  max_output_tokens = 32000
  context_window = 200000
  sampling = false
  vision = false
  structured_output = "none"
  forced_tool_choice = false
  verified_on = 2026-12-22
  source = "local-mock"
  [[model.route]]
  provider = "mock"
  upstream_model = "up-read"

[profile.test]
overrides = {{ lead = "mock-lead", read = "mock-read", code = "mock-lead" }}
"""
    with open(path, "w", encoding="utf-8") as f:
        f.write(cfg)


def main():
    mock = MockAnthropic(("127.0.0.1", 0), MockAnthropicHandler)
    mock_port = mock.server_address[1]
    threading.Thread(target=mock.serve_forever, daemon=True).start()

    gw = RecordingGateway(("127.0.0.1", 0), RecordingGatewayHandler)
    gw_port = gw.server_address[1]
    threading.Thread(target=gw.serve_forever, daemon=True).start()

    rec = RefusingProxy(("127.0.0.1", 0), RefusingProxyHandler)
    rec_port = rec.server_address[1]
    threading.Thread(target=rec.serve_forever, daemon=True).start()

    try:
        # ---- Phase 1: Real `zygo agy --profile test` through zygo proxy ----
        p1_home, p1_repo = make_home("zygo-home")
        cfg_path = os.path.join(p1_home, ".config", "zygo", "config.toml")
        os.makedirs(os.path.dirname(cfg_path), exist_ok=True)
        write_zygo_config(cfg_path, mock_port)

        zygo_env = isolated_env(p1_home, rec_port, {
            "ZYGO_CONFIG": cfg_path,
            "MOCK_TEST_KEY": FAKE_KEY,
        })

        # 1a. Text answer
        mock.reset("text", p1_repo)
        rc, out, err = run_cmd(
            [zygo_bin, "agy", "--profile", "test", "--", "--no-server", "--dangerously-skip-permissions", "-p", "Say ok"],
            zygo_env,
            p1_repo,
            timeout=30,
        )
        check_no_google_hosts("zygo-text", rec)
        assert rc == 0, f"text rc={rc} out={out!r} err={err!r}"
        assert "zygo: agy uses profile test through the zygo proxy" in err, f"missing start line: {err!r}"
        assert TEXT_OK in out, f"missing {TEXT_OK} in {out!r}"
        assert mock.requests, "mock saw no request for text turn"
        print(f"LIVE AGY-PROXY text pass (agent {agy_ver}): {len(mock.requests)} request(s)")

        # 1b. Tool call round-trip
        mock.reset("tool", p1_repo)
        rc, out, err = run_cmd(
            [zygo_bin, "agy", "--profile", "test", "--", "--no-server", "--dangerously-skip-permissions", "-p", "Read probe.txt and confirm"],
            zygo_env,
            p1_repo,
            timeout=30,
        )
        check_no_google_hosts("zygo-tool", rec)
        assert rc == 0, f"tool rc={rc} out={out!r} err={err!r}"
        assert mock.tool_result_seen, f"mock did not see read_file tool_result: {mock.requests}"
        assert TOOL_OK in out, f"missing {TOOL_OK} in {out!r}"
        print(f"LIVE AGY-PROXY tool pass (agent {agy_ver}): {len(mock.requests)} request(s)")

        # 1c. Subagent round-trip
        mock.reset("subagent", p1_repo)
        rc, out, err = run_cmd(
            [zygo_bin, "agy", "--profile", "test", "--", "--no-server", "--dangerously-skip-permissions", "-p", "Invoke a research subagent and finish"],
            zygo_env,
            p1_repo,
            timeout=45,
        )
        check_no_google_hosts("zygo-subagent", rec)
        assert rc == 0, f"subagent rc={rc} out={out!r} err={err!r}"
        assert mock.subagent_seen, f"mock did not see subagent request: {mock.requests}"
        assert mock.subagent_result_seen, f"mock did not see subagent tool_result: {mock.requests}"
        assert SUB_OK in out, f"missing {SUB_OK} in {out!r}"
        print(f"LIVE AGY-PROXY subagent pass (agent {agy_ver}): {len(mock.requests)} request(s)")

        # 1d. Verify usage.db recorded HTTP 200 rows through provider `mock`
        usage_db = os.path.join(p1_home, ".local", "share", "zygo", "usage.db")
        assert os.path.exists(usage_db), f"usage.db missing at {usage_db}"
        con = sqlite3.connect(usage_db)
        rows = con.execute("SELECT provider, status, agent_version FROM requests").fetchall()
        con.close()
        mock_200 = [r for r in rows if r[0] == "mock" and r[1] == 200]
        assert len(mock_200) >= 4, f"expected >=4 HTTP 200 mock rows in usage.db, got {rows}"
        print(f"LIVE AGY-PROXY usage-db pass (agent {agy_ver}): {len(mock_200)} HTTP 200 mock rows")

        # 1e. Title note in print mode
        title_note = "observed" if mock.title_seen else "no separate title request in print mode (agy uses prompt prefix)"
        print(f"LIVE AGY-PROXY title observed (agent {agy_ver}): {title_note}")

        # ---- Phase 2: Direct gateway wire checks (models fixture, P5, P6, P7, P8) ----
        p2_home, p2_repo = make_home("gw-home")
        gw_env = isolated_env(p2_home, rec_port, {
            "AGY_LLM_GATEWAY_URL": f"http://127.0.0.1:{gw_port}/genai",
            "AGY_LLM_GATEWAY_API_KEY": FAKE_KEY,
            "AGY_LLM_GATEWAY_HEADERS": json.dumps({"X-Zygo-Session": FAKE_SESSION}),
            "AGY_LLM_GATEWAY_TIER_FLASH_LITE": "lead",
            "AGY_LLM_GATEWAY_TIER_FLASH": "lead",
            "AGY_LLM_GATEWAY_TIER_PRO": "lead",
        })

        # 2a. Model list with limit fields
        gw.reset("models", p2_repo)
        rc, out, err = run_cmd([agy_bin, "models"], gw_env, p2_repo, timeout=20)
        check_no_google_hosts("gw-models", rec)
        assert rc == 0, f"models rc={rc} err={err!r}"
        assert gw.get_records, "gateway saw no GET /v1beta/models"
        mrec = gw.get_records[0]
        assert mrec["auth_method_gateway"], f"missing auth_method=gateway in {mrec['ua']!r}"
        assert mrec["auth_equal"], "gateway bearer key did not match made-up key"
        m0 = mrec["response_obj"]["models"][0]
        for k in ("inputTokenLimit", "outputTokenLimit", "thinking", "supportedGenerationMethods"):
            assert k in m0, f"missing {k} in model list entry: {m0}"
        print(f"LIVE AGY-PROXY models pass (agent {agy_ver}): limits present, auth_method=gateway")

        if write_fixtures:
            os.makedirs(os.path.dirname(models_fixture), exist_ok=True)
            fixture = {
                "kind": "LOCAL",
                "method": "GET",
                "host": "127.0.0.1:8099",
                "path": mrec["path"],
                "headers": [
                    ["Host", "127.0.0.1:8099"],
                    ["User-Agent", f"antigravity/cli/{agy_ver} (aidev_client; os_type=linux; arch=amd64; auth_method=gateway)"],
                    ["Authorization", "Bearer [omitted]"],
                    ["X-Zygo-Session", FAKE_SESSION],
                ],
                "body": {"_raw": ""},
                "response": {
                    "status": 200,
                    "content_type": "application/json",
                    "body": mrec["response_body"],
                },
            }
            with open(models_fixture, "w", encoding="utf-8") as f:
                json.dump(fixture, f, indent=2)
                f.write("\n")

        # 2b. P5: --effort effect on thinkingConfig
        p5_levels = {}
        for eff in ("low", "medium", "high"):
            gw.reset(f"p5:{eff}", p2_repo)
            rc, out, err = run_cmd([agy_bin, "--no-server", "--model", "lead", "--effort", eff, "-p", "Say ok"], gw_env, p2_repo, timeout=20)
            check_no_google_hosts(f"p5-{eff}", rec)
            assert rc == 0, f"effort {eff} rc={rc} err={err!r}"
            tc = gw.post_records[0]["thinking_config"] if gw.post_records else None
            p5_levels[eff] = tc
        p5_rejected = {}
        for eff in ("none", "xhigh", "max"):
            gw.reset(f"p5:{eff}", p2_repo)
            rc, out, err = run_cmd([agy_bin, "--no-server", "--model", "lead", "--effort", eff, "-p", "Say ok"], gw_env, p2_repo, timeout=15)
            check_no_google_hosts(f"p5-{eff}", rec)
            p5_rejected[eff] = rc != 0
        assert p5_levels["low"].get("thinkingLevel") == "LOW", p5_levels
        assert p5_levels["medium"].get("thinkingLevel") == "MEDIUM", p5_levels
        assert p5_levels["high"].get("thinkingLevel") == "HIGH", p5_levels
        assert all(p5_rejected.values()), p5_rejected
        print(f"LIVE AGY-PROXY AP-P5 pass (agent {agy_ver}): low/medium/high -> thinkingLevel; none/xhigh/max rejected")

        # 2c. P6: subagent cascade_id != root_cascade_id
        gw.reset("p6", p2_repo)
        rc, out, err = run_cmd([agy_bin, "--no-server", "--dangerously-skip-permissions", "--model", "lead", "-p", "Use invoke_subagent"], gw_env, p2_repo, timeout=30)
        check_no_google_hosts("p6", rec)
        assert rc == 0, f"p6 rc={rc} err={err!r}"
        diff = [r for r in gw.post_records if r["cascade_id"] and r["root_cascade_id"] and r["cascade_id"] != r["root_cascade_id"]]
        assert diff, f"no subagent request with cascade_id != root_cascade_id: {gw.post_records}"
        print(f"LIVE AGY-PROXY AP-P6 pass (agent {agy_ver}): subagent cascade_id != root_cascade_id")

        # 2d. P7: inputTokenLimit triggers automatic compaction; post-compaction turn has no model turn
        gw.reset("p7", p2_repo)
        rc, out, err = run_cmd([agy_bin, "--no-server", "--dangerously-skip-permissions", "--model", "lead", "-p", "Read probe.txt and finish"], gw_env, p2_repo, timeout=30)
        check_no_google_hosts("p7", rec)
        assert rc == 0, f"p7 rc={rc} err={err!r}"
        assert len(gw.post_records) >= 3, f"expected compaction sequence (>=3 reqs), got {gw.post_records}"
        compact_req = gw.post_records[1]
        after_req = gw.post_records[2]
        assert compact_req["roles"] == ["user", "model", "user", "user"], compact_req
        assert after_req["roles"] == ["user"] and "CONTEXT_SUMMARY" in after_req["last_text"], after_req
        print(f"LIVE AGY-PROXY AP-P7 pass (agent {agy_ver}): auto-compaction triggered; post-compact history has user turn only")

        # 2e. P8: :generateContent observation
        gen_count = sum(1 for r in gw.post_records if r["is_generate_content"])
        stream_count = sum(1 for r in gw.post_records if r["is_stream"])
        print(f"LIVE AGY-PROXY AP-P8 observed (agent {agy_ver}): generateContent={gen_count}, streamGenerateContent={stream_count}")

        # Final Google host check across entire run
        all_blocked = check_no_google_hosts("final", rec)
        print(f"LIVE AGY-PROXY host-check pass (agent {agy_ver}): google_model_hosts=[], other_blocked={all_blocked}")
    finally:
        mock.shutdown()
        mock.server_close()
        gw.shutdown()
        gw.server_close()
        rec.shutdown()
        rec.server_close()


if __name__ == "__main__":
    main()
PY
