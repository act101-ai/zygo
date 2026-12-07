#!/bin/sh
# Premise PQ2 (node QH-2; quota HUD design Q§7, Q§5.3): the facts of the Codex x-codex-primary-* and
# x-codex-secondary-* rate-limit response headers on the operator's ChatGPT login: form, parsed type, range and
# window minutes. Run by hand only; never from CI or a Rust test.
# Usage: sh scripts/premises/live-quota-codex.sh
# Writes fixtures/codex-login/pq2-rate-limits.json (keys: codex_version, date, primary, secondary,
# seven_day_window, result) and prints one `LIVE PQ2 ...` line. The record holds forms, types, ranges and the
# window minutes, never a header value of used_percent, reset_at or reset_after_seconds, and no token or id.
# Exit 0 when the line is printed (a fail result does not change the status); exit 1 when a precondition fails.
#
# Method: the recorder of live-codex-login.sh (AP-2), cut to one purpose. A loopback proxy is the HTTPS_PROXY of
# one `codex exec` run; it ends TLS for chatgpt.com only (a leaf of a CA made for this run), sends the model
# request, the model list and the account check on to chatgpt.com and answers every other path 404. It reads the
# eight response headers of POST /backend-api/codex/responses and writes their typed form only. A refresh
# request gets 403 and is never sent on.
#
# What it does to the operator's machine: it reads ~/.codex/auth.json (key shapes and the exp claim; nothing is
# printed), copies it into the run folder (mode 0600, deleted on every exit) and never refreshes the token: it
# stops before Codex starts when the access token expires within one hour. It writes nothing in ~/.codex (Codex
# runs from a copy of its package, with a scratch HOME and CODEX_HOME). It spends one short model answer.
N2_AGENTS=codex
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
FX="$REPO_DIR/fixtures/codex-login"
LOGIN="$OWNER_HOME/.codex"
AUTH="$LOGIN/auth.json"
TO=${PQ_CODEX_TIMEOUT:-180}
for _t in python3 openssl timeout; do command -v "$_t" >/dev/null || { echo "live: $_t is not on PATH"; exit 1; }; done

v=$("$CODEX_BIN" --version 2>/dev/null || true)
CODEX_VER=$(printf '%s\n' "$v" | sed -n '1s/^codex-cli \([0-9][0-9.]*\).*$/\1/p')
[ -n "$CODEX_VER" ] || { echo "live: BLOCKED: no codex version from $(agent_show "$v")"; exit 1; }
LIVE_VER=$CODEX_VER
[ -f "$AUTH" ] || { echo "live: BLOCKED: no ChatGPT login ($AUTH is absent); the operator runs codex login"; exit 1; }

live_run pq-codex
CXB="$RUN/codex-home"
REC_PID=""
pq_end() {
  [ -z "$REC_PID" ] || kill "$REC_PID" 2>/dev/null || true
  rm -rf "$CXB" 2>/dev/null || echo "live: could not delete $CXB" >&2
  live_end "$1"
}
trap 'pq_end $?' EXIT
trap 'pq_end 129' HUP
trap 'pq_end 130' INT
trap 'pq_end 141' PIPE
trap 'pq_end 143' TERM
mkdir -p "$RUN/out" "$RUN/tls" "$RUN/tmp"

# The login must be a ChatGPT login whose access token lives more than one hour (this script never refreshes).
st=0
python3 -I - "$AUTH" <<'PY' || st=$?
import base64, json, sys, time
d = json.load(open(sys.argv[1]))
t = d.get("tokens") if isinstance(d, dict) else None
if d.get("auth_mode") != "chatgpt" or not isinstance(t, dict) or not all(isinstance(t.get(k), str) and t.get(k) for k in ("access_token", "id_token", "account_id", "refresh" + "_token")):
    print("live: BLOCKED: auth.json holds no ChatGPT login")
    sys.exit(2)
p = t["access_token"].split(".")[1]
exp = json.loads(base64.urlsafe_b64decode(p + "=" * (-len(p) % 4)))["exp"]
left = exp - int(time.time())
print("live: access token has %d s left" % left)
if left < 3600:
    print("live: the access token expires within one hour; run again after Codex has refreshed it (this script never refreshes)")
    sys.exit(3)
PY
[ "$st" -eq 0 ] || exit 1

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

cat >"$RUN/quota_rec.py" <<'REC'
"""PQ2 recorder. Usage: quota_rec.py <cert> <key> <out.jsonl> <port file>

CONNECT chatgpt.com:443 only (any other target: 403). Inside the tunnel: the model request, the model list and
the account check are sent on to https://chatgpt.com and the answer relayed; every other path gets 404. The
credential of a request is passed on and never written. For each answer to POST /backend-api/codex/responses the
recorder writes one line: the status and, for each of the eight rate-limit headers, its typed form (form word,
parsed type, bounds) and, for the two window_minutes headers, the integer value. No other header value is written.
"""
import http.client, json, os, re, ssl, sys, threading, time, urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

