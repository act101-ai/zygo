#!/bin/sh
# Premises PA1, PA2, PA3 (auth providers design A§7, A§5.6; node AP-2, D4): the Codex backend request, the
# form of ~/.codex/auth.json and its refresh, and the model list of the operator's ChatGPT login.
# Usage: sh scripts/premises/live-codex-login.sh
# Writes fixtures/codex-login/result.json (the record: codex_version, date, pa1, pa2, pa3; the keys of the
# Produces line of node AP-2) and fixtures/codex-login/requests.json (one line for each request the recorder
# saw in the live run, and each variant it sent). It writes no record when the live model request got no
# 200 answer, when the model list is empty, when Codex asked for a refresh in the live run, when a hashed
# file of ~/.codex that the run could change (auth.json, config.toml) changed, or when an output holds a
# token, the refresh token or the account id of the login.
#
# Method. One recorder on 127.0.0.1 (written to the run folder from the text below; it uses the helpers of
# tls_recorder.py and mock_upstream.py) is the HTTPS_PROXY of the Codex program. It opens only CONNECT
# chatgpt.com:443 and ends TLS there with a leaf of a CA made for this run (CODEX_CA_CERTIFICATE); every other
# CONNECT target gets 403. CODEX_REFRESH_TOKEN_URL_OVERRIDE points Codex's refresh request at the recorder.
# The recorder writes no header value but a fixed list of plain ones, no token and no body text.
# - Part A (PA2, no secret): four runs of `codex exec`, each with a CODEX_HOME that holds a made-up auth.json
#   of the vendor form (unsigned JWTs with a chosen exp, a made-up refresh token). The recorder answers every
#   model request itself and answers the refresh with made-up tokens. It shows when Codex refreshes, the
#   refresh body and whether Codex stores the new refresh token.
# - Part B (PA1, PA3): one run of `codex exec` on a CODEX_HOME that holds a copy of the login's auth.json only.
#   The recorder sends the model request, the model list and the account check on to chatgpt.com and relays
#   the answers; every other path (analytics, plugins, MCP) gets 404. After the first accepted model request it
#   sends that request again in variants from its own process (the third program), with the bearer value of
#   that request held in memory only: the same request, minimal headers, no account id, no bearer, store
#   true, stream false, no instructions, no store. A refresh request gets 403 and is never sent on.
#
# What this run does to the operator's machine:
# - It reads ~/.codex/auth.json: the key names and value types, the exp and iat claims of the tokens, the plan
#   type claim, and the shape of the refresh token and account id (yes/no only). It prints and writes no
#   value of them. It never runs a login command and never refreshes the token: it stops before Codex starts
#   when the access token expires within one hour.
# - The copy of auth.json lives in the run folder (mode 0600) and is deleted after part B and on every exit.
# - It writes nothing in ~/.codex: Codex runs from a copy of its package (codex_exe), with a scratch HOME and
#   CODEX_HOME, daemon_auto_start and daemon_updates off. It prints the sha256 of each file at the top of
#   ~/.codex before and after; another Codex process of the operator can change its own files meanwhile.
# - Part B sends nine small model requests (one from Codex, eight variants) on the login.
N2_AGENTS=codex
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
FX="$REPO_DIR/fixtures/codex-login"
LOGIN="$OWNER_HOME/.codex"
AUTH="$LOGIN/auth.json"
TO=${PA_CODEX_TIMEOUT:-180}   # seconds for the live run
for _t in python3 openssl timeout; do command -v "$_t" >/dev/null || { echo "live: $_t is not on PATH"; exit 1; }; done

v=$("$CODEX_BIN" --version 2>/dev/null || true)
CODEX_VER=$(printf '%s\n' "$v" | sed -n '1s/^codex-cli \([0-9][0-9.]*\).*$/\1/p')
[ -n "$CODEX_VER" ] || { echo "live: BLOCKED: no codex version from $(agent_show "$v")"; exit 1; }
LIVE_VER=$CODEX_VER
[ -f "$AUTH" ] || { echo "live: BLOCKED: no ChatGPT login ($AUTH is absent); the operator runs codex login (D4)"; exit 1; }

live_run pa-codex
CXB="$RUN/codex-home"   # part B's CODEX_HOME, with the copy of auth.json
REC_PID=""
pa_end() {
  [ -z "$REC_PID" ] || kill "$REC_PID" 2>/dev/null || true
  rm -rf "$CXB" 2>/dev/null || echo "live: could not delete $CXB" >&2
  live_end "$1"
}
trap 'pa_end $?' EXIT
trap 'pa_end 129' HUP
trap 'pa_end 130' INT
trap 'pa_end 141' PIPE
trap 'pa_end 143' TERM
mkdir -p "$RUN/out" "$RUN/tls" "$RUN/tmp"

