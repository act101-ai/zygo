#!/bin/sh
# Live acceptance QH-9 (quota HUD design Q-G1, Q§5.3, Q§7: PQ1 "live gauge", PQ2 "through the zygo proxy"). Run by hand only;
# never from CI or a Rust test.
# Usage: sh scripts/premises/live-quota-hud.sh --zygo <path>   (<path>: cargo build -p zygo --features test-hooks)
# Two interactive `zygo claude` sessions in a private tmux server (tmux -L zygo-qh9-<pid>), one short turn each:
#   (a) the main role (lead) on the `claude` provider: line 1 of the pane shows `7d <bar> <L>% left` and no spend.
#       It sets `live_gauge` in fixtures/claude-code/hud/pq1-rate-limits.json.
#   (b) the main role on a `codex` route (as live-auth.sh): the cache of the session status reply
#       (statusline.json in the session folder) holds main_provider_kind codex, quota_used_percent 0 to 100 and
#       quota_resets_at after the run start, and line 1 shows the gauge. It sets `through_proxy` and `live_gauge` in
#       fixtures/codex-login/pq2-rate-limits.json, and its `result` (pass or fail).
# Prints LIVE PQ1 and LIVE PQ2 lines (pass|fail). Exit 0 when they are printed; exit 1 when a precondition fails
# (no Claude Code login or no ~/.codex/auth.json is BLOCKED: this script runs no login).
# The records hold booleans and types, never a value, a token or an id. The Codex login is read by the zygo proxy
# only (~/.codex/auth.json is not written: the token has more than the 300 s refresh margin left; the script stops
# when it has less than one hour). Spend: one short answer on each login; the same trust and HOME rules as
# live-quota-claude.sh.
[ "${1:-}" = --zygo ] && [ -n "${2:-}" ] && [ $# -eq 2 ] || { echo "usage: sh scripts/premises/live-quota-hud.sh --zygo <path>"; exit 1; }
[ -f "$2" ] && [ -x "$2" ] || { echo "live: $2 is not an executable file"; exit 1; }
for t in tmux python3 jq git; do command -v "$t" >/dev/null || { echo "live: $t is not on PATH"; exit 1; }; done
ZYGO_BIN=$(python3 -I -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$2")
HUD_CC_DIR=${CLAUDE_CONFIG_DIR:-}
unset TMUX TMUX_PANE
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
TERM=xterm-256color

SOCK="zygo-qh9-$$"
tmux() { command tmux -u -L "$SOCK" -f /dev/null "$@"; }
qh_end() {
  trap - EXIT INT TERM HUP PIPE
  command tmux -L "$SOCK" kill-server 2>/dev/null || true
  rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$SOCK" 2>/dev/null || true
  live_end "$1"
}
trap 'qh_end $?' EXIT
trap 'qh_end 129' HUP
trap 'qh_end 130' INT
trap 'qh_end 141' PIPE
trap 'qh_end 143' TERM

v=$("$CLAUDE_BIN" --version 2>/dev/null || true)
LIVE_CC_VER=$(agent_ver "$v")
agent_ok "$LIVE_CC_VER" "$PIN_CC" || {
  echo "live: claude is $(agent_show "$v"); the minimum is $PIN_CC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }
LIVE_VER=$LIVE_CC_VER
case "$HOME$HUD_CC_DIR$TOOL_PATH$N2_SCRATCH$ZYGO_BIN" in
  *[[:space:]\']*) echo "live: a path (HOME, CLAUDE_CONFIG_DIR, PATH, the scratch dir or the zygo path) holds a blank or a quote"; exit 1 ;;
esac

FX1="$REPO_DIR/fixtures/claude-code/hud"
FX2="$REPO_DIR/fixtures/codex-login"
READY="Claude Code v"   # the banner line; the HUD row is not shown before the first turn
PTR=$(printf '\342\235\257')                                                        # U+276F, the pointer of a Claude Code menu
TRUST_YES="Yes, I trust"

CODEX_AUTH="$HOME/.codex/auth.json"
[ -f "$CODEX_AUTH" ] || { echo "live: BLOCKED: no ChatGPT login ($CODEX_AUTH is absent); the operator runs codex login"; exit 1; }
# The proxy renews a token that expires within 300 s and would then write the file; stop when less than one hour is left.
python3 -I - "$CODEX_AUTH" <<'PY' || exit 1
import base64, json, sys, time
try:
    t = json.load(open(sys.argv[1]))["tokens"]["access_token"].split(".")[1]
    exp = json.loads(base64.urlsafe_b64decode(t + "=" * (-len(t) % 4)))["exp"]
except Exception:
    print("live: BLOCKED: auth.json holds no readable ChatGPT access token"); sys.exit(1)
if exp - time.time() < 3600:
    print("live: BLOCKED: the Codex access token expires within one hour; the operator runs codex login"); sys.exit(1)
PY
SESSIONS="$HOME/.cache/zygo/sessions"
CODEX_MODEL=${QH9_CODEX_MODEL:-gpt-6.2-sol}

live_run qh9
Q=$RUN
WT="$Q/wt/qh9-work"
git -C "$R" worktree add -q -b qh9-b "$WT"
roles() { # roles <lead model>: every role on claude, the lead as given
  for _r in lead design plan triage review code read; do
    case $_r in
      lead) _m=$1 ;; design) _m=claude-fable-5-2@claude ;; code) _m=claude-sonnet-5-5@claude ;; read) _m=claude-haiku-5-5@claude ;;
      *) _m=claude-opus-5-5@claude ;;
    esac
    printf '[role.%s]\nmodel = "%s"\n' "$_r" "$_m"
  done
}
roles claude-opus-5-5@claude >"$Q/zygo-claude.toml"
roles "$CODEX_MODEL@codex" >"$Q/zygo-codex.toml"

