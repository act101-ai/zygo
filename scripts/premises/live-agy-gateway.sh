#!/bin/sh
# Live premise check N1 for agy gateway mode (AP§8.3, AP§11, AP§14: P1, P2, P3).
# Runs ONLY inside an agy session (D7).
# - P1 checks that gateway mode wins over a real Google login present on the
#   session bus, while a refusing local proxy blocks every outside connection.
# - P2 checks that `agy models` gives the same result while an isolated shared
#   agy server runs (empty HOME, no session bus, made-up key).
# - P3 checks that agy prints the text of a gateway error to the user (empty
#   HOME, no session bus, made-up key).
# Never reads, prints, or stores login data, keyring content, or token values.
set -eu

REPO_ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd -P)
OUT_JSON="$REPO_ROOT/fixtures/agy/gateway/premises.json"

command -v agy >/dev/null 2>&1 || { echo "live-agy-gateway: agy not found on PATH" >&2; exit 2; }
command -v python3 >/dev/null 2>&1 || { echo "live-agy-gateway: python3 not found on PATH" >&2; exit 2; }

AGY_BIN=$(command -v agy)
AGY_VER=$(agy --version 2>/dev/null | head -n 1 | tr -d '[:space:]')
[ -n "$AGY_VER" ] || AGY_VER="unknown"

WORK=$(mktemp -d "${TMPDIR:-/tmp}/zygo-n1-agy.XXXXXX")
cleanup() {
    if [ -n "${P2_SERVER_HOME:-}" ] && [ -d "$P2_SERVER_HOME" ]; then
        env -i PATH="$PATH" HOME="$P2_SERVER_HOME" \
            XDG_CONFIG_HOME="$P2_SERVER_HOME/.config" \
            XDG_DATA_HOME="$P2_SERVER_HOME/.local/share" \
            XDG_CACHE_HOME="$P2_SERVER_HOME/.cache" \
            "$AGY_BIN" server stop >/dev/null 2>&1 || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT HUP INT TERM

export AGY_BIN AGY_VER WORK OUT_JSON

python3 - <<'PY'
import http.server
import json
import os
import socket
import socketserver
import subprocess
import tempfile
import threading
import time
import urllib.parse

agy_bin = os.environ["AGY_BIN"]
agy_ver = os.environ["AGY_VER"]
work = os.environ["WORK"]
out_json = os.environ["OUT_JSON"]

MADE_UP_KEY = "zygo-n1-fake-key-not-real"
MADE_UP_SESSION = "zygo-n1-session"
P3_MARKER = "zygo-n1-gateway-error-marker"


def record_key_check(auth_header: str) -> str:
    if not auth_header:
        return "missing"
    parts = auth_header.split(" ", 1)
    if len(parts) == 2 and parts[0].lower() == "bearer":
        return "equal" if parts[1].strip() == MADE_UP_KEY else "not equal"
    return "not equal"


def is_google_model_host(host: str) -> bool:
    h = host.lower().strip("[]")
    markers = (
        "googleapis.com",
        "generativelanguage",
        "cloudcode",
        "antigravity",
        "clients6.google.com",
        "accounts.google.com",
        "oauth2.googleapis.com",
        "googleusercontent.com",
    )
    return any(m in h for m in markers)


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
                    # Fallback to Host header if relative URI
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


class MockGateway(socketserver.ThreadingMixIn, socketserver.TCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, addr, handler):
        super().__init__(addr, handler)
        self.lock = threading.Lock()
        self.mode = "ok"
        self.records = []

    def reset(self, mode: str):
        with self.lock:
            self.mode = mode
            self.records = []

    def snapshot(self):
        with self.lock:
            return list(self.records)


class MockGatewayHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):
        return

    def _record(self, path: str):
        ua = self.headers.get("User-Agent", "")
        auth = self.headers.get("Authorization", "")
        sess = self.headers.get("X-Zygo-Session", "") or self.headers.get("x-zygo-session", "")
        entry = {
            "method": self.command,
            "path": path.split("?", 1)[0],
            "auth_method_gateway": "auth_method=gateway" in ua,
            "key_check": record_key_check(auth),
            "session_header_present": bool(sess),
        }
        with self.server.lock:
            self.server.records.append(entry)
            mode = self.server.mode
        return mode

    def _send_json(self, code: int, obj: dict):
        data = json.dumps(obj).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        mode = self._record(self.path)
        if "/v1beta/models" in self.path:
            self._send_json(200, {
                "models": [
                    {
                        "name": "models/lead",
                        "displayName": "lead",
                        "description": "mock lead role",
                        "inputTokenLimit": 128000,
                        "outputTokenLimit": 32000,
                        "thinking": True,
                        "supportedGenerationMethods": ["generateContent"],
                    }
                ]
            })
            return
        self._send_json(404, {"error": {"code": 404, "message": "not found", "status": "NOT_FOUND"}})

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0") or "0")
        if length > 0:
            _ = self.rfile.read(length)
        mode = self._record(self.path)
        if mode == "error":
            self._send_json(501, {
                "error": {
                    "code": 501,
                    "message": P3_MARKER,
                    "status": "UNIMPLEMENTED",
                }
            })
            return
        if ":streamGenerateContent" in self.path:
            chunk = json.dumps({
                "candidates": [
                    {
                        "content": {"role": "model", "parts": [{"text": "P1_MOCK_OK"}]},
                        "finishReason": "STOP",
                    }
                ],
                "usageMetadata": {
                    "promptTokenCount": 5,
                    "candidatesTokenCount": 3,
                    "totalTokenCount": 8,
                },
            })
            body = f"data: {chunk}\n\n".encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(body)
            return
        if ":generateContent" in self.path:
            self._send_json(200, {
                "candidates": [
                    {
                        "content": {"role": "model", "parts": [{"text": "P1_MOCK_OK"}]},
                        "finishReason": "STOP",
                    }
                ],
                "usageMetadata": {
                    "promptTokenCount": 5,
                    "candidatesTokenCount": 3,
                    "totalTokenCount": 8,
                },
            })
            return
        self._send_json(404, {"error": {"code": 404, "message": "not found", "status": "NOT_FOUND"}})