CERT, KEY, OUT, PORT_FILE = sys.argv[1:5]
HOST = "chatgpt.com"
LOCK = threading.Lock()
HOP = {"connection", "keep-alive", "proxy-connection", "transfer-encoding", "te", "trailer", "upgrade", "host",
       "content-length", "proxy-authorization"}
FORWARD = {"/backend-api/codex/responses", "/backend-api/codex/models", "/backend-api/wham/accounts/check"}
WINDOWS = ("primary", "secondary")
KINDS = ("used-percent", "reset-at", "reset-after-seconds", "window-minutes")


def write(rec):
    rec["t"] = round(time.time(), 3)
    with LOCK, open(OUT, "a") as f:
        f.write(json.dumps(rec) + "\n")


def typed(kind, raw, window_minutes):
    """The form, parsed type and bounds of one header value; the value itself is not returned."""
    if raw is None:
        return None
    s = raw.strip()
    if re.fullmatch(r"-?\d+", s):
        form, ptype, n = "decimal integer", "integer", int(s)
    elif re.fullmatch(r"-?\d+\.\d+", s):
        form, ptype, n = "decimal fraction", "number", float(s)
    else:
        return {"header_form": "empty" if not s else "other", "parsed_type": "string", "min": None, "max": None}
    now = time.time()
    span = (window_minutes or 10080) * 60
    if kind == "used-percent":
        ok, lo, hi = 0 <= n <= 100, 0, 100
    elif kind == "reset-at":
        form = "unix seconds" if form == "decimal integer" and n > 1e9 else form
        ok, lo, hi = now - 60 <= n <= now + span + 3600, int(now) - 60, int(now) + span + 3600
    else:
        ok, lo, hi = 0 <= n <= span + 3600, 0, span + 3600
    return {"header_form": form, "parsed_type": ptype, "min": lo if ok else None, "max": hi if ok else None}


def rate_limits(hdrs):
    h = {k.lower(): v for k, v in hdrs}
    out = {}
    for w in WINDOWS:
        wm_raw = h.get("x-codex-%s-window-minutes" % w)
        wm = int(wm_raw) if wm_raw is not None and re.fullmatch(r"\d+", wm_raw.strip()) else None
        e = {k.replace("-", "_"): typed(k, h.get("x-codex-%s-%s" % (w, k)), wm) for k in KINDS[:3]}
        e["window_minutes"] = wm if wm is not None else (None if wm_raw is None else "other")
        e["window_minutes_form"] = None if wm_raw is None else ("decimal integer" if wm is not None else "other")
        out[w] = e
    return out


def upstream(method, path, items, body):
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
            if k.lower() not in HOP and k.lower() != "content-encoding":
                self.send_header(k, v)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_any(self):
        raw = self._body()
        items = list(self.headers.items())
        path = urllib.parse.urlsplit(self.path).path
        if self.headers.get("upgrade") or path not in FORWARD:
            self._reply(404, [("content-type", "application/json")], b'{"detail":"recorder: not forwarded"}')
            return
        fwd = [(k, v) for k, v in items if k.lower() not in HOP and k.lower() != "accept-encoding"]
        fwd.append(("accept-encoding", "identity"))
        st, rh, data = upstream(self.command, self.path, fwd, raw)
        if path.endswith("/responses") and self.command == "POST":
            write({"kind": "responses", "status": st, "rate_limits": rate_limits(rh),
                   "x_codex_header_names": sorted(k for k, _ in rh if k.startswith("x-codex-"))})
        self._reply(st, rh, data)

    do_POST = do_GET = do_HEAD = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = handle_any


