#!/bin/sh
# Live probe PRB-1 (HUD design H§12 "Probe first"): a temporary statusLine command (hud_probe.py) in the
# real Claude Code, on Linux or macOS, for PH1 PH2 PH3 PH4 PH5 PH6 PH7 PH9 PH11 PH12; PH13 on OpenCode.
# Run by hand only; never from CI or a Rust test.
# Usage: sh scripts/premises/live-hud-probe.sh   (claude and opencode on PATH; tmux 3.2 or later, python3, jq)
# Prints eleven lines, LIVE <id> verified|failed|observed (agent <version>): <text>. Exit 0 when the eleven
# lines are printed (a failed line does not change the exit status); exit 1 when a precondition fails,
# before any agent starts.
#
# What it does to the operator's machine:
# - Claude Code runs as `claude --settings <run file>` (no zygo), twice: in a private tmux server
#   (tmux -L zygo-prb-<pid>, no tmux config file, 200 x 50) and on a pseudo-terminal of 100 columns. The
#   settings file holds only the statusLine command; a --settings statusLine comes before the user's.
#   No settings file of the user is written.
# - Both runs use the real HOME and the caller's CLAUDE_CONFIG_DIR, so Claude Code reads the operator's
#   login, settings, hooks, plugins and MCP servers. DISABLE_AUTOUPDATER=1 is set. No prompt is typed:
#   Claude Code sends only its own start requests.
# - Claude Code asks whether it trusts the run's temporary repository; the script answers yes (it moves the
#   pointer to "Yes, I trust this folder", reads the pane to see it there, then sends Enter). Claude Code
#   keeps that answer for the path in its config file (2.1.330 with no prompt: a trust entry, no project
#   folder); the script does not delete it.
# - PH13 runs `opencode --help`, `opencode debug --help` and `opencode debug config --pure` with a temporary
#   HOME; OpenCode sends no model request there.
# - The traps end the private tmux server (and so Claude Code in it), the pseudo-terminal session and the
#   background processes, and remove the scratch tree.
#
# The form `sh scripts/premises/live-hud-probe.sh --only SL-PS1` (node SL-15; status line design SL§11 PS1)
# runs only the part SL-PS1: does Claude Code count each of the line 2 glyphs U+25B6, U+2716, U+25B7 and
# U+25C6 (and the plain mark U+2666) as 1 cell, and show it? It needs claude only (no opencode) and prints
# one line, LIVE SL-PS1 verified|failed|not-run (agent <version>): <text>; on verified or failed it writes
# fixtures/claude-code/hud/prb-1-sl-ps1.json and no other fixture. What it does to the machine:
# - Claude Code runs once as `claude --settings <run file>` (no zygo) in the same private tmux server
#   (200 x 50), with `env -i`, a temporary HOME (CLAUDE_CONFIG_DIR and XDG_* under it; onboarding done,
#   the run repository trusted), the mock upstream of lib.sh on 127.0.0.1 (ANTHROPIC_BASE_URL) and the
#   dummy key built at run time, DISABLE_AUTOUPDATER=1, CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 and
#   CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1. No stored login, no real HOME, no settings
#   file of the user is read or written; the model API goes to the mock. No prompt is typed.
# - Bounds: 60 s for the session start, 10 s for each phase change, 10 s for the session end.

