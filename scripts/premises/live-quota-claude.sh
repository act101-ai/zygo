#!/bin/sh
# Live check PQ1 (node QH-1; quota HUD design Q§7): Claude Code in login mode, its requests through the zygo proxy,
# sends rate_limits.seven_day.used_percentage and rate_limits.seven_day.resets_at in the status-line payload.
# Run by hand only; never from CI or a Rust test.
# Usage: sh scripts/premises/live-quota-claude.sh --zygo <path>   (<path>: cargo build -p zygo --features test-hooks)
# Prints one line, LIVE PQ1 pass|fail (agent <version>): <text>, and writes the record
# fixtures/claude-code/hud/pq1-rate-limits.json: the JSON types and ranges of the two values, never the values.
# Exit 0 when the line is printed (a fail line does not change the exit status); exit 1 when a precondition fails.
#
# What it does to the operator's machine (as live-hud.sh): it uses the real HOME and the caller's CLAUDE_CONFIG_DIR,
# so Claude Code keeps its stored login; it edits none of the operator's settings. Claude Code asks once whether it
# trusts the run's temporary worktree; the script answers yes (as live-hud.sh). It spends the operator's claude.ai
# usage: one short answer in the proxy session and one in the header session; on a fail with no rate_limits, one more
# short answer in a direct session (no proxy). zygo state goes under ~/.local/share/zygo and ~/.cache/zygo. The sessions
# run in a private tmux server (tmux -L zygo-pq1-<pid>); the traps end it.
# The rate-limit header names come from the debug file of `zygo claude -- -p --debug-file`: names only, never values.
# When that file shows none, the record holds rate_limit_header_names [] and the note says so.

