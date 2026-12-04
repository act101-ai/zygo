#!/bin/sh
# The live acceptance of the auth providers program (node AP-17; design A-G1, A§7 PA1 and PA2 "Pass", A§9;
# D3, D4). One `zygo claude` session with a config that pins `lead` to the `claude` provider and `code` to the
# `codex` provider makes one turn that uses both roles; then zygo renews the ChatGPT token once (the clock
# injected at the token's expiry less the margin of PA2); then the Codex program's `login status` verb says
# whether it is still logged in.
# Usage: N2_SCRATCH=<dir> sh scripts/premises/live-auth.sh [--convert-only]
#   --convert-only: only write and check the converted copy of the operator's zygo config (no agent runs).
# Writes fixtures/codex-login/live.json (the record: date, zygo_commit, g1, pa1, pa2, config_check, and
# operator_files, the names of the operator's files that changed). It writes no record when the session
# gave no usage row, or when a capture holds a token value of the login.
#
# Steps:
# 1. The converted copy (D3): <scratch>/config.converted.toml from ~/.config/zygo/config.toml, each old
#    `[[model.provider]]` table turned into a `[provider.<name>]` table (kind "api-key", the base URL,
#    dialects and key) and a `[[model.route]]` (provider, upstream model). `ZYGO_CONFIG=<copy> zygo config
#    check` checks it. Nothing is written in ~/.config/zygo/.
# 2. The session: `zygo claude -- -p <prompt>` with the real HOME and the operator's Claude Code login (no
#    CLAUDE_CONFIG_DIR), ZYGO_CONFIG = a run file with `[role.lead] model = "claude-opus-5-5@claude"` and
#    `[role.code] model = "<CODE_MODEL>@codex"`. The prompt asks for the agent zygo-code once. The usage rows
#    of the session (its folder holds the launcher's PID) give the provider that served each role (G1).
#    PA1 passes when the session exits 0 with a reply and a `code` row has provider codex and status 200.
# 3. The refresh: the ignored test `ap17_refresh_step` (crates/zygo-proxy/tests/codex_premise.rs) calls
#    `zygo_proxy::kind::codex::refresh` on ~/.codex once, the clock at the token's expiry less
#    `codex::MARGIN`; it writes what changed and no token value.
# 4. `codex login status` (the `login` verb, fixtures/codex/help.txt) and `zygo auth codex status` (one live
#    `GET <base>/models` with the renewed token). PA2 passes when the refresh succeeded and `codex login
#    status` exits 0 and says it is logged in.
#
# What this run does to the operator's machine:
# - It never runs a login or logout command and never uses `/model`. It hashes each file at the top of
#   ~/.codex, ~/.claude/settings.json and ~/.claude.json before and after and prints both lists; it saves the
#   "model" key of ~/.claude/settings.json and puts it back on every exit when it changed.
# - The refresh rotates the tokens in ~/.codex/auth.json (the PA2 test) and sets `last_refresh` to the
#   injected clock (later than the real time by the token's remaining life less 300 s).
# - Claude Code reads the operator's ~/.claude (settings, hooks) and login and writes a transcript folder
#   under ~/.claude/projects/ and a "projects" entry in ~/.claude.json for the run's temporary repository.
# - zygo writes its usage rows under ~/.local/share/zygo and its session folder under ~/.cache/zygo.
# - It spends one short turn on the Claude login and one subagent turn on the ChatGPT login.
# - Variables of an enclosing Claude Code, Codex or zygo session (CLAUDE*, ANTHROPIC*, CODEX*, ZYGO*) are dropped.
N2_AGENTS="claude codex"
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
FX="$REPO_DIR/fixtures/codex-login"
CX="$OWNER_HOME/.codex"
OWNER_CFG="$OWNER_HOME/.config/zygo/config.toml"
LEAD_MODEL=claude-opus-5-5
CODE_MODEL=${AP17_CODE_MODEL:-gpt-6.2-sol}
TO=${AP17_TIMEOUT:-300}   # seconds for the session
CONVERT_ONLY=""
[ "${1:-}" = "--convert-only" ] && CONVERT_ONLY=yes
for _t in python3 jq sqlite3 perl; do command -v "$_t" >/dev/null || { echo "live: BLOCKED: $_t is not on PATH"; exit 1; }; done
[ -x "$ZYGO_BIN" ] || { echo "live: BLOCKED: no $ZYGO_BIN; run cargo build --release --locked"; exit 1; }