for t in tmux python3 jq; do command -v "$t" >/dev/null || { echo "live: $t is not on PATH"; exit 1; }; done
PRB_ONLY=""
if [ $# -eq 2 ] && [ "$1" = --only ] && [ "$2" = SL-PS1 ]; then
  PRB_ONLY=SL-PS1
elif [ $# -ne 0 ]; then
  echo "usage: sh scripts/premises/live-hud-probe.sh [--only SL-PS1]"; exit 1
fi
PRB_CC_DIR=${CLAUDE_CONFIG_DIR:-}
unset TMUX TMUX_PANE
# The SL-PS1 form needs claude only: the runner's own (unexported) N2_AGENTS, read by lib.sh.
[ -z "$PRB_ONLY" ] || N2_AGENTS=claude
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps

# Every tmux call of this script and of lib.sh and live.sh goes to a private server with no config file.
PRB_SOCK="zygo-prb-$$"
tmux() { command tmux -u -L "$PRB_SOCK" -f /dev/null "$@"; }
# prb_end <status>: end the private tmux server (and every agent session in it), remove its socket file,
# end each process of LIVE_PIDS and wait for it (the pseudo-terminal driver ends session p's process group
# in its own time; it ignores a second signal there, round 2), then live_end (removes the scratch tree and
# exits with <status>).
prb_end() {
  trap - EXIT INT TERM HUP PIPE
  command tmux -L "$PRB_SOCK" -f /dev/null kill-server 2>/dev/null || true
  rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$PRB_SOCK" 2>/dev/null || true
  for _p in $LIVE_PIDS; do
    kill "$_p" 2>/dev/null || true
    wait "$_p" 2>/dev/null || true
  done
  LIVE_PIDS=""
  live_end "$1"
}
trap 'prb_end $?' EXIT
trap 'prb_end 129' HUP
trap 'prb_end 130' INT
trap 'prb_end 141' PIPE
trap 'prb_end 143' TERM

if [ -z "$PRB_ONLY" ]; then
  pinned_agents
else
  # The Claude Code version only, with an empty environment and HOME = the scratch dir (no login read).
  v=$(env -i PATH="$TOOL_PATH" HOME="$N2_SCRATCH" "$CLAUDE_BIN" --version 2>/dev/null || true)
  LIVE_CC_VER=$(agent_ver "$v")
  agent_ok "$LIVE_CC_VER" "$PIN_CC" || {
    echo "live: claude is $(agent_show "$v"); the minimum is $PIN_CC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }
  LIVE_VER=$LIVE_CC_VER
fi
TMUX_VER=$(command tmux -V | sed 's/^tmux //')
ver_ge "$(printf '%s' "$TMUX_VER" | sed 's/[^0-9.].*$//')" 3.2 || { echo "live: tmux is $TMUX_VER; the minimum is 3.2"; exit 1; }
case "$HOME$PRB_CC_DIR$TOOL_PATH$N2_SCRATCH$PREMISES_DIR" in
  *[[:space:]\']*) echo "live: a path (HOME, CLAUDE_CONFIG_DIR, PATH, the scratch dir or the checkout) holds a blank or a quote"; exit 1 ;;
esac

FX="$REPO_DIR/fixtures/claude-code/hud"
mkdir -p "$FX"
LOGO=$(printf '\360\235\230\207\360\235\230\206\360\235\227\264\360\235\227\274')   # U+1D607 U+1D606 U+1D5F4 U+1D5FC
PTR=$(printf '\342\235\257')                                                        # U+276F, the pointer of a Claude Code menu
SCISSORS=$(printf '\342\234\202')                                                   # U+2702
TRUST_YES="Yes, I trust"                                                            # the accept option of the folder trust question
PY="$PREMISES_DIR/hud_probe.py"
PYTHON=$(command -v python3)
hp() { python3 -I "$PY" "$@"; }

# line <id> <word> <text>: the LIVE line (live.sh result), also kept for the results fixture; a parenthesis
# of the text becomes a bracket (round 2, B3).
line() { _id=$1 _w=$2; shift 2; result "$_id" "$_w" "$(printf '%s' "$*" | tr '()' '[]')" | tee -a "$P/lines.txt"; }
# cc_env: the environment words of each Claude Code launch (the login, settings and plugins of the caller).
cc_env() { echo "HOME=$HOME ${PRB_CC_DIR:+CLAUDE_CONFIG_DIR=$PRB_CC_DIR} PATH=$TOOL_PATH TERM=xterm-256color LANG=C.UTF-8 DISABLE_AUTOUPDATER=1"; }
pane() { tmux capture-pane -p -t "=$1:" 2>/dev/null || true; }
shows() { pane "$1" | grep -qF -- "$2"; }
# wait_until <seconds> <command>: poll every 0.5 s; 1 on timeout.
wait_until() {
  _n=$(($1 * 2)); shift
  _i=0
  until "$@"; do _i=$((_i + 1)); [ "$_i" -lt "$_n" ] || return 1; sleep 0.5; done
}
# trust_line <session>: the pane line of the accept option of the folder trust question (empty: no question).
trust_line() { pane "$1" | grep -F "$TRUST_YES" | tail -n 1; }
# prb_trust <session>: one key step on the folder trust question (LIV-1, live run finding D1: Claude Code
# 2.1.330 starts with the pointer on "No, exit", so Enter alone ends the session). The pointer is not on
# the accept line: Down. The pointer is on the accept line in two readings 0.5 s apart: Enter. A key that
# Claude Code did not take is sent again by the next step. Prints the number of 0.5 s polls it used.
prb_trust() {
  case "$(trust_line "$1")" in
    "") echo 0 ;;
    *"$PTR"*)
      sleep 0.5
      case "$(trust_line "$1")" in *"$PTR"*) tmux send-keys -t "=$1:" Enter || true; sleep 1; echo 3 ;; *) echo 1 ;; esac ;;
    *) tmux send-keys -t "=$1:" Down || true; sleep 1; echo 2 ;;
  esac
}
# prb_wait <session> <text>: the text is in the pane within 60 s; answers the folder trust question with
# yes. 1 when it is not; PRB_WHY then says why.
prb_wait() {
  _i=0
  until shows "$1" "$2"; do
    _p=$(pane "$1")
    case "$_p" in
      *prb-exit:*)
        PRB_WHY="claude ended: $(printf '%s\n' "$_p" | grep -E 'prb-exit:' | sed -n 1p | cut -c1-80)"
        return 1 ;;
      *"$TRUST_YES"*) _i=$((_i + $(prb_trust "$1"))) ;;
    esac
    _i=$((_i + 1)); [ "$_i" -lt 120 ] || { PRB_WHY="timeout: no probe status line in the pane within 60 s"; return 1; }
    sleep 0.5
  done
}
# prb_stop <session>: /exit, at most 10 s for the end, then kill the session.
prb_stop() {
  tmux_send "$1" /exit 2>/dev/null || true
  _i=0
  while tmux has-session -t "=$1" 2>/dev/null && ! shows "$1" prb-exit:; do
    _i=$((_i + 1)); [ "$_i" -lt 20 ] || break
    sleep 0.5
  done
  tmux kill-session -t "=$1" 2>/dev/null || true
}
# phase <name>: the phase file that the probe command reads at its start (temporary file, then rename).
phase() { printf '%s\n' "$1" >"$T/phase.tmp" && mv "$T/phase.tmp" "$T/phase"; }
# cap <phase> <seconds> <escapes 0|1>: captures of session t every 0.5 s.
cap() { hp capture "$PRB_SOCK" t "$T" "$1" "$2" "$3" || true; }
# note <text>: a line on stderr; the run goes on.
note() { echo "live-hud-probe: $*" >&2; }