# The binary has the HUD seam (the test-hooks build).
(cd "$Q" && env -i HOME="$HOME" PATH="$TOOL_PATH" ZYGO_SESSION_DIR="$Q/probe" ZYGO_TEST_HUD_DUMP="$Q/probe.json" \
  "$ZYGO_BIN" hook statusline </dev/null >/dev/null 2>&1) || true
[ -s "$Q/probe.json" ] || { echo "live: $ZYGO_BIN has no HUD test seams; build it with: cargo build -p zygo --features test-hooks"; exit 1; }

pane() { tmux capture-pane -p -t "=$1:" 2>/dev/null || true; }
trust_line() { pane "$1" | grep -F "$TRUST_YES" | tail -n 1; }
# One key step on the folder trust question (as live-hud.sh hud_trust). Prints the polls used.
qh_trust() {
  case "$(trust_line "$1")" in
    "") echo 0 ;;
    *"$PTR"*)
      sleep 0.5
      case "$(trust_line "$1")" in *"$PTR"*) tmux send-keys -t "=$1:" Enter || true; sleep 1; echo 3 ;; *) echo 1 ;; esac ;;
    *) tmux send-keys -t "=$1:" Down || true; sleep 1; echo 2 ;;
  esac
}
# qh_up <session> <text>: the pane shows <text> (the trust question answered on the way) within 60 s; 1 otherwise.
qh_up() {
  _s=$1 _i=0
  until pane "$_s" | grep -qF "$2"; do
    case "$(pane "$_s")" in *"$TRUST_YES"*) _i=$((_i + $(qh_trust "$_s"))) ;; esac
    _i=$((_i + 1)); [ "$_i" -lt 120 ] || return 1
    sleep 0.5
  done
}
# qh_start <session> <command>: the command runs in a detached tmux session, in the worktree.
qh_start() {
  tmux_own "$1"
  echo "cd $WT && $2; echo pq-exit:\$?; sleep 3" >"$Q/tmux-$1.sh"
  tmux new-session -d -s "$1" -x 200 -y 50 -c "$WT" "/bin/sh $Q/tmux-$1.sh"
}
qh_stop() {
  tmux_send "$1" /exit 2>/dev/null || true
  sleep 3
  tmux kill-session -t "=$1" 2>/dev/null || true
}
BASE_ENV="HOME=$HOME ${HUD_CC_DIR:+CLAUDE_CONFIG_DIR=$HUD_CC_DIR} PATH=$TOOL_PATH TERM=xterm-256color LANG=C.UTF-8 DISABLE_AUTOUPDATER=1 ZYGO_NO_UPDATE_CHECK=1"

# gauge_line <session>: the pane line with the gauge (`7d <bar> <L>% left`); empty when none.
gauge_line() { pane "$1" | grep -E '7d .*[0-9]+% left' | tail -n 1; }
# gauge_ok <line>: the gauge text is there and the same line holds no spend amount ($).
gauge_ok() { [ -n "$1" ] && case "$1" in *'$'*) return 1 ;; *) return 0 ;; esac; }
# one_turn <session> <seconds> <test command...>: one short turn, then the test is polled.
one_turn() {
  _s=$1 _t=$2; shift 2
  if qh_up "$_s" "$READY"; then
    sleep 5   # the prompt is ready a moment after the banner
    tmux_send "$_s" "Reply with the single word ready. Use no tool."
    _i=0
    until "$@"; do
      _i=$((_i + 1)); [ "$_i" -lt $((_t * 2)) ] || { WHY="no result within $_t s"; return 0; }
      sleep 0.5
    done
  else
    WHY="no Claude Code banner in the pane within 60 s"
  fi
}
BASE_ENV="HOME=$HOME ${HUD_CC_DIR:+CLAUDE_CONFIG_DIR=$HUD_CC_DIR} PATH=$TOOL_PATH TERM=xterm-256color LANG=C.UTF-8 DISABLE_AUTOUPDATER=1 ZYGO_NO_UPDATE_CHECK=1"

