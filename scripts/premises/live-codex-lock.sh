#!/bin/sh
# Premise PA7 (auth providers design A§7, A§5.6 "Refresh"; phase 7 node HB-4, D5): while another process holds
# `flock` on `auth.lock` in CODEX_HOME, Codex makes no refresh POST, and Codex locks `auth.lock` with `flock`
# (not `fcntl`).
# Usage: sh scripts/premises/live-codex-lock.sh
# Needs: codex (0.173.0 or newer), python3, timeout; strace is optional (without it `kind` is "unknown (no strace)"). Writes fixtures/codex-login/lock/result.json.
#
# What this run does to the operator's machine: nothing outside a scratch folder. It never reads, writes, locks or
# refreshes ~/.codex. The scratch CODEX_HOME holds a made-up auth.json (unsigned JWTs, a made-up refresh token)
# whose access token expired 60 s ago. CODEX_REFRESH_TOKEN_URL_OVERRIDE points at a recorder on 127.0.0.1 that
# answers the refresh with made-up tokens. HTTPS_PROXY is the same recorder; it refuses every CONNECT, so no
# request leaves the machine. A holder process (python3) takes flock LOCK_EX on <CODEX_HOME>/auth.lock.
# Run `held`: the holder keeps the lock until Codex ends (the run is cut at 15 s); the recorder logs each POST.
# Run `free`: the same, no holder. `strace -f -e trace=flock,fcntl` records the lock calls of each Codex run.
# Result: `held_posts` and `free_posts` (counts), `lock_calls` (with strace: the flock and fcntl lines of the held run
# that name a lock operation), `kind` (flock, fcntl, none, or "unknown (no strace)"). pass: held_posts 0, free_posts 1
# or more, and kind not fcntl or none. free_posts 0: the run did not trigger a refresh (result `undecided`).
set -u
cd "$(dirname "$0")/../.." || exit 1
FX=fixtures/codex-login/lock
for t in python3 timeout codex; do command -v "$t" >/dev/null || { echo "live: BLOCKED: $t is not on PATH"; exit 1; }; done
CODEX_VER=$(codex --version | sed -n '1s/^codex-cli \([0-9][0-9.]*\).*$/\1/p')
[ -n "$CODEX_VER" ] || { echo "live: BLOCKED: no codex version"; exit 1; }
RUN=$(mktemp -d) || exit 1
PIDS=""
cleanup() { for p in $PIDS; do kill "$p" 2>/dev/null; done; rm -rf "$RUN"; }
trap cleanup EXIT INT TERM

cat >"$RUN/common.py" <<'PY'
import base64, json, time
def b64(d):
    return base64.urlsafe_b64encode(json.dumps(d).encode()).rstrip(b"=").decode()
def jwt(exp):
    return b64({"alg": "RS256"}) + "." + b64({"exp": exp, "iat": exp - 864000}) + "." + "c2ln"
def made_up():
    return "made-up-" + str(time.time_ns())