# hashes <out>: the sha256 of each regular file at the top of ~/.codex, as JSON, and printed.
hashes() {
  python3 -I - "$LOGIN" "$1" <<'PY'
import hashlib, json, os, sys
d, out = sys.argv[1:3]
h = {}
for n in sorted(os.listdir(d)):
    p = os.path.join(d, n)
    if os.path.isfile(p) and not os.path.islink(p):
        s = hashlib.sha256()
        with open(p, "rb") as f:
            for b in iter(lambda: f.read(1 << 20), b""):
                s.update(b)
        h[n] = s.hexdigest()
json.dump(h, open(out, "w"), indent=1)
for n, x in h.items():
    print("  %s  %s" % (x, n))
PY
}
echo "live: sha256 of ~/.codex before:"
hashes "$RUN/hash-before.json"

# The login's facts: key names and value types; exp and iat; plan type; shapes as yes/no. Exit 2: not a
# ChatGPT login; exit 3: the access token expires within one hour.
st=0
python3 -I - "$AUTH" "$RUN/out/auth-facts.json" <<'PY' || st=$?
import base64, json, re, sys, time
d = json.load(open(sys.argv[1]))
def types(v):
    if isinstance(v, dict):
        return {k: types(x) for k, x in v.items()}
    return {type(None): "null", str: "string", bool: "bool", int: "number", float: "number", list: "list"}[type(v)]
def claims(t):
    p = t.split(".")[1]
    return json.loads(base64.urlsafe_b64decode(p + "=" * (-len(p) % 4)))
t = d.get("tokens") if isinstance(d, dict) else None
if d.get("auth_mode") != "chatgpt" or not isinstance(t, dict) or not all(isinstance(t.get(k), str) and t.get(k) for k in ("access_token", "id_token", "account_id", "refresh" + "_token")):
    print("live: BLOCKED: auth.json holds no ChatGPT login (auth_mode, tokens)")
    sys.exit(2)
a, i = claims(t["access_token"]), claims(t["id_token"])
now = int(time.time())
f = {"auth_json_keys": types(d), "access_token_lifetime_s": a["exp"] - a["iat"], "id_token_lifetime_s": i["exp"] - i["iat"],
     "access_token_claims": sorted(a), "plan_type": (i.get("https://api.openai.com/auth") or {}).get("chatgpt_plan_type"),
     "last_refresh_form": "RFC 3339 UTC" if re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d+)?Z", d.get("last_refresh") or "") else "other",
     "refresh_token_form": "three base64url parts joined by dots; the first part is the letters r t" if re.fullmatch(r"rt\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+", t["refresh" + "_token"]) else "other",
     "account_id_form": "uuid" if re.fullmatch(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}", t["account_id"]) else "other"}
json.dump(f, open(sys.argv[2], "w"), indent=1)
left = a["exp"] - now
print("live: access token lifetime %d s, %d s left" % (f["access_token_lifetime_s"], left))
if left < 3600:
    print("live: the access token expires within one hour; run again after Codex has refreshed it (this script never refreshes)")
    sys.exit(3)
PY
[ "$st" -eq 0 ] || exit 1

# The run CA and the leaf for chatgpt.com (umask 077; deleted with the run folder).
(
  umask 077
  cd "$RUN/tls" || exit 1
  openssl req -x509 -newkey rsa:2048 -nodes -days 2 -subj "/CN=zygo live codex CA" \
    -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign" -keyout ca-key.pem -out ca.pem &&
  openssl req -newkey rsa:2048 -nodes -subj "/CN=chatgpt.com" -keyout leaf-key.pem -out leaf.csr &&
  printf 'subjectAltName=DNS:chatgpt.com\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\nsubjectKeyIdentifier=hash\nauthorityKeyIdentifier=keyid,issuer\n' >ext &&
  openssl x509 -req -in leaf.csr -CA ca.pem -CAkey ca-key.pem -CAcreateserial -days 2 -extfile ext -out leaf.pem &&
  chmod 644 ca.pem
) >"$RUN/openssl.log" 2>&1 || { echo "live: openssl could not make the run CA"; exit 1; }

cat >"$RUN/codex_rec.py" <<'REC'
"""PA1-PA3 recorder (AP-2). A loopback HTTP proxy for the Codex program.

Usage: codex_rec.py <premises dir> <mode: mock|forward> <cert> <key> <out.jsonl> <port file>

- CONNECT chatgpt.com:443: answered 200, TLS ended with the run CA's leaf, the requests inside are handled
  below. Any other CONNECT target: 403, recorded (target only).
- POST /oauth/token in plain HTTP (CODEX_REFRESH_TOKEN_URL_OVERRIDE points here): the refresh request.
  Recorded: content type, body form, key names, the values of grant_type, client_id and scope, and whether
  refresh_token equals the synthetic value of the run. mock: answered with a synthetic token reply.
  forward: answered 403 and never sent on (no real refresh).
- Inside the tunnel, mock: /backend-api/codex/responses gets a synthetic SSE reply; other paths 404.
  forward: the paths of FORWARD are sent on to https://chatgpt.com and the reply relayed; other paths 404.
  After the first 200 reply to a POST .../responses, the recorder sends the same request again in variants
  (from this process, with the bearer value of that request held in memory only) and records each status.
- No header value, token, account id or body text is written: header names; values of the names in
  SAFE_HEADERS; for every other header a shape word; a body summary (keys, the values of SAFE_BODY).
"""
import base64
import http.client
import json
import os
import re
import ssl
import sys
import threading
import time
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PREMISES, MODE, CERT, KEY, OUT, PORT_FILE = sys.argv[1:7]
sys.path.insert(0, PREMISES)
from mock_upstream import default_responses_sse  # noqa: E402
from tls_recorder import HOP as TLS_HOP, auth_scheme  # noqa: E402