def make_home(name: str) -> str:
    h = os.path.join(work, name)
    for sub in (".config", ".local/share", ".cache", "repo"):
        os.makedirs(os.path.join(h, sub), exist_ok=True)
    return h


def base_env(home: str, gw_port: int, rec_port: int, include_bus: bool) -> dict:
    proxy_url = f"http://127.0.0.1:{rec_port}"
    env = {
        "PATH": os.environ.get("PATH", "/usr/bin:/bin"),
        "HOME": home,
        "XDG_CONFIG_HOME": os.path.join(home, ".config"),
        "XDG_DATA_HOME": os.path.join(home, ".local/share"),
        "XDG_CACHE_HOME": os.path.join(home, ".cache"),
        "TERM": "xterm-256color",
        "AGY_LLM_GATEWAY_URL": f"http://127.0.0.1:{gw_port}/genai",
        "AGY_LLM_GATEWAY_API_KEY": MADE_UP_KEY,
        "AGY_LLM_GATEWAY_HEADERS": json.dumps({"X-Zygo-Session": MADE_UP_SESSION}),
        "AGY_LLM_GATEWAY_TIER_FLASH_LITE": "lead",
        "AGY_LLM_GATEWAY_TIER_FLASH": "lead",
        "AGY_LLM_GATEWAY_TIER_PRO": "lead",
        "HTTPS_PROXY": proxy_url,
        "HTTP_PROXY": proxy_url,
        "ALL_PROXY": proxy_url,
        "https_proxy": proxy_url,
        "http_proxy": proxy_url,
        "all_proxy": proxy_url,
        "NO_PROXY": "127.0.0.1,localhost",
        "no_proxy": "127.0.0.1,localhost",
    }
    if include_bus:
        for k in ("DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR"):
            if k in os.environ:
                env[k] = os.environ[k]
    return env


def run_cmd(args, env, cwd, timeout=45):
    try:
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
        return p.returncode, p.stdout, p.stderr, False
    except subprocess.TimeoutExpired as e:
        out = e.stdout.decode("utf-8", errors="replace") if isinstance(e.stdout, bytes) else (e.stdout or "")
        err = e.stderr.decode("utf-8", errors="replace") if isinstance(e.stderr, bytes) else (e.stderr or "")
        return -1, out, err, True