# ---- session a: main role on claude ----
gauge_a() { [ -n "$(gauge_line a)" ]; }
START=$(date +%s)
WHY=""
qh_start a "env -i $BASE_ENV ZYGO_CONFIG=$Q/zygo-claude.toml ZYGO_NERD_FONT=1 ZYGO_TEST_REFRESH_INTERVAL=2 $ZYGO_BIN claude"
one_turn a 120 gauge_a
LINE_A=$(gauge_line a)
pane a >"$Q/pane-a.txt"
qh_stop a
if gauge_ok "$LINE_A"; then GAUGE_A=true; else GAUGE_A=false; fi
WHY_A=$WHY

# ---- session b: main role on codex ----
START_B=$(date +%s)
WHY=""
# cache_b: the status cache of the newest session folder made since START_B (empty when none).
cache_b() {
  for _d in $(ls -dt "$SESSIONS"/*/ 2>/dev/null); do
    [ "$(stat -c %Y "$_d")" -ge "$START_B" ] || continue
    [ -s "${_d}statusline.json" ] && { printf '%s\n' "${_d}statusline.json"; return 0; }
  done
  return 1
}
quota_b() {
  _f=$(cache_b) || return 1
  jq -e '.status | (.main_provider_kind == "codex") and (.quota_used_percent | type == "number")' "$_f" >/dev/null 2>&1
}
gauge_b() { quota_b && [ -n "$(gauge_line b)" ]; }
qh_start b "env -i $BASE_ENV ZYGO_CONFIG=$Q/zygo-codex.toml ZYGO_NERD_FONT=1 ZYGO_TEST_REFRESH_INTERVAL=2 $ZYGO_BIN claude"
one_turn b 150 gauge_b
LINE_B=$(gauge_line b)
pane b >"$Q/pane-b.txt"
cp "$(cache_b)" "$Q/status-b.json" 2>/dev/null || true
qh_stop b
if gauge_ok "$LINE_B"; then GAUGE_B=true; else GAUGE_B=false; fi
WHY_B=$WHY

# ---- the records: booleans, types and ranges; never a value ----
python3 -I - "$Q/status-b.json" "$START_B" "$GAUGE_A" "$GAUGE_B" "$FX1/pq1-rate-limits.json" "$FX2/pq2-rate-limits.json" "$WHY_A" "$WHY_B" <<'PY'
import json, sys
status, start, ga, gb, pq1, pq2, why_a, why_b = sys.argv[1:9]
start = int(start)
try:
    st = json.load(open(status)).get("status") or {}
except (OSError, ValueError):
    st = {}
used, reset = st.get("quota_used_percent"), st.get("quota_resets_at")
through = (st.get("main_provider_kind") == "codex" and isinstance(used, (int, float)) and not isinstance(used, bool)
           and 0 <= used <= 100 and isinstance(reset, int) and not isinstance(reset, bool) and reset > start)

def merge(path, fields, result, note):
    r = json.load(open(path))
    r.update(fields)
    r["result"] = result
    if note:
        r["note"] = (r["note"] + "; " if r.get("note") else "") + note
    json.dump(r, open(path, "w"), indent=2)
    open(path, "a").write("\n")

a, b = ga == "true", gb == "true"
merge(pq1, {"live_gauge": a}, "pass" if a else "fail", "" if a else "live gauge: " + (why_a or "no gauge line without a spend amount"))
ok = through and b
merge(pq2, {"through_proxy": through, "live_gauge": b}, "pass" if ok else "fail",
      "" if ok else "live: " + (why_b or "status reply without the codex kind and a valid quota, or no gauge line"))
print("a:", a, "b: through_proxy", through, "live_gauge", b)
PY
RES1=$(jq -r .result "$FX1/pq1-rate-limits.json")
RES2=$(jq -r .result "$FX2/pq2-rate-limits.json")
result PQ1 "$RES1" "live gauge with the main role on claude: $GAUGE_A; record fixtures/claude-code/hud/pq1-rate-limits.json"
LIVE_VER=$(jq -r .codex_version "$FX2/pq2-rate-limits.json")
result PQ2 "$RES2" "through the zygo proxy $(jq -r .through_proxy "$FX2/pq2-rate-limits.json"), live gauge with the main role on codex: $GAUGE_B; record fixtures/codex-login/pq2-rate-limits.json"
live_done "$FX2"