# tls_recorder's hop-by-hop list without its credential names: this recorder sends the credential on.
HOP = TLS_HOP - {"authorization", "x-api-key"}

HOST = "chatgpt.com"
SYNTH_REFRESH = os.environ.get("PA2_SYNTH_REFRESH", "")
SAFE_HEADERS = {"content-type", "accept", "accept-encoding", "content-encoding", "openai-beta", "originator",
                "version", "user-agent", "x-openai-internal-codex-responses-lite", "connection"}
SAFE_BODY = {"model", "stream", "store", "tool_choice", "parallel_tool_calls", "include", "service_tier",
             "reasoning"}
LOCK = threading.Lock()
# The only paths sent on to the backend in forward mode (the model request, the model list, and the account
# check that Codex needs before a model request); every other path (analytics, plugins, MCP) gets 404.
FORWARD = {"/backend-api/codex/responses", "/backend-api/codex/models", "/backend-api/wham/accounts/check"}
STATE = {"replayed": False}
UUID = re.compile(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")
JWT = re.compile(r"eyJ[A-Za-z0-9_-]{4,}\.[A-Za-z0-9_-]{4,}\.?[A-Za-z0-9_-]*")
UUID_IN = re.compile(r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}")


def write(rec):
    rec["t"] = round(time.time(), 3)
    with LOCK, open(OUT, "a") as f:
        f.write(json.dumps(rec) + "\n")


def shape(v):
    """A word for a header value that is not written."""
    if v is None:
        return None
    if UUID.match(v):
        return "uuid"
    if JWT.fullmatch(v):
        return "jwt"
    if v.startswith("{") or v.startswith("["):
        return "json"
    return "present"


def clean(text, n=240):
    """Vendor text with JWT and UUID forms removed, cut to n characters."""
    return UUID_IN.sub("<uuid>", JWT.sub("<jwt>", text))[:n]


def headers_of(items):
    out = {}
    for k, v in items:
        lk = k.lower()
        if lk == "authorization":
            out[lk] = "scheme " + (auth_scheme(v) or "?")
        elif lk in SAFE_HEADERS:
            out[lk] = v
        else:
            out[lk] = shape(v)
    return out


def decode_body(raw, enc):
    enc = (enc or "").lower().strip()
    if not raw:
        return None, "empty"
    try:
        if enc == "zstd":
            from compression import zstd
            raw = zstd.decompress(raw)
        elif enc == "gzip":
            import gzip
            raw = gzip.decompress(raw)
        elif enc not in ("", "identity"):
            return None, "encoding " + enc
        return json.loads(raw), "json"
    except Exception as e:  # noqa: BLE001
        return None, "undecoded " + type(e).__name__


def body_summary(b):
    if not isinstance(b, dict):
        return None
    s = {"keys": sorted(b)}
    for k in sorted(b):
        v = b[k]
        if k in SAFE_BODY and (not isinstance(v, dict) or all(not isinstance(x, (dict, list)) for x in v.values())):
            s[k] = v
        elif k == "instructions":
            s[k] = {"type": type(v).__name__, "chars": len(v) if isinstance(v, str) else None}
        elif k == "input" and isinstance(v, list):
            s[k] = {"items": len(v), "types": sorted({str(i.get("type") or i.get("role")) for i in v if isinstance(i, dict)})}
        elif k == "tools" and isinstance(v, list):
            s[k] = {"count": len(v), "types": sorted({str(t.get("type")) for t in v if isinstance(t, dict)})}
        elif isinstance(v, dict):
            s[k] = {"keys": sorted(v)}
        else:
            s[k] = {"type": type(v).__name__}
    return s


def events_of(data):
    names = []
    for line in data.decode("utf-8", "replace").splitlines():
        n = None
        if line.startswith("event:"):
            n = line[6:].strip()
        elif line.startswith("data:"):
            try:
                n = json.loads(line[5:].strip()).get("type")
            except Exception:  # noqa: BLE001
                n = None
        if n and n not in names:
            names.append(n)
    return names


def error_of(data):
    try:
        j = json.loads(data)
    except Exception:  # noqa: BLE001
        return clean(data.decode("utf-8", "replace"))
    e = j.get("error") if isinstance(j, dict) else None
    if isinstance(e, dict):
        return clean(str(e.get("message") or e.get("code") or ""))
    if isinstance(j, dict) and "detail" in j:
        return clean(json.dumps(j["detail"]))
    return clean(json.dumps(j))


def upstream(method, path, items, body):
    """One request to https://chatgpt.com; returns (status, headers, data)."""
    c = http.client.HTTPSConnection(HOST, 443, timeout=300, context=ssl.create_default_context())
    c.putrequest(method, path, skip_host=True, skip_accept_encoding=True)
    c.putheader("host", HOST)
    for k, v in items:
        c.putheader(k, v)
    c.putheader("content-length", str(len(body)))
    c.endheaders(body)
    r = c.getresponse()
    data = r.read()
    hdrs = [(k.lower(), v) for k, v in r.getheaders()]
    c.close()
    return r.status, hdrs, data


def replays(path, items, body):
    """The variants of one accepted request. items holds the request's headers (with its credential)."""
    base = [(k, v) for k, v in items if k.lower() not in HOP and k.lower() not in ("accept-encoding", "content-encoding")]
    base.append(("accept-encoding", "identity"))
    minimal_names = {"authorization", "chatgpt-account-id", "content-type", "accept"}
    minimal = [(k, v) for k, v in base if k.lower() in minimal_names] + [("accept-encoding", "identity")]
    no_acct = [(k, v) for k, v in minimal if k.lower() != "chatgpt-account-id"]
    no_auth = [(k, v) for k, v in base if k.lower() != "authorization"]
    cases = [("control", base, body), ("minimal_headers", minimal, body), ("minimal_without_account_id", no_acct, body),
             ("without_authorization", no_auth, body)]
    for name, change in [("store_true", {"store": True}), ("stream_false", {"stream": False})]:
        b = dict(body)
        b.update(change)
        cases.append((name, base, b))
    b = dict(body)
    b.pop("instructions", None)
    cases.append(("without_instructions", base, b))
    b = dict(body)
    b.pop("store", None)
    cases.append(("without_store", base, b))
    for name, hdrs, b in cases:
        raw = json.dumps(b).encode()
        try:
            st, rh, data = upstream("POST", path, hdrs, raw)
        except Exception as e:  # noqa: BLE001
            write({"kind": "replay", "case": name, "error": type(e).__name__})
            continue
        ct = dict(rh).get("content-type", "")
        rec = {"kind": "replay", "case": name, "status": st, "content_type": ct,
               "header_names": sorted({k.lower() for k, _ in hdrs}), "body": body_summary(b)}
        if st == 200:
            rec["events"] = events_of(data)
        else:
            rec["error"] = error_of(data)
        write(rec)


def jwt_part(payload):
    return base64.urlsafe_b64encode(json.dumps(payload).encode()).rstrip(b"=").decode()


def synth_jwt(exp):
    claims = {"exp": exp, "iat": int(time.time()), "email": "pa2@example.invalid",
              "https://api.openai.com/auth": {"chatgpt_account_id": "pa2-synthetic-account",
                                              "chatgpt_plan_type": "pro", "chatgpt_user_id": "pa2-synthetic-user"}}
    return jwt_part({"alg": "none", "typ": "JWT"}) + "." + jwt_part(claims) + ".cGEy"


class Inner(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def _body(self):
        if "chunked" in (self.headers.get("transfer-encoding") or "").lower():
            parts = []
            while True:
                size = int(self.rfile.readline().split(b";")[0].strip() or b"0", 16)
                if size == 0:
                    while self.rfile.readline() not in (b"\r\n", b"\n", b""):
                        pass
                    break
                parts.append(self.rfile.read(size))
                self.rfile.readline()
            return b"".join(parts)
        n = int(self.headers.get("content-length") or 0)
        return self.rfile.read(n) if n else b""

    def _reply(self, code, hdrs, data):
        self.send_response(code)
        for k, v in hdrs:
            if k.lower() not in HOP and k.lower() not in ("content-encoding",):
                self.send_header(k, v)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_any(self):
        raw = self._body()
        items = list(self.headers.items())
        u = urllib.parse.urlsplit(self.path)
        enc = self.headers.get("content-encoding")
        body, form = decode_body(raw, enc)
        rec = {"kind": "request", "host": HOST, "method": self.command, "path": u.path,
               "query": {k: (v[0] if k == "client_version" else "present") for k, v in urllib.parse.parse_qs(u.query).items()},
               "headers": headers_of(items), "body_form": form, "body": body_summary(body)}
        if self.headers.get("upgrade"):
            rec["status"] = 404
            write(rec)
            self._reply(404, [("content-type", "application/json")], b'{"detail":"recorder: no websocket"}')
            return
        try:
            if MODE == "mock":
                if u.path.endswith("/responses") and self.command == "POST":
                    model = body.get("model", "gpt") if isinstance(body, dict) else "gpt"
                    data = default_responses_sse(model).encode()
                    rec["status"] = 200
                    self._reply(200, [("content-type", "text/event-stream")], data)
                else:
                    rec["status"] = 404
                    self._reply(404, [("content-type", "application/json")], b'{"detail":"recorder"}')
                return
            if u.path not in FORWARD:
                rec["status"] = 404
                self._reply(404, [("content-type", "application/json")], b'{"detail":"recorder: not forwarded"}')
                return
            fwd = [(k, v) for k, v in items if k.lower() not in HOP and k.lower() != "accept-encoding"]
            fwd.append(("accept-encoding", "identity"))
            st, rh, data = upstream(self.command, self.path, fwd, raw)
            rec["status"] = st
            rec["response_headers"] = sorted({k for k, _ in rh})
            rec["response_content_type"] = dict(rh).get("content-type")
            if u.path.endswith("/models") and st == 200:
                try:
                    j = json.loads(data)
                    rec["models"] = [{"slug": m.get("slug"), "visibility": m.get("visibility"),
                                      "supported_in_api": m.get("supported_in_api")}
                                     for m in j.get("models", []) if isinstance(m, dict)]
                except Exception as e:  # noqa: BLE001
                    rec["models_error"] = type(e).__name__
            elif u.path.endswith("/responses"):
                if st == 200:
                    rec["events"] = events_of(data)
                else:
                    rec["error"] = error_of(data)
            elif st != 200:
                rec["error"] = error_of(data)
            if u.path.endswith("/responses") and self.command == "POST" and st == 200 and isinstance(body, dict):
                with LOCK:
                    go = not STATE["replayed"]
                    STATE["replayed"] = True
                if go:
                    replays(self.path, items, body)
            self._reply(st, rh, data)
        finally:
            write(rec)

    do_POST = do_GET = do_HEAD = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = handle_any


class Outer(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def do_CONNECT(self):
        host, _, port = self.path.rpartition(":")
        if host.lower() != HOST or port != "443":
            write({"kind": "refused", "target": self.path})
            self.send_response(403)
            self.send_header("content-length", "0")
            self.end_headers()
            self.close_connection = True
            return
        write({"kind": "connect", "target": self.path})
        self.send_response(200, "Connection Established")
        self.end_headers()
        self.wfile.flush()
        self.close_connection = True
        try:
            tls = self.server.ctx.wrap_socket(self.connection, server_side=True)
        except (ssl.SSLError, OSError) as e:
            write({"kind": "tls_error", "target": self.path, "error": type(e).__name__})
            return
        tls.settimeout(600)
        try:
            Inner(tls, self.client_address, self.server)
        except (OSError, ssl.SSLError):
            pass
        finally:
            try:
                tls.close()
            except OSError:
                pass

    def plain(self):
        n = int(self.headers.get("content-length") or 0)
        raw = self.rfile.read(n) if n else b""
        u = urllib.parse.urlsplit(self.path)
        rec = {"kind": "plain", "method": self.command, "path": u.path, "headers": headers_of(list(self.headers.items()))}
        if u.path == "/oauth/token" and self.command == "POST":
            ct = (self.headers.get("content-type") or "").lower()
            fields = None
            if "json" in ct:
                try:
                    fields = json.loads(raw)
                    rec["body_form"] = "json"
                except Exception:  # noqa: BLE001
                    rec["body_form"] = "undecoded"
            else:
                fields = {k: v[0] for k, v in urllib.parse.parse_qs(raw.decode("utf-8", "replace")).items()}
                rec["body_form"] = "form"
            if isinstance(fields, dict):
                rec["body_keys"] = sorted(fields)
                rec["values"] = {k: fields.get(k) for k in ("grant_type", "client_id", "scope", "refresh_reason") if k in fields}
                rec["refresh_token_is_synthetic"] = bool(SYNTH_REFRESH) and fields.get("refresh_token") == SYNTH_REFRESH
            rec["kind"] = "refresh"
            if MODE == "mock":
                reply = {"id_token": synth_jwt(int(time.time()) + 864000), "access_token": synth_jwt(int(time.time()) + 864000),
                         "refresh_token": SYNTH_REFRESH + "-rotated", "expires_in": 864000, "token_type": "Bearer"}
                data = json.dumps(reply).encode()
                rec["status"] = 200
                self.send_response(200)
            else:
                data = b'{"error":"recorder_refused","error_description":"no refresh in this run"}'
                rec["status"] = 403
                self.send_response(403)
        else:
            data = b'{"detail":"recorder"}'
            rec["status"] = 404
            self.send_response(rec["status"])
        write(rec)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    do_GET = do_POST = do_HEAD = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = plain


def main():
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(CERT, KEY)
    ctx.set_alpn_protocols(["http/1.1"])
    srv = ThreadingHTTPServer(("127.0.0.1", 0), Outer)
    srv.daemon_threads = True
    srv.ctx = ctx
    with open(PORT_FILE + ".tmp", "w") as f:
        f.write(str(srv.server_address[1]))
    os.rename(PORT_FILE + ".tmp", PORT_FILE)
    srv.serve_forever()


if __name__ == "__main__":
    main()
REC

codex_exe
# A made-up refresh token for part A, built at run time.
SYN="pa2-""made-up-""refresh"

# cx <codex home> <mode> <record> <seconds> <prompt>: the recorder in <mode>, then one `codex exec`.
cx() {
  rm -f "$RUN/port"
  : >"$3"
  PA2_SYNTH_REFRESH="$SYN" python3 -I "$RUN/codex_rec.py" "$PREMISES_DIR" "$2" "$RUN/tls/leaf.pem" "$RUN/tls/leaf-key.pem" \
    "$3" "$RUN/port" >>"$RUN/recorder.log" 2>&1 &
  REC_PID=$!
  n2_wait_port "$RUN/port" "$REC_PID" || { echo "live: the recorder did not start"; exit 1; }
  _p=$(cat "$RUN/port")
  _rc=0
  (cd "$R" && env -i PATH="$(dirname "$CODEX_EXE"):/usr/bin:/bin" HOME="$H" CODEX_HOME="$1" TERM=xterm-256color TZ=UTC \
    TMPDIR="$RUN/tmp" HTTPS_PROXY="http://127.0.0.1:$_p" HTTP_PROXY="http://127.0.0.1:$_p" ALL_PROXY="http://127.0.0.1:$_p" \
    CODEX_CA_CERTIFICATE="$RUN/tls/ca.pem" CODEX_REFRESH_TOKEN_URL_OVERRIDE="http://127.0.0.1:$_p/oauth/token" \
    timeout "$4" "$CODEX_EXE" exec --skip-git-repo-check -s read-only --disable daemon_auto_start --disable daemon_updates "$5" \
    </dev/null >"$3.out" 2>"$3.err") || _rc=$?
  kill "$REC_PID" 2>/dev/null || true
  wait "$REC_PID" 2>/dev/null || true
  REC_PID=""
  return $_rc
}

# Part A: <case> <exp in s from now> <last_refresh age in s>. Codex refreshes, if at all, before its first
# model request, so each run is cut after 8 s (its account check then fails against the recorder).
for c in "expired -60 0" "inside 290 0" "outside 310 0" "old 864000 2592000"; do
  set -- $c
  home="$RUN/pa2-$1"
  mkdir -p "$home"
  python3 -I - "$home/auth.json" "$2" "$3" "$SYN" <<'PY'
import base64, json, sys, time
def part(d):
    return base64.urlsafe_b64encode(json.dumps(d).encode()).rstrip(b"=").decode()
now = int(time.time())
def jwt(exp):
    return part({"alg": "none", "typ": "JWT"}) + "." + part({"exp": exp, "iat": now - 1000, "email": "pa2@example.invalid",
        "https://api.openai.com/auth": {"chatgpt_account_id": "pa2-made-up-account", "chatgpt_plan_type": "pro",
                                        "chatgpt_user_id": "pa2-made-up-user"}}) + ".cGEy"
out, off, age, syn = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
tok = {"id_token": jwt(now + off), "access_token": jwt(now + off), "account_id": "pa2-made-up-account"}
tok["refresh" + "_token"] = syn
d = {"auth_mode": "chatgpt", "OPENAI_API_KEY": None, "tokens": tok,
     "last_refresh": time.strftime("%Y-%m-%dT%H:%M:%S.000000Z", time.gmtime(now - age))}
json.dump(d, open(out, "w"), indent=2)
json.dump({"exp_in_s": off, "exp": now + off, "last_refresh_age_s": age, "last_refresh": d["last_refresh"]}, open(out + ".case", "w"))
PY
  cx "$home" mock "$RUN/pa2-$1.jsonl" 8 "Reply with the word ready." || true
  echo "live: part A case $1: $(grep -c '"kind": "refresh"' "$RUN/pa2-$1.jsonl") refresh request(s)"
done

# Part B: the live run on the copy of the login.
mkdir -m 700 "$CXB"
( umask 077 && cp "$AUTH" "$CXB/auth.json" )
chmod 600 "$CXB/auth.json"
brc=0
cx "$CXB" forward "$RUN/live.jsonl" "$TO" "Reply with the single word: ready" || brc=$?
rm -rf "$CXB"
echo "live: part B: codex exec exit $brc; $(grep -c . "$RUN/live.jsonl") record lines"

echo "live: sha256 of ~/.codex after:"
hashes "$RUN/hash-after.json"

st=0
python3 -I - "$RUN" "$CODEX_VER" "$SYN" <<'PY' || st=$?
import json, os, sys, time
run, ver, syn = sys.argv[1:4]
def lines(p):
    return [json.loads(l) for l in open(p) if l.strip()]
problems = []
before, after = (json.load(open(os.path.join(run, n))) for n in ("hash-before.json", "hash-after.json"))
changed = sorted(n for n in set(before) | set(after) if before.get(n) != after.get(n))
print("live: ~/.codex files changed during the run: %s" % (", ".join(changed) or "none"))
for n in ("auth.json", "config.toml"):
    if n in changed:
        problems.append("~/.codex/%s changed during the run" % n)
facts = json.load(open(os.path.join(run, "out", "auth-facts.json")))

# Part A
probes, refresh = {}, None
for case in ("expired", "inside", "outside", "old"):
    c = json.load(open(os.path.join(run, "pa2-%s" % case, "auth.json.case")))
    recs = lines(os.path.join(run, "pa2-%s.jsonl" % case))
    rf = [r for r in recs if r.get("kind") == "refresh"]
    after_auth = json.load(open(os.path.join(run, "pa2-%s" % case, "auth.json")))
    stored = after_auth.get("tokens", {}).get("refresh" + "_token")
    first = min((r["t"] for r in recs), default=None)
    probes[case] = {"exp_in_s": c["exp_in_s"], "last_refresh_age_s": c["last_refresh_age_s"], "refreshed": bool(rf),
                    "exp_left_at_first_request_s": None if first is None else round(c["exp"] - first, 1),
                    "refresh_reason": rf[0].get("values", {}).get("refresh_reason") if rf else None,
                    "stored_new_refresh_token": stored == syn + "-rotated",
                    "last_refresh_updated": after_auth.get("last_refresh") != c["last_refresh"],
                    "auth_json_keys_after": sorted(after_auth), "tokens_keys_after": sorted(after_auth.get("tokens", {}))}
    if rf and refresh is None:
        refresh = rf[0]
if refresh is None:
    problems.append("no refresh request in part A")
margin = None
if probes["inside"]["refreshed"] and not probes["outside"]["refreshed"] and probes["expired"]["refreshed"]:
    lo, hi = probes["inside"]["exp_left_at_first_request_s"], probes["outside"]["exp_left_at_first_request_s"]
    margin = int(round((lo + hi) / 2 / 10.0) * 10)
else:
    problems.append("part A gave no margin: %s" % json.dumps({k: p["refreshed"] for k, p in probes.items()}))

# Part B
live = lines(os.path.join(run, "live.jsonl"))
reqs = [r for r in live if r.get("kind") == "request"]
resp = [r for r in reqs if r["path"].endswith("/codex/responses") and r["method"] == "POST" and r.get("status") == 200]
ws = [r for r in reqs if r["path"].endswith("/codex/responses") and r["headers"].get("upgrade")]
models = [r for r in reqs if r["path"].endswith("/codex/models") and r.get("models")]
reps = {r["case"]: r for r in live if r.get("kind") == "replay"}
live_refresh = [r for r in live if r.get("kind") == "refresh"]
if not resp:
    problems.append("no accepted model request in part B: %s" % json.dumps(sorted({(r["path"], r.get("status")) for r in reqs})))
if not models:
    problems.append("no model list in part B")
if live_refresh:
    problems.append("Codex asked for a refresh in part B (answered 403, not sent on)")
if problems:
    for p in problems:
        print("live: " + p)
    sys.exit(2)
m = resp[0]
hdrs = {k: v for k, v in m["headers"].items() if k not in ("host", "content-length")}
def rep(case):
    r = reps.get(case) or {}
    return {k: r[k] for k in ("status", "events", "error") if k in r} or {"status": None}
body = m["body"]
result = {
    "premises": ["PA1", "PA2", "PA3"],
    "codex_version": ver,
    "date": time.strftime("%Y-%m-%d", time.gmtime()),
    "login": {"auth_mode": "chatgpt", "plan_type": facts["plan_type"]},
    "pa1": {
        "base_url": "https://%s%s" % (m["host"], m["path"][: -len("/responses")]),
        "path": "/responses",
        "method": "POST",
        "headers": hdrs,
        "headers_note": "the headers of Codex's model request; a value that is not in the recorder's plain list is a shape word (present, uuid, json); authorization is its scheme word only",
        "required_headers": {c: rep(c) for c in ("control", "minimal_headers", "minimal_without_account_id", "without_authorization")},
        "forced_body_fields": {
            "sent_by_codex": {k: body.get(k) for k in ("store", "stream", "instructions", "tool_choice", "parallel_tool_calls", "include", "reasoning") if k in body},
            "variants": {c: rep(c) for c in ("store_true", "stream_false", "without_instructions", "without_store")}},
        "body_keys": body["keys"],
        "request_body_form": m["body_form"],
        "response_content_type": m.get("response_content_type"),
        "event_names": m.get("events") or [],
        "websocket_attempts": len(ws),
        "third_program_use": {
            "token_usable": rep("control").get("status") == 200,
            "how": "the recorder (a Python process, not Codex) sent Codex's request again with the same bearer value and account id header and got the answers above"},
        "paths_codex_called": sorted({"%s %s -> %s" % (r["method"], r["path"], r.get("status")) for r in reqs}),
        "refused_connect_targets": sorted({r["target"] for r in live if r.get("kind") == "refused"}),
    },
    "pa2": {
        "auth_json_keys": facts["auth_json_keys"],
        "forms": {"last_refresh": facts["last_refresh_form"], "refresh_token": facts["refresh_token_form"],
                  "account_id": facts["account_id_form"], "access_token": "JWT", "access_token_claims": facts["access_token_claims"]},
        "expiry_source": "the exp claim of tokens.access_token (a JWT); Codex %s refreshed with exp %.0f s ahead and not with %.0f s ahead, and did not refresh for a last_refresh %d days old with exp 10 days ahead (part A)" % (
            ver, probes["inside"]["exp_left_at_first_request_s"], probes["outside"]["exp_left_at_first_request_s"], probes["old"]["last_refresh_age_s"] // 86400),
        "access_token_lifetime_s": facts["access_token_lifetime_s"],
        "id_token_lifetime_s": facts["id_token_lifetime_s"],
        "margin_s": margin,
        "margin_bracket_s": [probes["inside"]["exp_left_at_first_request_s"], probes["outside"]["exp_left_at_first_request_s"]],
        "margin_note": "exp minus the time of Codex's first request: a refresh at the first value, none at the second; margin_s is their middle, rounded to 10 s",
        "refresh_url": "https://auth.openai.com/oauth/token",
        "refresh_url_source": "the Codex %s program's strings hold this one OAuth token URL and the override variable CODEX_REFRESH_TOKEN_URL_OVERRIDE; with the variable set, each refresh of part A went to the recorder at path /oauth/token" % ver,
        "refresh_method": refresh["method"],
        "refresh_content_type": refresh["headers"].get("content-type"),
        "refresh_body_form": refresh.get("body_form"),
        "refresh_body_keys": refresh.get("body_keys"),
        "refresh_body_values": refresh.get("values"),
        "refresh_token_rotates": probes["expired"]["stored_new_refresh_token"],
        "refresh_token_rotation_source": "part A: Codex wrote the refresh_token of the (made-up) reply into auth.json and updated last_refresh; the Codex program's strings hold the error text that a refresh token was already used, so the server takes each refresh token once. No real refresh was made",
        "probes": probes,
        "live_run_refresh_requests": len(live_refresh),
    },
    "pa3": {
        "model_ids": [x["slug"] for x in models[0]["models"] if x.get("slug")],
        "models": models[0]["models"],
        "source": "GET %s?client_version=%s on the login (plan type %s); the model of Codex's request, %s, was accepted" % (models[0]["path"], ver, facts["plan_type"], body.get("model")),
    },
}
json.dump(result, open(os.path.join(run, "out", "result.raw.json"), "w"), indent=2)
with open(os.path.join(run, "out", "requests.raw.json"), "w") as f:
    for r in live:
        if r.get("kind") != "connect":
            f.write(json.dumps(r) + "\n")
PY
[ "$st" -eq 0 ] || { echo "live: no record written; captures in $RUN (kept on a failed exit)"; exit 1; }

for n in result requests; do
  python3 -I "$PREMISES_DIR/scrub.py" "$RUN" "$RUN/out/$n.raw.json" >"$RUN/out/$n.json" || { echo "live: scrub failed on $n"; exit 1; }
done
python3 -I -c 'import json,sys; json.load(open(sys.argv[1]))' "$RUN/out/result.json" || { echo "live: the scrubbed record is not JSON"; exit 1; }
# Leak check: no token, refresh token or account id of the login in any output (file names only printed).
leaks=$(python3 -I - "$AUTH" "$RUN/out/result.json" "$RUN/out/requests.json" <<'PY'
import json, sys
t = json.load(open(sys.argv[1]))["tokens"]
vals = [t[k] for k in ("access_token", "id_token", "refresh" + "_token", "account_id")]
vals += [v.split(".")[1] for v in vals[:2]]
for p in sys.argv[2:]:
    s = open(p).read()
    if any(v and v in s for v in vals):
        print(p)
PY
)
if [ -n "$leaks" ]; then
  echo "live: a login value is in: $leaks; no record written"
  exit 1
fi
mkdir -p "$FX"
cp "$RUN/out/result.json" "$RUN/out/requests.json" "$FX/"
cat "$FX/result.json"
result PA1 "facts recorded" "$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1]))["pa1"]; print(d["base_url"] + d["path"], "events:", " ".join(d["event_names"]))' "$FX/result.json")"
result PA2 "facts recorded" "$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1]))["pa2"]; print(d["refresh_url"], d["refresh_body_keys"], "margin", d["margin_s"], "lifetime", d["access_token_lifetime_s"])' "$FX/result.json")"
result PA3 "facts recorded" "$(python3 -I -c 'import json,sys; print(" ".join(json.load(open(sys.argv[1]))["pa3"]["model_ids"]))' "$FX/result.json")"
live_done "$FX"