# ---- the form --only SL-PS1 (node SL-15): the line 2 glyphs, on the mock upstream, temporary HOME ----
if [ "$PRB_ONLY" = SL-PS1 ]; then
  live_run ps1
  P=$RUN
  T="$P/t"
  mkdir -p "$T/log" "$P/out"
  : >"$P/lines.txt"
  printf 'verbose\n' >"$T/phase"
  hp settings "$PYTHON" "$PY" "$T" 2 "$T/settings.json"
  tmux_own w
  tmux new-session -d -s w -x 40 -y 5 "sleep 60"
  hp widths "$PRB_SOCK" w "$P/tw.json" ps1
  tmux kill-session -t "=w" 2>/dev/null || true
  start_mock
  # The model API goes to the mock; the two CLAUDE_CODE_DISABLE_* names stop Claude Code's other
  # traffic, as live-sp1.sh does.
  EXTRA_ENV="LANG=C.UTF-8 DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1"
  tmux_claude ps1 --settings "$T/settings.json"
  PS1_WHY=""
  if prb_wait ps1 "$LOGO"; then
    for x in A E F G H I; do
      phase "wide$x"
      wait_until 10 shows ps1 "P|wide$x probe" || note "no wide$x rows within 10 s"
      sleep 1
      hp capture "$PRB_SOCK" ps1 "$T" "wide$x" 1 0 || true
    done
  else
    PS1_WHY=$PRB_WHY
  fi
  prb_stop ps1
  stop_mock
  hp ps1 "$T" 200 "$P/tw.json" >"$P/ps1.json" || echo '{}' >"$P/ps1.json"
  s() { jq -r "$1" "$P/ps1.json" 2>/dev/null || echo "-"; }
  W=$(s '.word // "none"')
  G=$(s '(.glyphs // {}) | to_entries | map(.key + " " + .value.code + " " + (if .value.observed
        then ((.value.cells // "-" | tostring) + " cell, " + (if .value.shown then "shown" else "not shown" end)
              + ", " + (.value.diff // "-" | tostring) + " fewer ruler cells")
        else "not observed: " + (.value.why // "") end)) | join("; ")')
  B="the ASCII row shows ruler $(s '.base.ruler // "-"'), $(s '.base.class // "-"'); tmux $TMUX_VER cell widths $(s '(.glyphs // {}) | map(.tmux_width // "-" | tostring) | join(" ")')"
  case "$W" in
    verified) line SL-PS1 verified "$G; $B; mock upstream, temporary HOME" ;;
    failed) line SL-PS1 failed "failed: $(s '.failed | join(" ")'); $G; $B; mock upstream, temporary HOME" ;;
    *)
      N=$PS1_WHY
      [ -n "$N" ] || N="$(s '.not_observed // [] | join(" ")'): $G"
      line SL-PS1 not-run "not observed: $N; mock upstream" ;;
  esac
  case "$W" in
    verified | failed)
      jq --arg date "$(date +%Y-%m-%d)" --arg cc "$LIVE_CC_VER" --arg tmux "$TMUX_VER" --arg os "$(uname -s)" \
        '{result: del(.rows), rows: .rows, run: {date: $date, claude_code: $cc, tmux: $tmux, os: $os, pane: "200x50",
          refresh_interval_s: 2, upstream: "mock", home: "temporary"}}' "$P/ps1.json" >"$P/sl-ps1.json"
      scrub "$P/sl-ps1.json" >"$P/out/prb-1-sl-ps1.json"
      # Only this file: the other prb-1-* fixtures belong to the full form.
      rm -f "$FX/prb-1-sl-ps1.json"
      cp "$P/out/prb-1-sl-ps1.json" "$FX/"
      live_done "$FX" ;;
  esac
  exit 0