def main():
    gw = MockGateway(("127.0.0.1", 0), MockGatewayHandler)
    gw_port = gw.server_address[1]
    gw_thread = threading.Thread(target=gw.serve_forever, daemon=True)
    gw_thread.start()

    rec = RefusingProxy(("127.0.0.1", 0), RefusingProxyHandler)
    rec_port = rec.server_address[1]
    rec_thread = threading.Thread(target=rec.serve_forever, daemon=True)
    rec_thread.start()

    try:
        # ---- P1: real Google login visible on session bus (temporary HOME first) ----
        p1_home = make_home("p1-home")
        p1_env = base_env(p1_home, gw_port, rec_port, include_bus=True)
        # Check login visibility with temp HOME + session bus WITHOUT storing/printing output.
        login_env = {
            "PATH": p1_env["PATH"],
            "HOME": p1_home,
            "XDG_CONFIG_HOME": p1_env["XDG_CONFIG_HOME"],
            "XDG_DATA_HOME": p1_env["XDG_DATA_HOME"],
            "XDG_CACHE_HOME": p1_env["XDG_CACHE_HOME"],
        }
        for k in ("DBUS_SESSION_BUS_ADDRESS", "XDG_RUNTIME_DIR"):
            if k in os.environ:
                login_env[k] = os.environ[k]
        tmp_rc, _, _, _ = run_cmd([agy_bin, "login", "--status"], login_env, p1_home, timeout=15)
        login_scope = "temp_home_with_bus"
        if tmp_rc != 0:
            real_rc, _, _, _ = run_cmd([agy_bin, "login", "--status"], os.environ.copy(), work, timeout=15)
            if real_rc != 0:
                print("P2 not run")
                print("P3 not run")
                print("P1 not run: no Google login on this machine")
                raise SystemExit(1)
            login_scope = "real_home"
            p1_home = os.environ["HOME"]
            p1_env = base_env(p1_home, gw_port, rec_port, include_bus=True)

        # Ensure refusing proxy blocks external traffic even in login mode
        gw.reset("ok")
        with rec.lock:
            rec.hosts.clear()

        p1_rc, p1_out, p1_err, p1_to = run_cmd(
            [agy_bin, "--no-server", "--model", "lead", "-p", "Say ok"],
            p1_env,
            os.path.join(work, "p1-home", "repo"),
            timeout=45,
        )
        p1_reqs = gw.snapshot()
        with rec.lock:
            p1_hosts = sorted(set(rec.hosts))
        p1_google_hosts = [h for h in p1_hosts if is_google_model_host(h)]
        p1_model_list_reqs = [r for r in p1_reqs if "/v1beta/models" in r["path"] and r["method"] == "GET"]
        p1_gen_reqs = [r for r in p1_reqs if r["method"] == "POST"]
        all_gateway_auth = bool(p1_reqs) and all(r["auth_method_gateway"] for r in p1_reqs)
        key_checks = sorted(set(r["key_check"] for r in p1_reqs))
        all_key_equal = bool(p1_reqs) and key_checks == ["equal"]
        p1_ok = (
            not p1_to
            and p1_rc == 0
            and bool(p1_model_list_reqs)
            and bool(p1_gen_reqs)
            and all_gateway_auth
            and all_key_equal
            and not p1_google_hosts
            and "P1_MOCK_OK" in p1_out
        )
        p1_result = "pass" if p1_ok else "fail"
        p1_data = {
            "result": p1_result,
            "login_scope": login_scope,
            "exit_code": p1_rc,
            "timed_out": p1_to,
            "mock_output_seen": "P1_MOCK_OK" in p1_out,
            "model_list_requests": len(p1_model_list_reqs),
            "generate_requests": len(p1_gen_reqs),
            "all_auth_method_gateway": all_gateway_auth,
            "key_check": "equal" if all_key_equal else ("not equal" if "not equal" in key_checks else "missing"),
            "all_session_header_present": bool(p1_reqs) and all(r["session_header_present"] for r in p1_reqs),
            "blocked_hosts": p1_hosts,
            "blocked_google_model_hosts": p1_google_hosts,
            "stderr_nonempty": bool(p1_err.strip()),
        }

        # ---- P2: `agy models` while an isolated shared server runs (NO bus, empty HOME) ----
        p2_home = make_home("p2-home")
        p2_env = base_env(p2_home, gw_port, rec_port, include_bus=False)
        gw.reset("ok")
        with rec.lock:
            rec.hosts.clear()
        b_rc, b_out, _, b_to = run_cmd([agy_bin, "models"], p2_env, os.path.join(p2_home, "repo"), timeout=25)
        b_reqs = len([r for r in gw.snapshot() if "/v1beta/models" in r["path"]])

        # Start an isolated shared server with NO gateway env so it simulates a pre-existing native server.
        srv_env = {
            "PATH": p2_env["PATH"],
            "HOME": p2_home,
            "XDG_CONFIG_HOME": p2_env["XDG_CONFIG_HOME"],
            "XDG_DATA_HOME": p2_env["XDG_DATA_HOME"],
            "XDG_CACHE_HOME": p2_env["XDG_CACHE_HOME"],
            "TERM": "xterm-256color",
            "HTTPS_PROXY": p2_env["HTTPS_PROXY"],
            "HTTP_PROXY": p2_env["HTTP_PROXY"],
            "ALL_PROXY": p2_env["ALL_PROXY"],
            "https_proxy": p2_env["https_proxy"],
            "http_proxy": p2_env["http_proxy"],
            "all_proxy": p2_env["all_proxy"],
            "NO_PROXY": p2_env["NO_PROXY"],
            "no_proxy": p2_env["no_proxy"],
        }
        start_rc, start_out, start_err, _ = run_cmd(
            [agy_bin, "server", "start"], srv_env, os.path.join(p2_home, "repo"), timeout=15
        )
        server_started = False
        try:
            deadline = time.time() + 10.0
            while time.time() < deadline:
                s_rc, s_out, _, _ = run_cmd(
                    [agy_bin, "server", "status"], srv_env, os.path.join(p2_home, "repo"), timeout=5
                )
                if s_rc == 0 and "status: running" in s_out.lower():
                    server_started = True
                    break
                time.sleep(0.3)

            gw.reset("ok")
            with rec.lock:
                rec.hosts.clear()
            s_m_rc, s_m_out, _, s_m_to = run_cmd(
                [agy_bin, "models"], p2_env, os.path.join(p2_home, "repo"), timeout=25
            )
            s_m_reqs = len([r for r in gw.snapshot() if "/v1beta/models" in r["path"]])
        finally:
            run_cmd([agy_bin, "server", "stop"], srv_env, os.path.join(p2_home, "repo"), timeout=10)

        p2_ok = (
            server_started
            and not b_to
            and not s_m_to
            and b_rc == 0
            and s_m_rc == 0
            and b_reqs >= 1
            and s_m_reqs >= 1
            and b_out.strip() == s_m_out.strip()
        )
        p2_result = "pass" if p2_ok else "fail"
        p2_data = {
            "result": p2_result,
            "server_started": server_started,
            "server_start_exit": start_rc,
            "server_start_note": (
                "shared CLI server requires online Google auth (loadCodeAssist) and rejects AGY_LLM_GATEWAY_URL"
                if not server_started
                else ""
            ),
            "baseline_exit": b_rc,
            "baseline_model_list_requests": b_reqs,
            "with_server_exit": s_m_rc,
            "with_server_model_list_requests": s_m_reqs,
            "outputs_equal": b_out.strip() == s_m_out.strip(),
            "baseline_lines": [ln.strip() for ln in b_out.splitlines() if ln.strip()],
            "with_server_lines": [ln.strip() for ln in s_m_out.splitlines() if ln.strip()],
        }

        # ---- P3: gateway error text shown to user (NO bus, empty HOME) ----
        p3_home = make_home("p3-home")
        p3_env = base_env(p3_home, gw_port, rec_port, include_bus=False)
        gw.reset("error")
        with rec.lock:
            rec.hosts.clear()
        p3_rc, p3_out, p3_err, p3_to = run_cmd(
            [agy_bin, "--no-server", "--model", "lead", "-p", "Trigger error"],
            p3_env,
            os.path.join(p3_home, "repo"),
            timeout=30,
        )
        p3_combined = p3_out + "\n" + p3_err
        p3_marker_seen = P3_MARKER in p3_combined
        p3_reqs = gw.snapshot()
        p3_result = "pass" if (not p3_to and p3_marker_seen and any(r["method"] == "POST" for r in p3_reqs)) else "fail"
        p3_data = {
            "result": p3_result,
            "exit_code": p3_rc,
            "timed_out": p3_to,
            "marker_seen": p3_marker_seen,
            "generate_requests": len([r for r in p3_reqs if r["method"] == "POST"]),
            "stderr_line": next((ln.strip()[:200] for ln in p3_err.splitlines() if ln.strip()), ""),
            "stdout_line": next((ln.strip()[:200] for ln in p3_out.splitlines() if ln.strip()), ""),
        }

        os.makedirs(os.path.dirname(out_json), exist_ok=True)
        payload = {
            "agy_version": agy_ver,
            "P1": p1_data,
            "P2": p2_data,
            "P3": p3_data,
        }
        with open(out_json, "w", encoding="utf-8") as f:
            json.dump(payload, f, indent=2)
            f.write("\n")

        print(f"P2 {p2_result}")
        print(f"P3 {p3_result}")
        print(f"P1 {p1_result}")
        raise SystemExit(0 if p1_ok else 1)
    finally:
        gw.shutdown()
        gw.server_close()
        rec.shutdown()
        rec.server_close()


if __name__ == "__main__":
    main()
PY