# tilde <path>: the path with the owner's HOME shown as ~.
tilde() { case $1 in "$OWNER_HOME"/*) printf '~/%s\n' "${1#"$OWNER_HOME"/}" ;; *) printf '%s\n' "$1" ;; esac; }
# clean_env: drop the variables of an enclosing agent or zygo session (in a subshell only).
clean_env() { for v in $(env | sed -n 's/^\(CLAUDE[A-Za-z0-9_]*\|ANTHROPIC[A-Za-z0-9_]*\|CODEX[A-Za-z0-9_]*\|ZYGO[A-Za-z0-9_]*\)=.*/\1/p'); do unset "$v"; done; }

# --- 1. The converted copy (D3) -------------------------------------------------------------------------
COPY="$N2_SCRATCH/config.converted.toml"
convert() {
  [ -f "$OWNER_CFG" ] || { echo "live: no $OWNER_CFG; nothing to convert"; return 1; }
  python3 -I - "$OWNER_CFG" "$COPY" <<'PY'
import re, sys
src, out = sys.argv[1:3]
lines = open(src).read().split("\n")
res, providers, i = [], {}, 0
head = re.compile(r"^\s*\[\[model\.provider\]\]\s*(#.*)?$")
table = re.compile(r"^\s*\[")
kv = re.compile(r"^(\s*)([A-Za-z0-9_-]+)\s*=\s*(.*)$")
while i < len(lines):
    ln = lines[i]
    if not head.match(ln):
        res.append(ln); i += 1; continue
    indent = ln[: len(ln) - len(ln.lstrip())]
    body, i = [], i + 1
    while i < len(lines) and not table.match(lines[i]):
        body.append(lines[i]); i += 1
    fields, rest = {}, []
    for b in body:
        m = kv.match(b)
        if m and m.group(2) in ("name", "base_url", "dialects", "key", "enabled", "flags", "forward_headers"):
            fields[m.group(2)] = m.group(3)
        else:
            rest.append(b)
    name = fields.get("name")
    if not name:
        sys.exit("a [[model.provider]] table has no name")
    pname = name.strip().strip('"')
    p = {k: v for k, v in fields.items() if k != "name"}
    if pname in providers and providers[pname] != p:
        sys.exit("provider %s has two different definitions" % pname)
    providers[pname] = p
    res.append(indent + "[[model.route]]")
    res.append(indent + "provider = " + name)
    res.extend(rest)
text = "\n".join(res).rstrip("\n") + "\n"
for pname, p in providers.items():
    text += "\n# Converted from the old [[model.provider]] tables (auth providers design A§5.2, node AP-17).\n"
    text += "[provider.%s]\nkind = \"api-key\"\n" % pname
    for k in ("base_url", "dialects", "key", "enabled", "flags", "forward_headers"):
        if k in p:
            text += "%s = %s\n" % (k, p[k])
open(out, "w").write(text)
print("live: converted %d provider(s): %s" % (len(providers), ", ".join(sorted(providers))))
PY
}
CHECK_RC=1
if convert; then
  CHECK_RC=0
  (clean_env; cd "$N2_SCRATCH" && ZYGO_CONFIG="$COPY" "$ZYGO_BIN" config check) >"$N2_SCRATCH/config-check.txt" 2>&1 || CHECK_RC=$?
fi
echo "live: zygo config check on $(tilde "$COPY"): exit $CHECK_RC"
sed 's/^/  /' "$N2_SCRATCH/config-check.txt" 2>/dev/null || true
[ -z "$CONVERT_ONLY" ] || exit "$CHECK_RC"

# --- Preflight (D4: a missing login or program is BLOCKED) ------------------------------------------------
v=$("$CLAUDE_BIN" --version 2>/dev/null || true)
LIVE_VER=$(agent_ver "$v")
agent_ok "$LIVE_VER" "$PIN_CC" || { echo "live: BLOCKED: claude is $(agent_show "$v"); the minimum is $PIN_CC"; exit 1; }
v=$("$CODEX_BIN" --version 2>/dev/null || true)
CODEX_VER=$(printf '%s\n' "$v" | sed -n '1s/^codex-cli \([0-9][0-9.]*\).*$/\1/p')
[ -n "$CODEX_VER" ] || { echo "live: BLOCKED: no codex version from $(agent_show "$v")"; exit 1; }
[ -f "$CX/auth.json" ] || { echo "live: BLOCKED: no ChatGPT login ($(tilde "$CX/auth.json") is absent); the operator runs codex login (D4)"; exit 1; }
if [ "$(uname)" != Darwin ]; then
  [ -f "$OWNER_HOME/.claude/.credentials.json" ] || { echo "live: BLOCKED: no Claude Code login (~/.claude/.credentials.json is absent); the operator logs in (D4)"; exit 1; }
fi

live_traps
live_run auth
# The test binary of the refresh step, built before any live step.
(cd "$REPO_DIR" && cargo test --locked -q -p zygo-proxy --test codex_premise --no-run) >"$RUN/build.txt" 2>&1 || {
  echo "live: BLOCKED: the refresh step does not build"; cat "$RUN/build.txt"; exit 1; }

# The secret values of the login, held by a python helper that prints only a yes/no per file (never a value).
# secrets_scan <file>...: exit 1 and name each file that holds a token, the refresh token, the id token or the
# account id of ~/.codex/auth.json, read now and as saved in $RUN/auth-before (a copy, mode 0600, deleted on exit).
umask 077
cp "$CX/auth.json" "$RUN/auth-before"
secrets_scan() {
  python3 -I - "$CX/auth.json" "$RUN/auth-before" "$@" <<'PY'
import json, sys
vals = set()
for a in sys.argv[1:3]:
    try:
        t = json.load(open(a)).get("tokens") or {}
    except (OSError, ValueError):
        continue
    vals |= {v for v in t.values() if isinstance(v, str) and len(v) >= 16}
bad = []
for f in sys.argv[3:]:
    try:
        text = open(f, errors="replace").read()
    except OSError:
        continue
    if any(v in text or v[:24] in text for v in vals):
        bad.append(f)
print(" ".join(bad))
sys.exit(1 if bad else 0)
PY
}

# Hashes of the operator's files (names shown from ~; no content).
hashes() {
  for f in "$CX"/* "$CX"/.[!.]* "$OWNER_HOME/.claude/settings.json" "$OWNER_HOME/.claude.json"; do
    [ -f "$f" ] || continue
    printf '%s  %s\n' "$(sha256sum <"$f" | cut -c1-64)" "$(tilde "$f")"
  done
}
hashes >"$RUN/hash-before.txt"

# The "model" key of the user settings file: saved now, put back on every exit when it changed.
USER_SETTINGS="$OWNER_HOME/.claude/settings.json"
MODEL_SAVED="$RUN/user-model.json"
python3 -I - "$USER_SETTINGS" "$MODEL_SAVED" <<'PY'
import json, os, sys
src, out = sys.argv[1:3]
v = {"exists": os.path.exists(src)}
if v["exists"]:
    d = json.load(open(src))
    v["present"] = isinstance(d, dict) and "model" in d
    v["model"] = d.get("model") if v["present"] else None
json.dump(v, open(out, "w"))
PY
model_put() {
  [ -s "$MODEL_SAVED" ] || return 0
  python3 -I - "$USER_SETTINGS" "$MODEL_SAVED" <<'PY' || echo "live: could not set back the model of the user settings file" >&2
import json, os, sys
src, saved = sys.argv[1:3]
v = json.load(open(saved))
if not os.path.exists(src):
    sys.exit(0)
d = json.load(open(src))
if not isinstance(d, dict):
    sys.exit(0)
if v.get("present"):
    if d.get("model") == v["model"]:
        sys.exit(0)
    d["model"] = v["model"]
elif "model" in d:
    del d["model"]
else:
    sys.exit(0)
tmp = src + ".ap17-tmp"
with open(tmp, "w") as f:
    json.dump(d, f, indent=2, ensure_ascii=False)
    f.write("\n")
os.chmod(tmp, os.stat(src).st_mode & 0o7777)
os.replace(tmp, src)
print("live: set back the model of the user settings file")
PY
  rm -f "$MODEL_SAVED"
}
auth_end() {
  model_put
  rm -f "$RUN/auth-before"
  if [ -s "$RUN/hash-before.txt" ]; then
    hashes >"$RUN/hash-after.txt"
    echo "live: operator files before:"; sed 's/^/  /' "$RUN/hash-before.txt"
    echo "live: operator files after:"; sed 's/^/  /' "$RUN/hash-after.txt"
  fi
  live_end "$1"
}
trap 'auth_end $?' EXIT
trap 'auth_end 129' HUP
trap 'auth_end 130' INT
trap 'auth_end 141' PIPE
trap 'auth_end 143' TERM

# Codex's login state before the run: a run with no login is BLOCKED (D4).
codex_status() { (clean_env; cd "$R" && exec perl -e 'alarm shift; exec @ARGV or exit 127' 60 "$CODEX_BIN" login status) </dev/null >"$1" 2>&1; }
rc=0; codex_status "$RUN/codex-status-before.txt" || rc=$?
if [ "$rc" -ne 0 ] || ! grep -qi 'logged in' "$RUN/codex-status-before.txt" || grep -qi 'not logged in' "$RUN/codex-status-before.txt"; then
  echo "live: BLOCKED: codex login status exit $rc: $(head -n 1 "$RUN/codex-status-before.txt" | LC_ALL=C tr -cd ' -~')"; exit 1
fi

# --- 2. The session -----------------------------------------------------------------------------------
cat >"$RUN/zygo.toml" <<TOML
[role.lead]
model = "$LEAD_MODEL@claude"
[role.code]
model = "$CODE_MODEL@codex"
TOML
DB="$OWNER_HOME/.local/share/zygo/usage.db"
SESS="$OWNER_HOME/.cache/zygo/sessions"
before=$(sqlite3 "$DB" "select coalesce(max(rowid), 0) from requests" 2>/dev/null || echo 0)
PROMPT="AP17 check. Call the Agent tool once with subagent_type zygo-code and the prompt: Reply with the single word ready. Then reply with the single word done."
(
  clean_env
  export ZYGO_CONFIG="$RUN/zygo.toml" DISABLE_AUTOUPDATER=1
  cd "$R"
  exec perl -e 'alarm shift; exec @ARGV or exit 127' "$TO" "$ZYGO_BIN" claude -- -p "$PROMPT"
) </dev/null >"$RUN/out.txt" 2>"$RUN/err.txt" &
PID=$!
LIVE_PIDS="$LIVE_PIDS $PID"
ID=""
while kill -0 "$PID" 2>/dev/null; do
  if [ -z "$ID" ]; then
    for d in "$SESS"/*/; do
      [ "$(cat "$d/pid" 2>/dev/null)" = "$PID" ] && ID=$(basename "$d") && break
    done
  fi
  sleep 0.2
done
SRC=0
wait "$PID" || SRC=$?
LIVE_PIDS=$(printf '%s\n' $LIVE_PIDS | grep -vx "$PID" | tr '\n' ' ' || true)
REPLY=$(tr -d '\r\n' <"$RUN/out.txt" | cut -c1-40)
echo "live: session ${ID:-?} exit $SRC, reply \"$REPLY\""
[ -n "$ID" ] || ID=$(sqlite3 "$DB" "select session from requests where rowid > $before and repo is null and agent = 'claude-code' and role_served = 'code' order by rowid limit 1" 2>/dev/null || true)
sqlite3 -json "$DB" "select role_requested, role_served, model, provider, status, estimated_usd from requests where rowid > $before and session = '$ID' order by rowid" >"$RUN/usage.json" 2>/dev/null || true
[ -s "$RUN/usage.json" ] || echo '[]' >"$RUN/usage.json"

# --- 3. The refresh -----------------------------------------------------------------------------------
RRC=0
(cd "$REPO_DIR" && ZYGO_AP17_CODEX_HOME="$CX" ZYGO_AP17_OUT="$RUN/refresh.json" \
  cargo test --locked -q -p zygo-proxy --test codex_premise ap17_refresh_step -- --ignored --exact) >"$RUN/refresh.txt" 2>&1 || RRC=$?
[ -s "$RUN/refresh.json" ] || echo "{\"result\": \"fail\", \"code\": \"no_output\", \"exit\": $RRC}" >"$RUN/refresh.json"
echo "live: refresh: $(jq -c . "$RUN/refresh.json")"

# --- 4. The login state after the refresh ---------------------------------------------------------------
CRC=0; codex_status "$RUN/codex-status-after.txt" || CRC=$?
ARC=0
(clean_env; cd "$R" && ZYGO_CONFIG="$RUN/zygo.toml" exec perl -e 'alarm shift; exec @ARGV or exit 127' 60 "$ZYGO_BIN" auth codex status) \
  </dev/null >"$RUN/zygo-auth-status.txt" 2>&1 || ARC=$?
sed "s#$OWNER_HOME/#~/#g" "$RUN/zygo-auth-status.txt" >"$RUN/zygo-auth-status.shown.txt"
echo "live: codex login status exit $CRC: $(head -n 1 "$RUN/codex-status-after.txt" | LC_ALL=C tr -cd ' -~')"
echo "live: zygo auth codex status exit $ARC:"; sed 's/^/  /' "$RUN/zygo-auth-status.shown.txt"

# --- The record ---------------------------------------------------------------------------------------
hashes >"$RUN/hash-after.txt"
leaks=$(secrets_scan "$RUN/out.txt" "$RUN/err.txt" "$RUN/usage.json" "$RUN/refresh.json" "$RUN/refresh.txt" \
  "$RUN/codex-status-before.txt" "$RUN/codex-status-after.txt" "$RUN/zygo-auth-status.txt" "$N2_SCRATCH/config-check.txt") || true
python3 -I - "$RUN" "$FX/live.json.new" "$(date -u +%Y-%m-%d)" "$(git -C "$REPO_DIR" rev-parse --short=12 HEAD)" "$SRC" "$REPLY" \
  "$CRC" "$ARC" "$CHECK_RC" "$(tilde "$COPY")" "$LIVE_VER" "$CODEX_VER" "$CODE_MODEL" "$LEAD_MODEL" <<'PY'
import json, os, sys
run, out, date, commit, src, reply, crc, arc, check_rc, copy, cc_ver, cx_ver, code_model, lead_model = sys.argv[1:15]
rows = json.load(open(os.path.join(run, "usage.json")))
def role(name):
    rs = [r for r in rows if r.get("role_served") == name]
    provs = sorted({r["provider"] for r in rs})
    return {"provider": provs[0] if len(provs) == 1 else (provs or None),
            "models": sorted({r["model"] for r in rs}), "requests": len(rs),
            "statuses": sorted({r["status"] for r in rs})}
g1 = {"lead": role("lead"), "code": role("code")}
code_ok = any(r.get("role_served") == "code" and r["provider"] == "codex" and r["status"] == 200 for r in rows)
pa1 = {"result": "pass" if int(src) == 0 and reply and code_ok else "fail",
       "session_exit": int(src), "reply": reply,
       "code_requests_200_on_codex": sum(1 for r in rows if r.get("role_served") == "code" and r["provider"] == "codex" and r["status"] == 200)}
refresh = json.load(open(os.path.join(run, "refresh.json")))
status_after = open(os.path.join(run, "codex-status-after.txt"), errors="replace").read()
first = (status_after.strip().splitlines() or [""])[0][:80]
still = int(crc) == 0 and "logged in" in status_after.lower() and "not logged in" not in status_after.lower()
auth_lines = [l.split(" ", 2)[-1] if l.startswith("codex ") else l for l in open(os.path.join(run, "zygo-auth-status.shown.txt")).read().splitlines()]
pa2 = {"result": "pass" if refresh.get("result") == "ok" and still else "fail",
       "codex_still_logged_in": still, "codex_login_status": {"exit": int(crc), "first_line": first},
       "refresh": refresh, "zygo_auth_codex_status": {"exit": int(arc), "lines": auth_lines}}
before = dict(l.split("  ", 1)[::-1] for l in open(os.path.join(run, "hash-before.txt")).read().splitlines())
after = dict(l.split("  ", 1)[::-1] for l in open(os.path.join(run, "hash-after.txt")).read().splitlines())
changed = sorted(n for n in set(before) | set(after) if before.get(n) != after.get(n))
rec = {"date": date, "zygo_commit": commit, "claude_code_version": cc_ver, "codex_version": cx_ver,
       "config": {"lead": lead_model + "@claude", "code": code_model + "@codex"},
       "g1": g1, "pa1": pa1, "pa2": pa2,
       "config_check": {"exit": int(check_rc), "path": copy},
       "operator_files_changed": changed}
open(out, "w").write(json.dumps(rec, indent=2) + "\n")
PY
if [ -n "$leaks" ]; then
  rm -f "$FX/live.json.new"
  echo "live: a token value of the login in: $leaks; no record written"
  exit 1
fi
if [ "$(jq '.g1.lead.requests + .g1.code.requests' "$FX/live.json.new")" = 0 ]; then
  rm -f "$FX/live.json.new"
  echo "live: no usage row of the session; no record written"
  exit 1
fi
mv "$FX/live.json.new" "$FX/live.json"
cat "$FX/live.json"
result G1 "$(jq -r 'if .g1.lead.provider == "claude" and .g1.code.provider == "codex" then "pass" else "fail" end' "$FX/live.json")" \
  "lead $(jq -c .g1.lead.provider "$FX/live.json"), code $(jq -c .g1.code.provider "$FX/live.json")"
result PA1 "$(jq -r .pa1.result "$FX/live.json")" "session exit $SRC, reply \"$REPLY\""
result PA2 "$(jq -r .pa2.result "$FX/live.json")" "refresh $(jq -r .pa2.refresh.result "$FX/live.json"), codex_still_logged_in $(jq -r .pa2.codex_still_logged_in "$FX/live.json")"
live_done "$FX"