fi

live_run probe
P=$RUN
T="$P/tmux"
Q="$P/pty"
mkdir -p "$T/log" "$Q/log" "$P/fx" "$P/oc"
hp settings "$PYTHON" "$PY" "$T" 2 "$T/settings.json"
hp settings "$PYTHON" "$PY" "$Q" 2 "$Q/settings.json"
printf 'verbose\n' >"$T/phase"
printf 'verbose\n' >"$Q/phase"
: >"$P/lines.txt"

# ---- tmux's own cell widths of the probe glyphs (session w, no agent) ----
tmux_own w
tmux new-session -d -s w -x 40 -y 5 "sleep 60"
hp widths "$PRB_SOCK" w "$P/tw.json"
tmux kill-session -t "=w" 2>/dev/null || true

# ---- session t: Claude Code with the probe status line, 200 x 50, in tmux; no prompt ----
T_WHY=""
tmux_own t
echo "cd $R && env -i $(cc_env) $CLAUDE_BIN --settings $T/settings.json; echo prb-exit:\$?; sleep 3" >"$P/tmux-t.sh"
tmux new-session -d -s t -x 200 -y 50 -c "$R" "/bin/sh $P/tmux-t.sh"
if prb_wait t "$LOGO"; then
  sleep 3
  cap verbose 1 1
  phase compact
  wait_until 10 shows t "$SCISSORS" || note "no compact row within 10 s"
  sleep 1
  cap compact 1 1
  for x in A B C D; do
    phase "wide$x"
    wait_until 10 shows t "P|wide$x probe" || note "no wide$x rows within 10 s"
    sleep 1
    cap "wide$x" 1 0
  done
  # early after the wide phases: a Claude Code that does not tolerate it ends there, after PH3 to PH9.
  phase early
  wait_until 10 shows t "PH11 early" || note "no early row within 10 s"
  cap early 12 0   # about 6 early runs at refreshInterval 2 s, so 3 or more are judged (round 2)
  phase slow
  cap slow 20 0
  phase done
  wait_until 10 shows t "PROBE DONE" || note "no PROBE DONE row within 10 s"
  cap done 1 0