PY
cat >"$RUN/rec.py" <<'PY'
import http.server, json, sys, time
sys.path.insert(0, sys.argv[3])
from common import jwt, made_up
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass
    def do_CONNECT(self):
        self.send_response(403)
        self.end_headers()
    def do_POST(self):
        self.rfile.read(int(self.headers.get("content-length") or 0))
        with open(open(sys.argv[1] + "/logpath").read().strip(), "a") as f:
            f.write("POST %.3f\n" % time.time())
        now = int(time.time())
        body = json.dumps({"access_token": jwt(now + 864000), "id_token": jwt(now + 3600), "refresh_token": made_up()}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
open(sys.argv[2], "w").write(str(s.server_address[1]))
s.serve_forever()
PY
cat >"$RUN/hold.py" <<'PY'
import fcntl, sys, time
f = open(sys.argv[1], "a+")
fcntl.flock(f, fcntl.LOCK_EX)
open(sys.argv[2], "w").write("held")
time.sleep(float(sys.argv[3]))
PY
cat >"$RUN/auth.py" <<'PY'
import json, sys, time
sys.path.insert(0, sys.argv[2])
from common import jwt, made_up
now = int(time.time())
json.dump({"auth_mode": "chatgpt", "OPENAI_API_KEY": None,
           "tokens": {"id_token": jwt(now + 3600), "access_token": jwt(now - 60), "refresh_token": made_up(),
                      "account_id": "00000000-0000-4000-8000-000000000000"},
           "last_refresh": "2026-12-01T00:00:00Z"}, open(sys.argv[1], "w"))
PY

python3 "$RUN/rec.py" "$RUN" "$RUN/port" "$RUN" &
PIDS="$PIDS $!"
for _ in 1 2 3 4 5 6 7 8 9 10; do [ -s "$RUN/port" ] && break; sleep 1; done
[ -s "$RUN/port" ] || { echo "live: BLOCKED: the recorder did not start"; exit 1; }
PORT=$(cat "$RUN/port")

one() { # one <name> <yes|no: a holder keeps flock on auth.lock>
  n=$1
  mkdir -p "$RUN/$n/home"
  chmod 700 "$RUN/$n/home"
  python3 "$RUN/auth.py" "$RUN/$n/home/auth.json" "$RUN"
  chmod 600 "$RUN/$n/home/auth.json"
  : >"$RUN/$n/posts"
  echo "$RUN/$n/posts" >"$RUN/logpath"
  if [ "$2" = yes ]; then
    python3 "$RUN/hold.py" "$RUN/$n/home/auth.lock" "$RUN/$n/hold" 60 &
    hp=$!
    PIDS="$PIDS $hp"
    for _ in 1 2 3 4 5; do [ -s "$RUN/$n/hold" ] && break; sleep 1; done
    [ -s "$RUN/$n/hold" ] || { echo "live: BLOCKED: the holder did not lock"; exit 1; }
  fi
  if command -v strace >/dev/null; then TRACE="strace -f -e trace=flock,fcntl -o $RUN/$n/strace"; else TRACE=""; fi
  # shellcheck disable=SC2086
  CODEX_HOME="$RUN/$n/home" HOME="$RUN/$n" CODEX_REFRESH_TOKEN_URL_OVERRIDE="http://127.0.0.1:$PORT/oauth/token" \
    HTTPS_PROXY="http://127.0.0.1:$PORT" timeout 15 $TRACE \
    codex exec --skip-git-repo-check -s read-only --disable daemon_auto_start --disable daemon_updates "say ok" >"$RUN/$n/out" 2>&1
  [ "$2" = yes ] && kill "$hp" 2>/dev/null
  return 0
}
one held yes
one free no

HELD=$(wc -l <"$RUN/held/posts" | tr -d ' ')
FREE=$(wc -l <"$RUN/free/posts" | tr -d ' ')
LOCKS=""
KIND="unknown (no strace)"
if [ -f "$RUN/held/strace" ]; then
  LOCKS=$(grep -E 'flock\(|fcntl\(' "$RUN/held/strace" | grep -E 'LOCK_(EX|SH|UN)|F_(SETLK|SETLKW|OFD_SETLK|OFD_SETLKW)' | sed 's/^[0-9]* *//' | sort -u)
  if printf '%s\n' "$LOCKS" | grep -q 'flock('; then KIND=flock
  elif printf '%s\n' "$LOCKS" | grep -q 'fcntl('; then KIND=fcntl
  else KIND=none; fi
fi
echo "live: held_posts=$HELD free_posts=$FREE kind=$KIND"
printf '%s\n' "$LOCKS"
mkdir -p "$FX"
RES=fail
[ "$FREE" -ge 1 ] || RES=undecided
{ [ "$HELD" = 0 ] && [ "$FREE" -ge 1 ] && [ "$KIND" != fcntl ] && [ "$KIND" != none ]; } && RES=pass
{
  printf '{\n  "premise": "PA7",\n  "codex_version": "%s",\n  "date": "%s",\n  "held_posts": %s,\n  "free_posts": %s,\n  "kind": "%s",\n  "result": "%s",\n  "lock_calls": [\n' \
    "$CODEX_VER" "$(date -u +%Y-%m-%d)" "$HELD" "$FREE" "$KIND" "$RES"
  printf '%s\n' "$LOCKS" | python3 -c 'import json,sys; print(",\n".join("    "+json.dumps(l) for l in sys.stdin.read().splitlines() if l))'
  printf '  ]\n}\n'
} >"$FX/result.json"
echo "live: wrote $FX/result.json ($RES)"
[ "$RES" = pass ]