[ "${1:-}" = --zygo ] && [ -n "${2:-}" ] && [ $# -eq 2 ] || { echo "usage: sh scripts/premises/live-quota-claude.sh --zygo <path>"; exit 1; }
[ -f "$2" ] && [ -x "$2" ] || { echo "live: $2 is not an executable file"; exit 1; }
for t in tmux python3 jq git; do command -v "$t" >/dev/null || { echo "live: $t is not on PATH"; exit 1; }; done
ZYGO_BIN=$(python3 -I -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$2")
HUD_CC_DIR=${CLAUDE_CONFIG_DIR:-}
unset TMUX TMUX_PANE
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
TERM=xterm-256color

SOCK="zygo-pq1-$$"
tmux() { command tmux -u -L "$SOCK" -f /dev/null "$@"; }
pq_end() {
  trap - EXIT INT TERM HUP PIPE
  command tmux -L "$SOCK" kill-server 2>/dev/null || true
  rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$SOCK" 2>/dev/null || true
  live_end "$1"
}
trap 'pq_end $?' EXIT
trap 'pq_end 129' HUP
trap 'pq_end 130' INT
trap 'pq_end 141' PIPE
trap 'pq_end 143' TERM

v=$("$CLAUDE_BIN" --version 2>/dev/null || true)
LIVE_CC_VER=$(agent_ver "$v")
agent_ok "$LIVE_CC_VER" "$PIN_CC" || {
  echo "live: claude is $(agent_show "$v"); the minimum is $PIN_CC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }
LIVE_VER=$LIVE_CC_VER
case "$HOME$HUD_CC_DIR$TOOL_PATH$N2_SCRATCH$ZYGO_BIN" in
  *[[:space:]\']*) echo "live: a path (HOME, CLAUDE_CONFIG_DIR, PATH, the scratch dir or the zygo path) holds a blank or a quote"; exit 1 ;;
esac

FX="$REPO_DIR/fixtures/claude-code/hud"
mkdir -p "$FX"
READY="Claude Code v"   # the banner line; the HUD row is not shown before the first turn
PTR=$(printf '\342\235\257')                                                        # U+276F, the pointer of a Claude Code menu
TRUST_YES="Yes, I trust"

live_run pq1
Q=$RUN
WT="$Q/wt/pq1-work"
git -C "$R" worktree add -q -b pq1-b "$WT"
cat >"$Q/zygo.toml" <<'TOML'
[role.lead]
model = "claude-opus-5-5@claude"
[role.design]
model = "claude-fable-5-2@claude"
[role.plan]
model = "claude-opus-5-5@claude"
[role.triage]
model = "claude-opus-5-5@claude"
[role.review]
model = "claude-opus-5-5@claude"
[role.code]
model = "claude-sonnet-5-5@claude"
[role.read]
model = "claude-haiku-5-5@claude"
TOML

# The binary has the HUD seam: one hand run of the hook writes the dump file.
(cd "$Q" && env -i HOME="$HOME" PATH="$TOOL_PATH" ZYGO_SESSION_DIR="$Q/probe" ZYGO_TEST_HUD_DUMP="$Q/probe.json" \
  "$ZYGO_BIN" hook statusline </dev/null >/dev/null 2>&1) || true
[ -s "$Q/probe.json" ] || { echo "live: $ZYGO_BIN has no HUD test seams; build it with: cargo build -p zygo --features test-hooks"; exit 1; }

pane() { tmux capture-pane -p -t "=$1:" 2>/dev/null || true; }
trust_line() { pane "$1" | grep -F "$TRUST_YES" | tail -n 1; }
# One key step on the folder trust question (as live-hud.sh hud_trust). Prints the polls used.
pq_trust() {
  case "$(trust_line "$1")" in
    "") echo 0 ;;
    *"$PTR"*)
      sleep 0.5
      case "$(trust_line "$1")" in *"$PTR"*) tmux send-keys -t "=$1:" Enter || true; sleep 1; echo 3 ;; *) echo 1 ;; esac ;;
    *) tmux send-keys -t "=$1:" Down || true; sleep 1; echo 2 ;;
  esac
}
# pq_up <session> <text>: the pane shows <text> (the trust question answered on the way) within 60 s; 1 otherwise.
pq_up() {
  _s=$1 _i=0
  until pane "$_s" | grep -qF "$2"; do
    case "$(pane "$_s")" in *"$TRUST_YES"*) _i=$((_i + $(pq_trust "$_s"))) ;; esac
    _i=$((_i + 1)); [ "$_i" -lt 120 ] || return 1
    sleep 0.5
  done
}
# pq_start <session> <command>: the command runs in a detached tmux session, in the worktree.
pq_start() {
  tmux_own "$1"
  echo "cd $WT && $2; echo pq-exit:\$?; sleep 3" >"$Q/tmux-$1.sh"
  tmux new-session -d -s "$1" -x 200 -y 50 -c "$WT" "/bin/sh $Q/tmux-$1.sh"
}
pq_stop() {
  tmux_send "$1" /exit 2>/dev/null || true
  sleep 3
  tmux kill-session -t "=$1" 2>/dev/null || true
}
BASE_ENV="HOME=$HOME ${HUD_CC_DIR:+CLAUDE_CONFIG_DIR=$HUD_CC_DIR} PATH=$TOOL_PATH TERM=xterm-256color LANG=C.UTF-8 DISABLE_AUTOUPDATER=1 ZYGO_NO_UPDATE_CHECK=1"

# ---- session p: through the zygo proxy, one short turn; poll the dump for rate_limits ----
START=$(date +%s)
pq_start p "env -i $BASE_ENV ZYGO_CONFIG=$Q/zygo.toml ZYGO_NERD_FONT=1 ZYGO_TEST_REFRESH_INTERVAL=2 ZYGO_TEST_HUD_DUMP=$Q/dump-p.json $ZYGO_BIN claude"
WHY=""
if pq_up p "$READY"; then
  sleep 5   # the prompt is ready a moment after the banner
  tmux_send p "Reply with the single word ready. Use no tool."
  _i=0
  until jq -e 'has("rate_limits")' "$Q/dump-p.json" >/dev/null 2>&1; do
    _i=$((_i + 1)); [ "$_i" -lt 240 ] || { WHY="no rate_limits in the dump within 120 s"; break; }
    sleep 0.5
  done
else
  WHY="no Claude Code banner in the pane within 60 s"
fi
cp "$Q/dump-p.json" "$Q/dump-p.keep.json" 2>/dev/null || true
pq_stop p

# ---- session h: the header names, `zygo claude -- -p --debug-file`; names only ----
(cd "$WT" && env -i $BASE_ENV ZYGO_CONFIG="$Q/zygo.toml" "$ZYGO_BIN" claude -- -p --debug-file "$Q/debug.txt" "Reply with the single word ready. Use no tool." </dev/null >"$Q/h.out" 2>"$Q/h.err") || true
grep -ioE 'anthropic-ratelimit-[a-z0-9-]+|x-ratelimit-[a-z0-9-]+|retry-after' "$Q/debug.txt" 2>/dev/null | tr 'A-Z' 'a-z' | sort -u >"$Q/headers.txt" || true