else
  T_WHY=$PRB_WHY
fi
prb_stop t

# ---- session p: outside tmux, on a pseudo-terminal of 100 columns; no prompt ----
# shellcheck disable=SC2046
python3 -I "$PY" pty "$Q/log" 100 60 "$R" "$(command -v env)" -i $(cc_env) "$CLAUDE_BIN" --settings "$Q/settings.json" &
LIVE_PIDS=$!
P_RC=0
wait "$LIVE_PIDS" || P_RC=$?
LIVE_PIDS=""
case "$P_RC" in
  0) P_WHY="" ;;
  3) P_WHY="pseudo-terminal session: no probe run within 60 s" ;;
  5) P_WHY="pseudo-terminal session: Claude Code showed the folder trust question, which the script does not answer there" ;;
  *) P_WHY="pseudo-terminal session: the driver ended with status $P_RC" ;;
esac

# ---- PH13: OpenCode help and inline config keys (temporary HOME) ----
hp ph13 "$OPENCODE_BIN" "$P/oc" "$P/ph13.json" || true

# ---- analysis and the LIVE lines ----
hp analyze "$T" "$Q" 200 100 "$P/tw.json" "$P/stdin.json" >"$P/an.json" || echo '{}' >"$P/an.json"
j() { jq -r "$1" "$P/an.json"; }
o() { jq -r "$1" "$P/ph13.json" 2>/dev/null || echo error; }
# pass <id>: the gate of the id's word, from hud_probe.py analyze (round 2: one place, tested offline).
pass() { [ "$(j ".pass.$1 // false")" = true ]; }
# Each LIVE text goes into a dated note *(…)* of the HUD spec, so the texts hold no parenthesis (round 2,
# B3); line() turns one that comes from a pane or JSON into a bracket.

if [ -n "$T_WHY" ]; then
  line PH1 failed "$T_WHY"
elif pass PH1; then
  line PH1 verified "capture-pane -e on tmux $TMUX_VER of the H§6.3 verbose printf bytes: stripe fg 1,3,6, logo bold fg 15, worktree name fg 172 as 38;5;n"
else
  line PH1 failed "16-color part $(j '.sgr.ok16 // false'), 256-color part $(j '.sgr.ok256 // false'): $(jq -c .sgr "$P/an.json")"
fi

if [ -n "$T_WHY" ]; then
  line PH2 failed "$T_WHY"
elif pass PH2; then
  line PH2 verified "the two rows of the H§6.3 verbose printf show as two rows on tmux $TMUX_VER at 200 columns"
else
  line PH2 failed "the H§6.3 verbose printf shows rows: $(j .two.rows); $(jq -c .two "$P/an.json")"
fi

C3=$(j .wide.A.class)
T3="a row of 302 cells in a 200-column pane shows $(j '.wide.A.shown // "-"') cells, ruler $(j '.wide.A.ruler // "-"'), ends in …: $(j '.wide.A.ellipsis // "-"')"
if [ -n "$T_WHY" ]; then
  line PH3 failed "$T_WHY"
elif pass PH3; then
  line PH3 verified "cut: $T3; the next line does not go on with the row"
elif [ "$C3" = wrapped ]; then
  line PH3 failed "wrapped: $T3; the next line goes on with the row"
else
  line PH3 failed "not observed: $C3: $(j '.wide.A.why // ""')"
fi

TT=$(j .ph4.tty_t) TP=$(j .ph4.tty_p) CT=$(j .ph4.col_t) CP=$(j .ph4.col_p) LOSS=$(j .ph4.loss)
T4="a: /dev/tty in the command: tmux 200 columns: $TT, pseudo-terminal 100 columns: $TP; b: COLUMNS: tmux $CT, pseudo-terminal $CP; c: status area = pane width - $LOSS at 200 columns, indent $(j .ph4.indent), right gap $(j .ph4.gap)"
if pass PH4; then
  line PH4 verified "$T4"
else
  line PH4 failed "${T_WHY:+$T_WHY; }${P_WHY:+$P_WHY; }$T4"
fi

# PH5 names the sessions that logged a parsed stdin (round 2, finding 1).
case "$(j '.ph5.sessions | join(" ")')" in
  "tmux pty") S5="the tmux and pseudo-terminal sessions" ;;
  tmux) S5="the tmux session; the pseudo-terminal session logged no run" ;;
  pty) S5="the pseudo-terminal session; the tmux session logged no run" ;;
  *) S5="no session" ;;