class Outer(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def do_CONNECT(self):
        host, _, port = self.path.rpartition(":")
        if host.lower() != HOST or port != "443":
            self.send_response(403)
            self.send_header("content-length", "0")
            self.end_headers()
            self.close_connection = True
            return
        self.send_response(200, "Connection Established")
        self.end_headers()
        self.wfile.flush()
        self.close_connection = True
        try:
            tls = self.server.ctx.wrap_socket(self.connection, server_side=True)
        except (ssl.SSLError, OSError):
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
        # The refresh request (CODEX_REFRESH_TOKEN_URL_OVERRIDE) and anything else in plain HTTP: 403, not sent on.
        n = int(self.headers.get("content-length") or 0)
        if n:
            self.rfile.read(n)
        data = b'{"error":"recorder_refused"}'
        self.send_response(403)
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
mkdir -m 700 "$CXB"
( umask 077 && cp "$AUTH" "$CXB/auth.json" )
chmod 600 "$CXB/auth.json"
: >"$RUN/rec.jsonl"
python3 -I "$RUN/quota_rec.py" "$RUN/tls/leaf.pem" "$RUN/tls/leaf-key.pem" "$RUN/rec.jsonl" "$RUN/port" >>"$RUN/recorder.log" 2>&1 &
REC_PID=$!
n2_wait_port "$RUN/port" "$REC_PID" || { echo "live: the recorder did not start"; exit 1; }
_p=$(cat "$RUN/port")
rc=0
(cd "$R" && env -i PATH="$(dirname "$CODEX_EXE"):/usr/bin:/bin" HOME="$H" CODEX_HOME="$CXB" TERM=xterm-256color TZ=UTC \
  TMPDIR="$RUN/tmp" HTTPS_PROXY="http://127.0.0.1:$_p" HTTP_PROXY="http://127.0.0.1:$_p" ALL_PROXY="http://127.0.0.1:$_p" \
  CODEX_CA_CERTIFICATE="$RUN/tls/ca.pem" CODEX_REFRESH_TOKEN_URL_OVERRIDE="http://127.0.0.1:$_p/oauth/token" \
  timeout "$TO" "$CODEX_EXE" exec --skip-git-repo-check -s read-only --disable daemon_auto_start --disable daemon_updates \
  "Reply with the single word: ready" </dev/null >"$RUN/codex.out" 2>"$RUN/codex.err") || rc=$?
kill "$REC_PID" 2>/dev/null || true
wait "$REC_PID" 2>/dev/null || true
REC_PID=""
rm -rf "$CXB"
echo "live: codex exec exit $rc; $(grep -c . "$RUN/rec.jsonl") record lines"

python3 -I - "$RUN/rec.jsonl" "$CODEX_VER" "$RUN/out/pq2-rate-limits.json" <<'PY'
import json, sys, time
rec, ver, out = sys.argv[1:4]
lines = [json.loads(l) for l in open(rec) if l.strip()]
ok = [l for l in lines if l.get("kind") == "responses" and l.get("status") == 200]
r = {"codex_version": ver, "date": time.strftime("%Y-%m-%d", time.gmtime())}
rl = ok[0]["rate_limits"] if ok else {}
empty = {"used_percent": None, "reset_at": None, "reset_after_seconds": None, "window_minutes": None}
for w in ("primary", "secondary"):
    e = dict(rl.get(w) or empty)
    e.pop("window_minutes_form", None)
    r[w] = e
sd = [w for w in ("primary", "secondary") if r[w]["window_minutes"] == 10080]
r["seven_day_window"] = sd[0] if sd else "none"
good = bool(sd)
if good:
    e = r[sd[0]]
    good = all(e[k] and e[k]["min"] is not None and e[k]["max"] is not None for k in ("used_percent", "reset_at", "reset_after_seconds"))
    good = good and e["used_percent"]["parsed_type"] in ("integer", "number") and e["reset_at"]["parsed_type"] == "integer"
r["result"] = "facts recorded" if good else "fail"
json.dump(r, open(out, "w"), indent=2)
open(out, "a").write("\n")
print("live: %d answer(s) with status 200 of %d" % (len(ok), len([l for l in lines if l.get("kind") == "responses"])))
print("live: x-codex header names seen: %s" % " ".join(ok[0]["x_codex_header_names"] if ok else []))
PY
python3 -I -c 'import json,sys; json.load(open(sys.argv[1]))' "$RUN/out/pq2-rate-limits.json" || { echo "live: the record is not JSON"; exit 1; }
leaks=$(python3 -I - "$AUTH" "$RUN/out/pq2-rate-limits.json" <<'PY'
import json, re, sys
t = json.load(open(sys.argv[1]))["tokens"]
vals = [t[k] for k in ("access_token", "id_token", "refresh" + "_token", "account_id")]
vals += [v.split(".")[1] for v in vals[:2]]
s = open(sys.argv[2]).read()
if any(v and v in s for v in vals) or re.search(r"eyJ|Bearer|rt\.|[0-9a-f]{8}-[0-9a-f]{4}-", s):
    print(sys.argv[2])
PY
)
[ -z "$leaks" ] || { echo "live: a login value or secret form is in the record; no record written"; exit 1; }
mkdir -p "$FX"
cp "$RUN/out/pq2-rate-limits.json" "$FX/"
cat "$FX/pq2-rate-limits.json"
res=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["result"])' "$FX/pq2-rate-limits.json")
result PQ2 "$res" "$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print("primary", d["primary"]["window_minutes"], "min; secondary", d["secondary"]["window_minutes"], "min; seven-day window:", d["seven_day_window"])' "$FX/pq2-rate-limits.json")"
live_done "$FX"