# ---- session d: only when the proxy run shows no rate_limits; one direct session, no proxy ----
DIRECT=null
if ! jq -e '.rate_limits.seven_day' "$Q/dump-p.keep.json" >/dev/null 2>&1; then
  cat >"$Q/capture.sh" <<EOF
#!/bin/sh
cat >"$Q/direct-stdin.json"
EOF
  chmod +x "$Q/capture.sh"
  pq_start d "env -i $BASE_ENV $CLAUDE_BIN --settings '{\"statusLine\":{\"type\":\"command\",\"command\":\"$Q/capture.sh\",\"refreshInterval\":2}}'"
  sleep 20   # the worktree is trusted by session p
  if true; then
    tmux_send d "Reply with the single word ready. Use no tool."
    _i=0
    until jq -e 'has("rate_limits")' "$Q/direct-stdin.json" >/dev/null 2>&1; do
      _i=$((_i + 1)); [ "$_i" -lt 240 ] || break
      sleep 0.5
    done
  fi
  if jq -e 'has("rate_limits")' "$Q/direct-stdin.json" >/dev/null 2>&1; then DIRECT=true; else DIRECT=false; fi
  pq_stop d
fi

# ---- the record: types and ranges, never values ----
python3 -I - "$Q/dump-p.keep.json" "$Q/headers.txt" "$FX/pq1-rate-limits.json" "$LIVE_CC_VER" "$START" "$DIRECT" "$WHY" <<'PY'
import datetime, json, sys
dump, headers, out, ver, start, direct, why = sys.argv[1:8]
start = int(start)
try:
    rl = json.load(open(dump)).get("rate_limits")
except (OSError, ValueError):
    rl = None
sd = rl.get("seven_day") if isinstance(rl, dict) else None
sd = sd if isinstance(sd, dict) else {}

def kind(x):
    if x is None:
        return "absent"
    if isinstance(x, bool):
        return "boolean"
    if isinstance(x, int):
        return "integer"
    if isinstance(x, float):
        return "number"
    if isinstance(x, str):
        return "string"
    return "other"

up, ra = sd.get("used_percentage"), sd.get("resets_at")
# The bounds of the value, not the value: 0 to 100; from the run start to a week and an hour after it.
pmin, pmax, rmin, rmax = 0, 100, start, start + 7 * 86400 + 3600
# The percentage is a number type (an integer or a fraction), the reset time an integer.
p_type = "number" if kind(up) in ("integer", "number") else kind(up)
r_type = kind(ra)
p_in = p_type == "number" and pmin <= up <= pmax
r_in = r_type == "integer" and rmin <= ra <= rmax
names = [l.strip() for l in open(headers)] if headers and __import__("os").path.exists(headers) else []
names = [n for n in names if n]
notes = []
if not names:
    notes.append("no rate-limit header name in the debug file of one served response")
result = "pass" if (p_in and r_in) else "fail"
if result == "fail":
    notes.append(why or "rate_limits.seven_day missing or of another form")
rec = {
    "claude_code_version": ver,
    "date": datetime.date.today().isoformat(),
    "through_proxy": True,
    "seven_day": {
        "used_percentage": {"type": p_type, "min": pmin, "max": pmax},
        "resets_at": {"type": r_type, "min": rmin, "max": rmax},
    },
    "rate_limit_header_names": names,
    "result": result,
}
if direct != "null":
    rec["direct_session"] = {"rate_limits_present": direct == "true"}
if notes:
    rec["note"] = "; ".join(notes)
json.dump(rec, open(out, "w"), indent=2)
open(out, "a").write("\n")
print(result, "seven_day:", p_type, r_type)
PY
RES=$(jq -r .result "$FX/pq1-rate-limits.json")
PQ_TEXT="rate_limits.seven_day through the zygo proxy: used_percentage $(jq -r .seven_day.used_percentage.type "$FX/pq1-rate-limits.json"), resets_at $(jq -r .seven_day.resets_at.type "$FX/pq1-rate-limits.json"); record fixtures/claude-code/hud/pq1-rate-limits.json"
result PQ1 "$RES" "$PQ_TEXT"
live_done "$FX"