esac
if pass PH5; then
  line PH5 verified "stdin effort is of type $(j '.ph5.first_effort | type'), $(jq -c .ph5.first_effort "$P/an.json"), in every logged run of $S5; stdin keys of the first run: $(j '.ph5.first_keys | join(" ")')"
else
  line PH5 failed "${T_WHY:+$T_WHY; }stdin effort shapes: $(j '.ph5.efforts | join(" ")'); parsed runs: $(j .ph5.runs), unparsed runs: $(j .ph5.unparsed); sessions: $S5"
fi

# wide_text <X> <glyph text> <glyph count>: the measured cells of one wide row.
wide_text() { echo "Claude Code counts $2 at cell width $(j ".wide.$1.c // \"-\""): the row with $3 shows $(j ".wide.$1.diff // \"-\"") fewer ruler cells than the ASCII row, $(j '.wide.A.ruler // "-"') against $(j ".wide.$1.ruler // \"-\"")"; }
if [ -n "$T_WHY" ]; then
  line PH6 failed "$T_WHY"
elif pass PH6; then
  line PH6 verified "$(wide_text B U+F0645 '10 glyphs')"
else
  line PH6 failed "$(wide_text B U+F0645 '10 glyphs')$(j '.wide.B.why // "" | if . == "" then "" else "; " + . end')"
fi

# PH7 and PH9 measure cell widths only (round 2, finding 2).
T7="cell widths only: $(wide_text C U+2702 '10 glyphs'); tmux $TMUX_VER cell width $(j '.tw.C // "-"'); U+FE0F after it in the compact row: $(j .compact.vs16); text or emoji presentation in a terminal font: not checked"
if [ -n "$T_WHY" ]; then
  line PH7 failed "$T_WHY"
elif pass PH7; then
  line PH7 verified "$T7"
else
  line PH7 failed "$T7"
fi

T9="cell widths only: $(wide_text D 'each logo letter' '20 letters'); tmux $TMUX_VER cell width $(j '.tw.D // "-"'); logo and reflection start at column $(j .two.logo_col) and $(j .two.refl_col); glyph shapes in a terminal font: not checked"
if [ -n "$T_WHY" ]; then
  line PH9 failed "$T_WHY"
elif pass PH9; then
  line PH9 verified "$T9"
else
  line PH9 failed "$T9"
fi

# EPIPE reach (round 2, finding 3): Claude Code writes the whole stdin before the command can close it
# when the payload fits in the pipe buffer (64 KiB, the Linux default); the size comes from the other phases.
case "$(j '.ph11.stdin_max_bytes // "none"')" in
  none) E11="; EPIPE reach unknown: no stdin size was logged" ;;
  *) if [ "$(j '.ph11.stdin_max_bytes')" -lt 65536 ]; then
       E11="; EPIPE likely not exercised: each logged stdin payload is smaller than a 64 KiB pipe buffer, so Claude Code's write likely ended before the command closed stdin"
     else
       E11="; a logged stdin payload is larger than a 64 KiB pipe buffer"
     fi ;;
esac
if [ -n "$T_WHY" ]; then
  line PH11 failed "$T_WHY"
elif pass PH11; then
  line PH11 verified "a command that closes stdin unread and exits at once: each of 3 or more early runs that ended 2.5 s before the last capture showed its line, no run was lost to a stdout error or a missing end, no error text, and the status line went on after the phase$E11"
else
  line PH11 failed "a command that closes stdin unread and exits at once: lines shown $(j .ph11.shown) of $(j .ph11.runs) runs, judged $(j .ph11.judged), lost $(j .ph11.lost) with $(j .ph11.stdout_errors) stdout errors and $(j .ph11.no_end) runs with no end, error text $(j .ph11.error), went on after the phase $(j .ph11.after)$E11"
fi

case "$(j .ph12.class)" in
  kills) T12="Claude Code ends a running command when the next refresh comes" ;;
  waits) T12="Claude Code waits for a running command before it starts the next" ;;
  overlaps) T12="Claude Code starts the next command while the first still runs" ;;
  *) T12="" ;;
esac
SIGS=$(j '.ph12.signals | if length == 0 then "none" else join(",") end')
if [ -n "$T_WHY" ]; then
  line PH12 failed "$T_WHY"
elif pass PH12; then
  line PH12 observed "refreshInterval 2 s, a command that sleeps 5 s: $T12; signals seen: $SIGS; concurrent commands at most: $(j .ph12.max_concurrent); slow line shown: $(j .ph12.shown)"
else
  line PH12 failed "not observed: $(j .ph12.starts) slow runs started in 20 s, class $(j .ph12.class)"
fi

# PH13: the gate is cmd_ph13's .pass; a help call that fails or prints nothing is "not measured" (round 2, B2).
LIVE_VER=$LIVE_OC_VER
H13="--help exit $(o '.help["--help"].rc') with $(o '.help["--help"].bytes') bytes, debug --help exit $(o '.help["debug --help"].rc') with $(o '.help["debug --help"].bytes') bytes"
K13="statusLine $(o .keys.statusLine), statusline $(o .keys.statusline), status_line $(o .keys.status_line); control: username $(o .control.username), zygoProbeUnknownKey $(o .control.zygoProbeUnknownKey)"
if [ "$(o .pass)" = true ]; then
  line PH13 verified "OpenCode $LIVE_OC_VER: --help and debug --help exit 0 and name no status line; debug config --pure with each of 3 top-level keys drops it: $K13; nested keys not tested"
elif [ "$(o .help_measured)" != true ]; then
  line PH13 failed "not measured: OpenCode $LIVE_OC_VER: $H13; inline keys: $K13"
else
  line PH13 failed "OpenCode $LIVE_OC_VER: help matches: $(o '.help_hits | join("; ")'); inline keys: $K13"
fi
LIVE_VER=$LIVE_CC_VER

# ---- fixtures (RUN is the probe run, so scrub maps its paths) ----
[ "$(grep -c '^LIVE PH' "$P/lines.txt")" = 11 ] || { echo "live: $(grep -c '^LIVE PH' "$P/lines.txt") LIVE lines, not 11"; exit 1; }
hp fixtures "$T" "$Q" "$P/an.json" "$P/ph13.json" "$P/fx" || true
python3 -I -c 'import json, sys; json.dump(dict(zip(["date", "claude_code", "opencode", "tmux", "os"], sys.argv[1:]), pane="200x50", pty="100x50", refresh_interval=2), open(sys.argv[6], "w"), indent=1)' \
  "$(date +%Y-%m-%d)" "$LIVE_CC_VER" "$LIVE_OC_VER" "$TMUX_VER" "$(uname -s)" "$P/fx/run.json"
cp "$P/lines.txt" "$P/fx/results.txt"
mkdir -p "$P/out"
for f in "$P"/fx/*; do
  if [ -s "$f" ]; then scrub "$f" >"$P/out/prb-1-${f##*/}"; fi
done
# Only a run that got this far replaces the committed fixtures (round 2, finding 8).
rm -f "$FX"/prb-1-*
cp "$P"/out/prb-1-* "$FX"/
live_done "$FX"
