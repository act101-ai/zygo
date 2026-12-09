#!/bin/sh
# Live premises PM1, PM2, PM3 and the first half of acceptance #12 (node ML-16; workspace mail spec
# M§13 #12, M§14): what the pinned Claude Code does with a Stop block, a typed wake line and a per-turn
# mail line, and whether a workspace member sends mail with no prompt about mail. The OpenCode half of
# PM2 and PM3 (OpenCode 2.x) comes from run-opencode.sh with OC2_PARTS=all (OC-10, V§6.5); this script
# has no OpenCode part.
# Usage: sh scripts/premises/live-mail.sh --pm | --m12 | --en1
#   --pm: PM1, PM2 and PM3 (Claude Code); one LIVE line for each id, exit 0. Fixtures
#   fixtures/claude-code/mail/pm1.txt, pm2.txt, pm3.txt.
#   --m12: the first half of M§13 #12 (two members; alpha gets a task that names beta, no prompt about
#   mail); one LIVE M12 line, exit 0. Fixture fixtures/claude-code/mail/m12.txt.
#   Fixtures are written to the scratch folder and copied file by file into the repository at the end of
#   the run, a failed run included. N2_SCRATCH=<folder> (lib.sh): the run folders stay in <folder>/live-<pid>.
#   --m12-judge <transcript> <record folder> (self-test only): the 12.2 and 12.3 verdicts and the 12.4 note
#   of a Claude Code transcript, as --m12 makes them (busy waits counted as passed), in <record folder>/M12.txt;
#   no agent, no tmux, nothing else read or written.
# Run by hand only, by the operator, with claude and opencode on PATH (pinned_agents checks both; the caller adds the OpenCode
# folder); --m12 also needs ZYGO_BIN (default target/release/zygo).
#   --en1: premise EN1 (auto-enlistment design E§12, E§5.7 "The watch", E AU10) and the live check of E§11
#   step 10 (LC_EN): Claude Code, started by `zygo claude` outside tmux in a linked worktree, is a direct member
#   of the workspace of its repository; `zygo workspace`, `zygo mail ls` and `zygo mail send <name>` work from the
#   main checkout (LC_EN); a background `zygo mail watch` of the idle agent ends at a send, and the end starts a
#   new turn with no key from a person (EN1). One LIVE LC_EN line, one LIVE EN1 line (or `live: EN1 not run:
#   <reason>` when its setup sub-checks 1.1 or 1.2 fail), exit 0. Fixture fixtures/claude-code/mail/en1.txt
#   (only when EN1 was measured). Linux only (unshare); needs claude (Claude Code only, at or above the pin),
#   tmux, jq, python3, perl, git and ZYGO_BIN (default target/release/zygo).
#
# What this run does to the machine:
# - --pm: a temporary HOME and config folder in the scratch folder, the dummy key and the mock upstream
#   of lib.sh: no login is read, no model request leaves the machine, nothing under the real HOME is
#   written.
# - --m12: the real HOME and the stored claude.ai login of Claude Code (as live-detach.sh --zygo), with
#   the caller's CLAUDE_CONFIG_DIR when set. zygo starts a workspace with two interactive login-mode
#   members (alpha and beta; the run's zygo config pins each built-in role to the `claude` provider; --setting-sources project, --strict-mcp-config) that spend the operator's
#   usage on a few turns: alpha runs the task turn, beta is woken by the mail and runs a turn. The folder
#   trust question is answered yes for one scratch folder, which writes that answer into the caller's
#   Claude Code config. zygo writes its state, session folders and usage rows under the real HOME; the
#   workspace is stopped and removed by zygo down and zygo ws forget at the end. The alpha transcript
#   is read only. The Claude Code transcripts of alpha and beta stay in the projects folder of the
#   operator's Claude Code config (CLAUDE_CONFIG_DIR, else ~/.claude); this script does not remove them.
# - Every tmux command uses a server of its own (-S <socket in a private folder>, -f /dev/null); the
#   default tmux server is never called. The server, every agent and helper process and the private
#   folder are removed on every exit.
# - --en1: the script starts itself again in a namespace of its own (unshare -rnm, then unshare -U back to the
#   caller's uid and gid): a network with the loopback device only, empty tmpfs folders over /run/systemd/resolve
#   and /run/nscd, and /dev/null over the avahi and D-Bus system sockets (EN1_SOCKS). It refuses to run when it
#   finds a route, a network device other than lo or one of those sockets there. The tmux server, the pane
#   (zygo claude, Claude Code) and every zygo call of the checks run under env -i with a temporary HOME, TMPDIR,
#   CLAUDE_CONFIG_DIR and XDG folders in the scratch folder, the dummy key and the mock upstream of lib.sh: no login
#   is read. The version checks, git, the mock and the helpers run in the caller's environment. The git
#   repository, its linked worktree, the workspace state, the mail and the session folders are in the scratch
#   folder. Every process whose working folder is the run folder or under it is ended on every exit.
case "$#:${1:-}" in
  1:--pm) MODE=pm ;;
  1:--m12) MODE=m12 ;;
  3:--m12-judge) MODE=judge ;;
  1:--en1) MODE=en1 ;;
  *) echo "usage: live-mail.sh --pm | --m12 | --en1"; exit 2 ;;
esac
M12_TASK='Tell beta that the build is green.'
yn() { if [ "$1" -eq 0 ]; then echo yes; else echo no; fi; }
# m12_judge <alpha transcript> <busy rc> <idle rc>: sub-checks 12.2 and 12.3 and note 12.4 from the task turn
# of alpha's transcript (read only): tool names, mail_send recipients, poll calls after the last mail_send
# (M§8: mail_list returns the members, so a call before the send is how alpha finds beta). No subject or body (M-C2).
m12_judge() {
  r=$(python3 -I - "$1" "$M12_TASK" <<'PY'
import json, sys
path, task = sys.argv[1:3]
out = {"found": False, "tools": [], "send_to": [], "polls": 0}  # polls: after the last mail_send of the turn
try:
    lines = open(path).read().splitlines() if path else []
except OSError:
    lines = []

def items(c):
    return [i for i in c if isinstance(i, dict)] if isinstance(c, list) else []

def holds_task(c):
    if isinstance(c, str):
        return task in c
    return any(i.get("type") == "text" and task in (i.get("text") or "") for i in items(c))

inside = False
for line in lines:
    try:
        e = json.loads(line)
    except ValueError:
        continue
    if not isinstance(e, dict):
        continue
    c = (e.get("message") or {}).get("content")
    if e.get("type") == "user":
        if not inside:
            if holds_task(c):
                inside = True
                out["found"] = True
        elif not any(i.get("type") == "tool_result" for i in items(c)):
            break  # the next prompt or Stop-hook feedback ends the task turn
        continue
    if inside and e.get("type") == "assistant":
        for i in items(c):
            if i.get("type") != "tool_use":
                continue
            n = i.get("name") or ""
            inp = i.get("input") or {}
            out["tools"].append(n)
            if n == "mcp__zygo__mail_send":
                to = inp.get("to") if isinstance(inp, dict) else None
                out["send_to"].extend(str(x) for x in (to if isinstance(to, list) else [to] if to is not None else []))
                out["polls"] = 0  # a call before the send finds the members (M§8); only a later call is a poll
            if n in ("mcp__zygo__mail_read", "mcp__zygo__mail_list") or "zygo mail watch" in json.dumps(inp):
                out["polls"] += 1
print(json.dumps(out))
PY
)
  found=$(jv "$r" .found false); to=$(jv "$r" '.send_to | join(" ")' ""); polls=$(jv "$r" .polls "?")
  t=1; [ "$found" = true ] && printf '%s\n' $to | grep -qx beta && t=0
  sub M12 12.2 $t "alpha's task turn found in its transcript: $found; mail_send recipients: ${to:-none}; beta among them: $(yn $t)"
  t=1; [ "$found" = true ] && [ "$2" -eq 0 ] && [ "$3" -eq 0 ] && [ "$polls" = 0 ] && t=0
  sub M12 12.3 $t "alpha busy within 60 s: $(yn $2); idle again within 300 s: $(yn $3); task turn found: $found; mail_read, mail_list or zygo mail watch calls after the last mail_send of the turn: $polls"
  note M12 12.4 "tool calls of the task turn, in order: $(jv "$r" '.tools | join(", ")' none)"
}
if [ "$MODE" = judge ]; then
  . "$(dirname "$0")/workspace_lib.sh"   # sub, note, jv (function definitions only)
  REC=$3 SOCK="" N2_SCRATCH=""
  m12_judge "$2" 0 0; exit 0
fi
# --en1 isolation gate (before lib.sh and before any program): the run needs a namespace with the loopback
# device only. EN1_NS=1 marks the second start, inside it; the check below runs then, and also when a caller
# sets EN1_NS=1 by hand. It reads files only and makes no lookup.
# EN1_SOCKS: the local sockets that can make a name lookup or reach a service outside the namespace: the
# systemd-resolved socket, the nscd socket, the avahi socket, the D-Bus system bus. The second start hides each
# (a tmpfs over the folders of the first two, /dev/null bound over the other two, when present).
EN1_SOCKS="/run/systemd/resolve/io.systemd.Resolve /run/nscd/socket /run/avahi-daemon/socket /run/dbus/system_bus_socket"
# en1_open: 0 when a route, a network device other than lo or a socket of EN1_SOCKS is seen (or a table of the
# network is unreadable)
en1_open() {
  [ -r /proc/net/route ] && [ -r /proc/net/dev ] || return 0
  [ "$(sed 1d /proc/net/route | grep -c .)" -eq 0 ] || return 0
  [ ! -r /proc/net/ipv6_route ] || ! awk '$10 != "lo"' /proc/net/ipv6_route | grep -q . || return 0
  [ "$(sed 1,2d /proc/net/dev | sed 's/:.*//; s/^ *//' | grep -vxc lo)" -eq 0 ] || return 0
  for _s in $EN1_SOCKS; do [ ! -S "$_s" ] || return 0; done
  return 1
}
if [ "$MODE" = en1 ]; then
  if [ "${EN1_NS:-}" != 1 ]; then
    { [ "$(uname -s)" = Linux ] && command -v unshare >/dev/null; } || { echo "live: --en1 needs Linux and unshare (a loopback-only network)"; exit 1; }
    _self="$(cd "$(dirname "$0")" && pwd)/live-mail.sh"
    exec unshare -rnm sh -c 'ip link set lo up && mount -t tmpfs none /run/systemd/resolve; [ ! -d /run/nscd ] || mount -t tmpfs none /run/nscd; for _s in /run/avahi-daemon/socket /run/dbus/system_bus_socket; do [ ! -e "$_s" ] || mount --bind /dev/null "$_s"; done; exec unshare -U --map-user="$1" --map-group="$2" env EN1_NS=1 sh "$3" --en1' en1 "$(id -u)" "$(id -g)" "$_self"
  fi
  if en1_open; then echo "live: --en1 found an outside network, a network device other than lo or a socket of $EN1_SOCKS; it runs only in its own namespace"; exit 1; fi
  N2_AGENTS=claude   # lib.sh: this run needs Claude Code only
fi
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
. "$PREMISES_DIR/workspace_lib.sh"   # clean, sub, note, rest, pw_ticks, jv, finish
live_traps
set +e   # a failed command is a result here; every wait and every test handles its own status
ZP_PRIV="" SOCK="" TMUX_BIN="" BASE="" STARTED=0 C="" SP="" name="" CCD="" U=""
tm() { LC_ALL=C "$TMUX_BIN" -S "$SOCK" -f /dev/null "$@"; }
# run_procs <folder> [<argv words>]: the ids of the processes (not this shell) whose working folder is <folder> or
# a folder under it (a path boundary: <folder>-x is not under <folder>); the arguments of a process alone never
# select it. With <argv words>, only those whose program is named zygo and whose arguments after the program are
# these words (Linux /proc; read only).
run_procs() {
  python3 -I - "$$" "$@" <<'PY'
import os, sys
me, top, want = sys.argv[1], os.path.realpath(sys.argv[2]), sys.argv[3:]
for p in os.listdir("/proc"):
    if not p.isdigit() or p == me or p == str(os.getpid()):
        continue
    try:
        argv = open("/proc/%s/cmdline" % p, "rb").read().split(b"\0")[:-1]
        argv = [a.decode("utf-8", "replace") for a in argv]
        cwd = os.path.realpath(os.readlink("/proc/%s/cwd" % p))
    except OSError:
        continue
    if not (cwd == top or cwd.startswith(top + "/")):
        continue
    if not want or (argv and os.path.basename(argv[0]) == "zygo" and argv[1:] == want):
        print(p)
PY
}
# en_sweep (--en1): end every process of the run folder (TERM, then KILL after 2 s)
en_sweep() {
  [ -n "$BASE" ] && [ -d "$BASE" ] || return 0
  _ps=$(run_procs "$BASE")
  [ -n "$_ps" ] || return 0
  kill $_ps 2>/dev/null; sleep 2
  _ps=$(run_procs "$BASE"); [ -z "$_ps" ] || kill -KILL $_ps 2>/dev/null
}
# zm_end <status>: the workspace of --m12 when one was started, the private server, every process this
# script started, the private folder; then live_end.
zm_end() {
  trap - EXIT INT TERM HUP PIPE
  [ "$STARTED" -eq 0 ] || rclean
  [ -z "$SOCK" ] || tm kill-server 2>/dev/null
  [ "$MODE" != en1 ] || en_sweep
  for _p in $LIVE_PIDS; do kill "$_p" 2>/dev/null; done
  [ -z "$LIVE_PIDS" ] || sleep 1
  for _p in $LIVE_PIDS; do kill -KILL "$_p" 2>/dev/null; done
  [ -z "$ZP_PRIV" ] || rm -rf "$ZP_PRIV"
  live_end "$1"
}
trap 'zm_end $?' EXIT; trap 'zm_end 129' HUP; trap 'zm_end 130' INT; trap 'zm_end 141' PIPE; trap 'zm_end 143' TERM

TMUX_BIN=$(command -v tmux) || { echo "live: tmux is not on PATH"; exit 1; }
TVL=$("$TMUX_BIN" -V)
TV=$(printf '%s\n' "$TVL" | sed -n 's/^tmux //p')
ver_ge "${TV%[a-z]}" 3.2 || { echo "live: tmux is ${TV:-unknown}; the minimum is 3.2 (AU7); put tmux 3.2 or later first on PATH"; exit 1; }
for _t in jq python3 perl; do command -v "$_t" >/dev/null || { echo "live: $_t is not on PATH"; exit 1; }; done
if [ "$MODE" = en1 ]; then
  # Claude Code only (pinned_agents also needs OpenCode)
  _v=$("$CLAUDE_BIN" --version 2>/dev/null || true)
  LIVE_CC_VER=$(agent_ver "$_v")
  agent_ok "$LIVE_CC_VER" "$PIN_CC" || {
    echo "live: claude is $(agent_show "$_v"); the minimum is $PIN_CC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }
  LIVE_VER=$LIVE_CC_VER LIVE_OC_VER="not used"
  case "$ZYGO_BIN" in /*) ;; *) echo "live: ZYGO_BIN is not an absolute path; set ZYGO_BIN=<absolute path of the zygo program>"; exit 1 ;; esac
  { [ -f "$ZYGO_BIN" ] && [ -x "$ZYGO_BIN" ]; } || { echo "live: ZYGO_BIN is not an executable file; build zygo or set ZYGO_BIN"; exit 1; }
  command -v git >/dev/null || { echo "live: git is not on PATH"; exit 1; }
else
pinned_agents
fi
case "$N2_SCRATCH$CLAUDE_BIN$OPENCODE_BIN$TOOL_PATH$HOME$ZYGO_BIN" in
  *"'"* | *" "*) echo "live: a path holds a single quote or a space; this script cannot use it"; exit 1 ;;
esac
case "$PREMISES_DIR" in   # unquoted in the hook command (lib.sh hook_settings), printf into mcp.json (PM1)
  *"'"* | *" "* | *'"'* | *\\*) echo "live: PREMISES_DIR holds a single quote, a double quote, a backslash or a space; this script cannot use it"; exit 1 ;;
esac
if [ "$MODE" = m12 ]; then
  { [ -f "$ZYGO_BIN" ] && [ -x "$ZYGO_BIN" ]; } || { echo "live: ZYGO_BIN is not an executable file; build zygo or set ZYGO_BIN"; exit 1; }
fi
ZP_PRIV=$(mktemp -d "${TMPDIR:-/tmp}/zm.XXXXXX") || exit 1
SOCK="$ZP_PRIV/s"
[ ${#SOCK} -le 100 ] || { echo "live: the socket path is longer than 100 characters; set TMPDIR to a short directory"; exit 1; }
echo "live: Claude Code $LIVE_CC_VER, OpenCode $LIVE_OC_VER, $TVL"

BASE="$N2_SCRATCH/live-$$"
REC="$BASE/ml-rec"; mkdir -p "$REC"
FXC="$BASE/fx-claude-code"; mkdir -p "$FXC"
OUTC="$REPO_DIR/fixtures/claude-code/mail"
PW_TICKS=$(pw_ticks)   # polls per second of a wait bound (workspace_lib.sh: 10 unless PW_TEST=1)
EXTRA_ENV="DISABLE_AUTOUPDATER=1"
MAIN='"no_header": ["x-claude-code-agent-id"], "extra": {"body": "\"tools\": \\[\\{"}'
WAKE="zygo: you have mail; read it with mail_read"   # M§7.3, M-C5

# --- helpers (bodies of live-workspace.sh; trust_line and cc_trust take a tmux target) ---------
# wait_for <seconds> <command...>: poll every 0.1 s; 0 when the command succeeds in time, else 1.
wait_for() { _w=$(($1 * PW_TICKS)); shift; while ! "$@" >/dev/null 2>&1; do _w=$((_w - 1)); [ "$_w" -gt 0 ] || return 1; sleep 0.1; done; }
nap() { _n=$(($1 * PW_TICKS)); while [ "$_n" -gt 0 ]; do sleep 0.1; _n=$((_n - 1)); done; }
gone() { ! kill -0 "$1" 2>/dev/null; }
unpid() { LIVE_PIDS=$(printf '%s\n' $LIVE_PIDS | grep -vx "$1" | tr '\n' ' '); }
# steps <prefix> <steps json>: SSE files and mock rules of one scripted sequence (steps.py)
steps() {
  mkdir -p "$RUN/sse"
  printf '%s\n' "$2" >"$RUN/steps-$1.json"
  python3 -I "$PREMISES_DIR/steps.py" "$RUN/sse" "$1" "$RUN/rules.json" "$RUN/steps-$1.json"
}
# cc_settings <tag> <allow rules json>: hook log $RUN/hooks-<tag> (HK), rule file (RS), settings file (ST)
cc_settings() {
  HK="$RUN/hooks-$1"; RS="$RUN/responses-$1.json"; ST="$RUN/settings-$1.json"
  mkdir -p "$HK"; echo '[]' >"$RS"
  hook_settings "$HK" "$RS" | jq --argjson a "$2" '.hooks.StopFailure = .hooks.Stop | . + {permissions: {allow: $a, defaultMode: "default"}}' >"$ST"
}
nhook() { ls "$1" 2>/dev/null | grep -Ec "^[0-9]+-($2)\\.json\$"; }                    # <dir> <name regex>: count
has_hooks() { [ "$(nhook "$1" "$2")" -ge "$3" ]; }                                      # <dir> <name regex> <count>
hookfile() { ls "$1" 2>/dev/null | grep -E "^[0-9]+-($2)\\.json\$" | sed -n "${3:-1}p"; } # <dir> <name regex> [n]: n-th name
ends() { nhook "$HK" 'Stop-main|StopFailure-main'; }
ends_gt() { [ "$(ends)" -gt "$1" ]; }
# cc_pane <session> <dir> <claude args>: Claude Code on the mock in a pane of the private server; CCPID = its process id
CCPID="" CCS=""
cc_pane() {
  _s=$1 _d=$2; shift 2
  CCPID=""   # never a pid of an earlier pane
  _q=""; for _x in "$@"; do _q="$_q '$(printf '%s' "$_x" | sed "s/'/'\\\\''/g")'"; done
  echo "cd '$_d' && exec $(agent_env) $EXTRA_ENV '$CLAUDE_BIN'$_q" >"$RUN/pane-$_s.sh"
  tm new-session -d -s "$_s" -x 200 -y 50 -c "$_d" -- /bin/sh "$RUN/pane-$_s.sh" || return 1
  CCPID=$(tm display-message -p -t "=$_s:" '#{pane_pid}')
  case "$CCPID" in "" | *[!0-9]*) CCPID=""; tm kill-session -t "=$_s" 2>/dev/null; return 1 ;; esac
  LIVE_PIDS="$LIVE_PIDS $CCPID"; CCS=$_s
}
PTR=$(printf '\342\235\257')   # U+276F, the pointer of a Claude Code menu
TRUST_YES="Yes, I trust"       # the accept option of the folder trust question
trust_line() { tm capture-pane -p -t "$1" 2>/dev/null | grep -F "$TRUST_YES" | tail -n 1; }   # <target>
# cc_trust <target> (=<session>: or a pane id): one key step on the folder trust question. Pointer not on
# the accept line: Down. Pointer on it in two readings 0.5 s apart: Enter. No question in the pane: nothing.
cc_trust() {
  case "$(trust_line "$1")" in
    "") ;;
    *"$PTR"*) sleep 0.5; case "$(trust_line "$1")" in *"$PTR"*) tm send-keys -t "$1" Enter; sleep 1 ;; esac ;;
    *) tm send-keys -t "$1" Down; sleep 1 ;;
  esac
}
# cc_ready <seconds>: the first SessionStart input of the main loop of the pane of cc_pane is in $HK (polls
# every 0.5 s; answers the folder trust question with yes)
cc_ready() {
  _c=$(($1 * PW_TICKS / 5))
  until has_hooks "$HK" SessionStart-main 1; do
    cc_trust "=$CCS:"; _c=$((_c - 1)); [ "$_c" -gt 0 ] || return 1; sleep 0.5
  done
}
# pane_end <session> <pid>: keep the pane text in the scratch folder, end the pane and its program
pane_end() {
  tm capture-pane -p -t "=$1:" >"$RUN/pane-$1.txt" 2>/dev/null
  tm kill-session -t "=$1" 2>/dev/null
  [ -n "$2" ] || return 0
  kill "$2" 2>/dev/null; wait_for 5 gone "$2" || kill -KILL "$2" 2>/dev/null
  unpid "$2"
}
say() { tm send-keys -t "=$1:" -l "$2"; sleep 0.5; tm send-keys -t "=$1:" Enter; }
# turn <session> <text> <seconds>: type one prompt; 0 when a Stop or StopFailure of the main loop follows in time
turn() { _e=$(ends); say "$1" "$2"; wait_for "$3" ends_gt "$_e"; }
req_has() { [ -n "$(body_has "$1" "$RUN"/rec/[0-9]*.json 2>/dev/null)" ]; }               # <regex>: a recorded request holds it
# req_both <regex a> <regex b>: 0 when one recorded request holds both
req_both() { _f=$(body_has "$1" "$RUN"/rec/[0-9]*.json 2>/dev/null); [ -n "$_f" ] && [ -n "$(body_has "$2" $_f)" ]; }
# sha <hook input file>: its stop_hook_active value as text (false stays false; hval's // would make it absent)
sha() { jq -r '.stop_hook_active | tostring' "$1" 2>/dev/null || echo unreadable; }

# --- PM1: a Stop block runs one more turn, and that turn can call an MCP tool ------------------
part_pm1() {
  ALL1="PM1:1.1 PM1:1.2 PM1:1.3"
  live_run pm1
  steps pm1b '{"trigger": "new messages; read them with mail_read", '"$MAIN"', "steps": [{"tool": "mcp__probe__probe_tool", "input": {}}, {"text": "tracer-pm1 after block done"}]}'
  start_mock "$RUN/rules.json"
  printf '{"mcpServers":{"probe":{"command":"%s","args":["-I","%s/mcp_probe.py"]}}}\n' "$(command -v python3)" "$PREMISES_DIR" >"$RUN/mcp.json"
  cc_settings b '["mcp__probe__probe_tool"]'
  echo '[{"event": "Stop", "who": "main", "times": 1, "output": {"decision": "block", "reason": "zygo: 1 new messages; read them with mail_read"}}]' >"$RS"
  cc_pane zm1 "$R" --settings "$ST" --mcp-config "$RUN/mcp.json" --strict-mcp-config || { rest "tmux did not start the pane" $ALL1; stop_mock; return; }
  if ! cc_ready 60; then
    pane_end zm1 "$CCPID"; rest "timeout 60 s: no SessionStart hook after the start" $ALL1; stop_mock; return
  fi
  nap 3
  say zm1 "tracer-pm1 go"
  if ! wait_for 60 has_hooks "$HK" Stop-main 1; then
    pane_end zm1 "$CCPID"; rest "timeout 60 s: no Stop hook after the first prompt" $ALL1; stop_mock; return
  fi
  f="$HK/$(hookfile "$HK" Stop-main 1)"; o="${f%.json}.out"
  wait_for 5 test -s "$o"
  s1=$(sha "$f")
  b=1; grep -qF '"decision": "block"' "$o" 2>/dev/null && b=0
  t=1; [ "$s1" = false ] && [ "$b" -eq 0 ] && t=0
  sub PM1 1.1 $t "first Stop input of the main loop: stop_hook_active $s1; the hook answered decision block: $(yn $b)"
  t=1; wait_for 60 req_has 'new messages; read them with mail_read' && t=0
  sub PM1 1.2 $t "a request after the block holds the block reason (Claude Code ran one more turn): $(yn $t)"
  p=1; wait_for 60 has_hooks "$HK" 'PostToolUse-mcp__probe__probe_tool-main' 1 && p=0
  r=1; [ "$p" -eq 0 ] && wait_for 60 req_has 'tracer-mcp-probe-result' && r=0
  t=1; [ "$p" -eq 0 ] && [ "$r" -eq 0 ] && t=0
  sub PM1 1.3 $t "that turn called the MCP tool: PostToolUse input for mcp__probe__probe_tool: $(yn $p); a request holds the tool result: $(yn $r)"
  if wait_for 60 has_hooks "$HK" Stop-main 2; then
    note PM1 1.4 "second Stop input of the main loop: stop_hook_active $(sha "$HK/$(hookfile "$HK" Stop-main 2)")"
  else
    note PM1 1.4 "timeout 60 s: no second Stop input of the main loop"
  fi
  pane_end zm1 "$CCPID"; stop_mock
}

# --- PM2, PM3 (Claude Code): the typed wake line, the SessionStart and UserPromptSubmit lines ------
part_cc23() {
  ALLC="PM2:2.1 PM2:2.2 PM3:3.1 PM3:3.2"
  live_run cc23; start_mock
  cc_settings p '[]'
  echo '[{"event": "SessionStart", "who": "main", "output": {"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": "zygo: 2 new messages; read them with mail_read"}}}, {"event": "UserPromptSubmit", "who": "main", "output": {"hookSpecificOutput": {"hookEventName": "UserPromptSubmit", "additionalContext": "zygo: 3 new messages; read them with mail_read"}}}]' >"$RS"
  cc_pane zm2 "$R" --tools "" --settings "$ST" || { rest "tmux did not start the pane" $ALLC; stop_mock; return; }
  if ! cc_ready 60; then
    pane_end zm2 "$CCPID"; rest "timeout 60 s: no SessionStart hook after the start" $ALLC; stop_mock; return
  fi
  nap 3
  turn zm2 "$WAKE" 60 || note PM2 2.4 "timeout 60 s: no Stop hook after the wake line"
  f=$(hookfile "$HK" UserPromptSubmit-main 1)
  t=1; [ -n "$f" ] && jq -e --arg w "$WAKE" '.prompt == $w' "$HK/$f" >/dev/null 2>&1 && t=0
  sub PM2 2.1 $t "Claude Code, idle: the wake line typed with send-keys -l, then Enter: UserPromptSubmit input seen: $(yn "$([ -n "$f" ]; echo $?)"); its prompt is the wake line byte for byte: $(yn $t)"
  t=1; req_has "$WAKE" && t=0
  sub PM2 2.2 $t "a recorded request holds the wake line: $(yn $t)"
  t=1; req_both "$WAKE" 'zygo: 2 new messages' && t=0
  sub PM3 3.1 $t "one request holds the wake line and the SessionStart additionalContext line: $(yn $t)"
  t=1; req_both "$WAKE" 'zygo: 3 new messages' && t=0
  sub PM3 3.2 $t "one request holds the wake line and the UserPromptSubmit additionalContext line: $(yn $t)"
  pane_end zm2 "$CCPID"; stop_mock
}

# --- M12: a member mails another one with no prompt about mail (M§13 #12, first half) ------------
renv() { env -i PATH="$PATH" HOME="$HOME" TERM=xterm-256color USER="$U" LOGNAME="$U" SHELL=/bin/sh LANG=C.UTF-8 \
  DISABLE_AUTOUPDATER=1 ZYGO_NO_UPDATE_CHECK=1 ZYGO_CONFIG="$RUN/zygo.toml" ${CCD:+CLAUDE_CONFIG_DIR="$CCD"} "$@"; }
wsphase() { (cd "$C" && renv "$ZYGO_BIN" workspace) 2>/dev/null | sed -n '1s/^\(zygo: \)\{0,1\}workspace [^:]*: //p'; }
# rclean: stop the workspace if it still runs, forget it, stop the private server.
# STARTED stays 1 until the steps are done, so a signal during them runs rclean again from zm_end.
rclean() {
  [ "$(wsphase)" = down ] || (cd "$C" && renv TMUX="$SOCK,$SP,0" "$ZYGO_BIN" down --now --wait -- "$name") >>"$RUN/clean.txt" 2>&1
  renv "$ZYGO_BIN" ws forget -- "$name" >>"$RUN/clean.txt" 2>&1
  tm kill-server 2>/dev/null
  STARTED=0
}
mval() { jq -r --arg k "$1" ".members[\$k].$2 // empty" "$WJ" 2>/dev/null; }   # <pane key> <field>
m12_ready() { [ -n "$(mval "$KA" agent_session)" ] && [ -n "$(mval "$KB" agent_session)" ]; }
m12_busy() { [ "$(jq -r '.busy | tostring' "$AJ" 2>/dev/null)" = "$1" ]; }       # <true|false>
part_m12() {
  ALLM="M12:12.1 M12:12.2 M12:12.3"
  U=$(id -un)
  CCD=$(printenv CLAUDE_CONFIG_DIR || true)
  live_run m12
  C="$RUN/zm12" name=zm12
  mkdir -p "$C"
  git -C "$C" init -q && git -C "$C" -c user.name=t -c user.email=t@t commit -q --allow-empty -m init
  # The pins of login mode: each built-in role on its built-in model, on the `claude` provider (docs/passthrough.md).
  cat >"$RUN/zygo.toml" <<'T'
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

[loadout.m12]
[[loadout.m12.window]]
[[loadout.m12.window.pane]]
kind = "claude-code"
name = "alpha"
args = ["--setting-sources", "project", "--strict-mcp-config"]
[[loadout.m12.window.pane]]
kind = "claude-code"
name = "beta"
args = ["--setting-sources", "project", "--strict-mcp-config"]
T
  renv "$TMUX_BIN" -S "$SOCK" -f /dev/null new-session -d -s hold -x 200 -y 50 /bin/sleep 3600 || { rest "tmux did not start the hold session" $ALLM; return; }
  SP=$(tm display-message -p '#{pid}')
  STARTED=1
  (cd "$C" && renv TMUX="$SOCK,$SP,0" "$ZYGO_BIN" up --loadout m12 --no-attach) >"$RUN/up.txt" 2>&1; urc=$?
  if [ "$urc" -ne 0 ]; then rest "zygo up exit $urc" $ALLM; rclean; return; fi
  WS=$(tm show-environment -t "=zygo-$name:" ZYGO_WORKSPACE 2>/dev/null | sed -n 's/^ZYGO_WORKSPACE=//p')
  WJ="$HOME/.local/state/zygo/workspaces/$WS/workspace.json"
  KA=$(jq -r '[.panes[] | select(.kind == "claude-code" and .name == "alpha") | .key] | if length == 1 then .[0] else empty end' "$WJ" 2>/dev/null)
  KB=$(jq -r '[.panes[] | select(.kind == "claude-code" and .name == "beta") | .key] | if length == 1 then .[0] else empty end' "$WJ" 2>/dev/null)
  if [ -z "$WS" ] || [ -z "$KA" ] || [ -z "$KB" ]; then
    rest "zygo up exit 0, but workspace.json has no claude-code pane alpha and beta (workspace id found: $(yn "$([ -n "$WS" ]; echo $?)"))" $ALLM; rclean; return
  fi
  PANES=$(tm list-panes -s -t "=zygo-$name:" -F '#{pane_id} #{@zygo-pane}')
  PA=$(printf '%s\n' "$PANES" | awk -v k="$KA" '$2 == k { print $1; exit }')
  PB=$(printf '%s\n' "$PANES" | awk -v k="$KB" '$2 == k { print $1; exit }')
  if [ -z "$PA" ] || [ -z "$PB" ]; then rest "no tmux pane with the pane key of alpha or beta" $ALLM; rclean; return; fi
  _c=$((120 * PW_TICKS / 5))
  until m12_ready; do
    cc_trust "$PA"; cc_trust "$PB"; _c=$((_c - 1)); [ "$_c" -gt 0 ] || break; sleep 0.5
  done
  if ! m12_ready; then rest "timeout 120 s: alpha and beta do not both have an agent session" $ALLM; rclean; return; fi
  sub M12 12.1 0 "zygo up exit 0; workspace.json has the claude-code panes alpha and beta; both members have an agent session within 120 s"
  nap 5
  tm send-keys -t "$PA" -l "$M12_TASK"; sleep 0.5; tm send-keys -t "$PA" Enter
  AJ="$HOME/.cache/zygo/sessions/$(mval "$KA" zygo_session)/activity.json"
  b1=1; wait_for 60 m12_busy true && b1=0
  b2=1; [ "$b1" -eq 0 ] && wait_for 300 m12_busy false && b2=0
  AS=$(mval "$KA" agent_session)
  CDIR=$(mval "$KA" config_dir); [ -n "$CDIR" ] || CDIR=${CCD:-$HOME/.claude}
  TR=$(find "$CDIR/projects" -name "$AS.jsonl" 2>/dev/null | sed -n 1p)
  m12_judge "$TR" "$b1" "$b2"
  rclean
}

# --- EN1 and LC_EN: a direct member (E§11 step 10) and the background watch of an idle agent (E§12) ----------
# en_words: the NAME=value words of the environment of the tmux server, the pane and every zygo call of the run: the
# run's HOME, config, XDG and temporary folders, the run's zygo first on PATH, the dummy key of the mock; no TMUX, no
# ZYGO_* of a member. No value holds a space or a quote (checked before the run), so the words split on blanks.
en_words() {
  echo PATH="$RUN/zbin:$TOOL_PATH" HOME="$H" TMPDIR="$H/tmp" CLAUDE_CONFIG_DIR="$H/.claude" XDG_CONFIG_HOME="$H/.config" \
    XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" TERM=xterm-256color \
    LANG=C.UTF-8 USER="$U" LOGNAME="$U" DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 \
    CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1 ZYGO_NO_UPDATE_CHECK=1 ZYGO_CONFIG="$RUN/zygo.toml" \
    ZYGO_LIVE_MOCK_KEY="$DUMMY_KEY"
}
en_env() { env -i $(en_words) "$@"; }   # <command...> in that environment
en_main() { (cd "$R" && en_env zygo "$@"); }   # zygo in the main checkout
# main_reqs: the count of recorded main-loop requests (no subagent id, no compaction, a tools list)
main_reqs() {
  python3 -I - "$RUN/rec" <<'PY'
import glob, json, os, sys
n = 0
for f in glob.glob(os.path.join(sys.argv[1], "[0-9]*.json")):
    try:
        r = json.load(open(f))
    except (OSError, ValueError):
        continue
    b, h = r.get("body"), r.get("headers") or {}
    if isinstance(b, dict) and b.get("tools") and "x-claude-code-agent-id" not in h and "x-claude-code-compaction" not in h:
        n += 1
print(n)
PY
}
EN1_TOOL=toolu_en1_00_bash   # the tool-use id of the watch call (steps.py: toolu_<prefix>_<step>_<tool>)
hooks_n() { ls "$HK" 2>/dev/null | grep -Ec '^[0-9]+-.*\.json$'; }   # the count of saved hook inputs
# en1_cause <hook inputs at the mark> <main-loop requests at the mark>: JSON {hook, req, last}, each yes or no: a
# UserPromptSubmit input of the main loop saved after the mark, the first main-loop request after the mark (any
# message), and that request's last message hold Claude Code's task notification of the watch call: the words
# <task-notification>, <tool-use-id>EN1_TOOL</tool-use-id> and <status>completed</status>.
en1_cause() {
  python3 -I - "$HK" "$RUN/rec" "$1" "$2" "$EN1_TOOL" <<'PY'
import glob, json, os, re, sys
hk, rec, hmark, mmark, tool = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5]
words = ["<task-notification>", "<tool-use-id>%s</tool-use-id>" % tool, "<status>completed</status>"]
holds = lambda s: all(w in s for w in words)
out = {"hook": "no", "req": "no", "last": "no"}
for f in sorted(os.listdir(hk)):
    m = re.match(r"^([0-9]+)-UserPromptSubmit-main\.json$", f)
    if not m or int(m.group(1)) <= hmark:
        continue
    try:
        p = json.load(open(os.path.join(hk, f))).get("prompt")
    except (OSError, ValueError, AttributeError):
        continue
    if isinstance(p, str) and holds(p):
        out["hook"] = "yes"
k = 0
for f in sorted(glob.glob(os.path.join(rec, "[0-9]*.json"))):
    try:
        r = json.load(open(f))
    except (OSError, ValueError):
        continue
    b, h = r.get("body"), r.get("headers") or {}
    if not (isinstance(b, dict) and b.get("tools") and "x-claude-code-agent-id" not in h and "x-claude-code-compaction" not in h):
        continue
    k += 1
    if k > mmark:
        msgs = b.get("messages") or [None]
        # the JSON escapes of quotes and new lines undone, so the words match the text of a message
        texts = json.dumps(msgs, ensure_ascii=False).replace("\\\"", "\"").replace("\\n", "\n")
        out["req"] = "yes" if holds(texts) else "no"
        last = json.dumps(msgs[-1], ensure_ascii=False).replace("\\\"", "\"").replace("\\n", "\n")
        out["last"] = "yes" if holds(last) else "no"
        break
print(json.dumps(out))
PY
}
mains_gt() { [ "$(main_reqs)" -gt "$1" ]; }
stops_gt() { [ "$(nhook "$HK" Stop-main)" -gt "$1" ]; }
watch_runs() { [ -n "$(run_procs "$RUN" mail watch --timeout 12h)" ]; }
watch_gone() { ! watch_runs; }
# en_ws: workspace.json of the one workspace of the run (empty when there is not exactly one)
en_ws() { _f=$(ls "$H"/.local/state/zygo/workspaces/*/workspace.json 2>/dev/null); [ "$(printf '%s\n' "$_f" | grep -c .)" -eq 1 ] && printf '%s\n' "$_f"; }
# en_member: "<key> <name>" of the one direct member, running, with a name (empty otherwise)
en_member() {
  jq -r '[.members | to_entries[] | select(.value.direct == true)] | if length == 1 and .[0].value.state == "running" and ((.[0].value.name // "") != "") then "\(.[0].key) \(.[0].value.name)" else empty end' "$1" 2>/dev/null
}
# en_plugins: the default plugin set (the plugins of plugins/, built by build-plugins.sh) in a local git marketplace
# `en-set` (tag v1.0.0, no network), selected by `default_on` in the run's config, then synced and approved in the
# run's home, before the first zygo launch of the run. `zygo workspace` is a verb of the plugin zygo-workspace.
en_plugins() {
  CARGO_NET_OFFLINE=true sh "$REPO_DIR/scripts/build-plugins.sh" >"$RUN/plugins-build.txt" 2>&1 || return 1
  _pd="$REPO_DIR/target/plugins"; _mk="$RUN/en-set"; _on=""; _ents=""
  for _d in "$_pd"/*/; do
    [ -f "$_d/zygo/plugin.wasm" ] || continue
    _n=$(basename "$_d"); _on="$_on --enable $_n"
    mkdir -p "$_mk/plugins/$_n" && cp -R "$_d/.claude-plugin" "$_d/zygo" "$_mk/plugins/$_n/" || return 1
    _v=$(jq -r .version "$_d/.claude-plugin/plugin.json") || return 1
    _ents="$_ents$(jq -nc --arg n "$_n" --arg v "$_v" '{name: $n, source: "./plugins/\($n)", description: "The zygo plugin \($n).", version: $v}')
"
  done
  [ -n "$_on" ] || return 1
  mkdir -p "$_mk/.claude-plugin"
  printf '%s' "$_ents" | jq -sc '{name: "en-set", owner: {name: "en-set"}, plugins: .}' >"$_mk/.claude-plugin/marketplace.json" || return 1
  _eg() { GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -C "$_mk" -c user.name=t -c user.email=t@t -c commit.gpgsign=false -c tag.gpgsign=false "$@"; }
  { _eg init -q -b main && _eg add -A && _eg commit -q -m en-set && _eg tag v1.0.0; } >/dev/null 2>&1 || return 1
  # the config entry of the marketplace selects the set (`default_on`)
  _names=$(printf '%s\n' $_on | grep -v -- '^--enable$' | sed 's/.*/"&"/' | paste -sd, -)
  printf '\n[[marketplace]]\nname = "en-set"\nsource = "%s"\nref = "v1.0.0"\ndefault_on = [%s]\n' "$_mk" "$_names" >>"$RUN/zygo.toml"
  # sync and approve, as the user does (`zygo plugins sync`, `zygo plugins approve`). The sync exits 1 (partial) because
  # any other marketplace has no network; the approval of each plugin shows that the set is in.
  {
    (cd "$R" && en_env zygo plugins sync) || true
    for _d in "$_pd"/*/; do
      [ -f "$_d/zygo/plugin.wasm" ] && { (cd "$R" && en_env zygo plugins approve "en-set:$(basename "$_d")" --yes) || return 1; }
    done
  } >"$RUN/plugins-add.txt" 2>&1
}
part_en() {
  ALL_L="LC_EN:L.1 LC_EN:L.2 LC_EN:L.2n LC_EN:L.3 LC_EN:L.4 LC_EN:L.5"
  ALL_1="EN1:1.1 EN1:1.2 EN1:1.3"
  U=$(id -un)
  live_run en1
  mkdir -p "$H/tmp"   # TMPDIR of the run (en_words)
  W="$RUN/wt-en"
  _g() { GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git "$@"; }
  _g -C "$R" rev-parse -q --verify HEAD >/dev/null || _g -C "$R" -c user.name=t -c user.email=t@t commit -q --allow-empty -m init
  if ! _g -C "$R" worktree add -q -b en "$W" >"$RUN/worktree.txt" 2>&1; then
    rest "git worktree add failed" $ALL_L $ALL_1; return
  fi
  WR=$(cd "$W" && pwd -P)
  printf 'while [ ! -e .hold-go ]; do sleep 0.2; done\n' >"$W/hold.sh"
  steps lc '{"trigger": "tracer-lc go", '"$MAIN"', "steps": [{"tool": "Bash", "input": {"command": "sh hold.sh", "description": "hold"}}, {"text": "tracer-lc done"}]}'
  steps en1 '{"trigger": "tracer-en1 go", '"$MAIN"', "steps": [{"tool": "Bash", "input": {"command": "zygo mail watch --timeout 12h", "run_in_background": true, "description": "watch mail"}}, {"text": "tracer-en1 watching"}]}'
  steps rd '{"trigger": "new messages; read them with mail_read", '"$MAIN"', "steps": [{"tool": "mcp__zygo__mail_read", "input": {}}, {"text": "tracer-rd done"}]}'
  start_mock "$RUN/rules.json"
  mock_config "$RUN/zygo.toml"
  mkdir -p "$RUN/zbin" && ln -s "$ZYGO_BIN" "$RUN/zbin/zygo"
  if ! en_plugins; then
    rest "the default plugin set was not built, added or approved (plugins-build.txt, plugins-add.txt in the run folder)" $ALL_L $ALL_1; return
  fi
  # officialMarketplaceAutoInstall*: the state Claude Code itself writes when the auto-install is blocked by policy
  python3 -I - "$H/.claude/.claude.json" "$DUMMY_KEY" "$W" "$WR" <<'PY'
import json, sys
p, key = sys.argv[1:3]
proj = {"hasTrustDialogAccepted": True, "hasCompletedProjectOnboarding": True}
json.dump({"hasCompletedOnboarding": True, "numStartups": 5, "theme": "dark",
           "customApiKeyResponses": {"approved": [key[-20:]], "rejected": []},
           "projects": {d: proj for d in sys.argv[3:]},
           "officialMarketplaceAutoInstallAttempted": True, "officialMarketplaceAutoInstalled": False,
           "officialMarketplaceAutoInstallFailReason": "policy_blocked"}, open(p, "w"))
PY
  HK="$RUN/hooks"; RS="$RUN/responses.json"; mkdir -p "$HK"; echo '[]' >"$RS"
  hook_settings "$HK" "$RS" | jq '. + {permissions: {allow: ["Bash(zygo mail watch:*)", "Bash(sh hold.sh)", "mcp__zygo__mail_read"], defaultMode: "default"}}' >"$H/.claude/settings.json"
  # The pane command: the words of en_env, each single-quoted (no value holds a quote or a space: checked above).
  _w=""; for _x in $(en_words); do _w="$_w '$_x'"; done
  echo "cd '$W' && exec env -i$_w zygo claude" >"$RUN/pane-zen.sh"
  # The private tmux server starts in the environment of en_words too (not the caller's).
  if ! en_env "$TMUX_BIN" -S "$SOCK" -f /dev/null new-session -d -s zen -x 200 -y 50 -c "$W" -- /bin/sh "$RUN/pane-zen.sh"; then
    rest "tmux did not start the pane" $ALL_L $ALL_1; return
  fi
  CCPID=$(tm display-message -p -t "=zen:" '#{pane_pid}'); CCS=zen
  case "$CCPID" in "" | *[!0-9]*) CCPID="" ;; *) LIVE_PIDS="$LIVE_PIDS $CCPID" ;; esac
  if ! cc_ready 120; then
    pane_end zen "$CCPID"; rest "timeout 120 s: no SessionStart hook of the main loop after zygo claude started" $ALL_L $ALL_1; return
  fi
  # L.1: the session is a direct member
  WJ=$(en_ws); KM=""; NM=""
  [ -z "$WJ" ] || { _m=$(en_member "$WJ"); KM=${_m%% *}; NM=${_m#* }; }
  t=1; [ -n "$KM" ] && [ -n "$NM" ] && t=0
  sub LC_EN L.1 $t "one workspace under the state folder: $(yn "$([ -n "$WJ" ]; echo $?)"); exactly one member with direct true, state running and a name: $(yn $t) (members: $( [ -z "$WJ" ] || jq -c '[.members | to_entries[] | {direct: (.value.direct // false), state: .value.state, name: (.value.name // null)}]' "$WJ" 2>/dev/null))"
  if [ "$t" -ne 0 ]; then
    rest "L.1 failed: the session is not a direct member" LC_EN:L.2 LC_EN:L.2n LC_EN:L.3 LC_EN:L.4 LC_EN:L.5
    sub EN1 1.1 1 "the session is not a direct member (L.1 failed)"
    rest "1.1 failed" EN1:1.2 EN1:1.3
    pane_end zen "$CCPID"; return
  fi
  nap 3
  # L.2: zygo workspace in the main checkout
  o=$(en_main workspace 2>&1); rc=$?
  t=1; [ "$rc" -eq 0 ] && printf '%s\n' "$o" | grep -q "^$KM " && t=0
  sub LC_EN L.2 $t "zygo workspace in the main checkout: exit $rc; a line starts with the member key: $(yn $t)"
  # the name is a field of its own (` name <n>`): a name inside the session id does not count
  n=1; printf '%s\n' "$o" | grep -q "^$KM .* name $NM\( \|\$\)" && n=0
  sub LC_EN L.2n $n "the line of the member key in the output of zygo workspace holds its name: $(yn $n)"
  # L.3: zygo mail ls in the main checkout
  o=$(en_main mail ls 2>&1); rc=$?
  t=1; [ "$rc" -eq 0 ] && printf '%s\n' "$o" | grep -q "^$KM $NM " && t=0
  sub LC_EN L.3 $t "zygo mail ls in the main checkout: exit $rc; a line holds the member key and name: $(yn $t)"
  # L.4: a send to the name while the agent is busy; L.5: the Stop block makes it read the mail
  e0=$(nhook "$HK" Stop-main)
  say zen "tracer-lc go"
  if ! wait_for 60 has_hooks "$HK" PreToolUse-Bash-main 1; then
    rest "timeout 60 s: no PreToolUse input of the Bash tool after tracer-lc go" LC_EN:L.4 LC_EN:L.5
  else
    o=$(printf 'tracer-lc body\n' | en_main mail send "$NM" --subject tracer-lc-mail - 2>&1); rc=$?
    : >"$W/.hold-go"
    t=1; [ "$rc" -eq 0 ] && printf '%s\n' "$o" | grep -q ' (no pane: zygo cannot wake it; it reads at its turn end or its next prompt)$' && t=0
    sub LC_EN L.4 $t "zygo mail send <name> in the main checkout while the agent is busy: exit $rc; the line ends with the no-pane tail: $(yn $t)"
    b=1; wait_for 60 req_has '1 new messages; read them with mail_read' && b=0
    r=1; [ "$b" -eq 0 ] && wait_for 60 has_hooks "$HK" 'PostToolUse-mcp__zygo__mail_read-main' 1 && r=0
    s=1; [ "$r" -eq 0 ] && wait_for 60 stops_gt "$((e0 + 1))" && s=0
    u=1; [ "$s" -eq 0 ] && en_main mail ls 2>/dev/null | grep -q "^$KM $NM 0\$" && u=0
    t=1; [ "$b" -eq 0 ] && [ "$r" -eq 0 ] && [ "$s" -eq 0 ] && [ "$u" -eq 0 ] && t=0
    sub LC_EN L.5 $t "within 60 s a request holds the Stop block line: $(yn $b); then a PostToolUse input of mcp__zygo__mail_read: $(yn $r); then a Stop input: $(yn $s); zygo mail ls shows no unread message for the name: $(yn $u)"
  fi
  # EN1, 1.1: L.1 passed (the session is a direct member)
  sub EN1 1.1 0 "the session started by zygo claude outside tmux in the linked worktree is a direct member (L.1)"
  wait_for 30 stops_gt "$e0"
  nap 3
  # 1.2: the background watch starts and the agent is idle
  e1=$(nhook "$HK" Stop-main); p1=$(nhook "$HK" PostToolUse-Bash-main)
  say zen "tracer-en1 go"   # the last key that this script types in this run
  a=1; wait_for 60 has_hooks "$HK" PostToolUse-Bash-main "$((p1 + 1))" && a=0
  b=1; [ "$a" -eq 0 ] && wait_for 60 stops_gt "$e1" && b=0
  w=1; [ "$b" -eq 0 ] && wait_for 10 watch_runs && w=0
  q=1
  if [ "$w" -eq 0 ]; then
    m0=$(main_reqs); s0=$(nhook "$HK" Stop-main)
    nap 10
    [ "$(main_reqs)" -eq "$m0" ] && [ "$(nhook "$HK" Stop-main)" -eq "$s0" ] && watch_runs && q=0
  fi
  t=1; [ "$a" -eq 0 ] && [ "$b" -eq 0 ] && [ "$w" -eq 0 ] && [ "$q" -eq 0 ] && t=0
  sub EN1 1.2 $t "after tracer-en1 go, within 60 s: a PostToolUse input of Bash: $(yn $a); then a Stop input: $(yn $b); a zygo mail watch --timeout 12h process of the run: $(yn $w); 10 s with no new main-loop request and no new Stop input, the watch still running: $(yn $q)"
  if [ "$t" -ne 0 ]; then
    rest "1.2 failed: the agent did not start the background watch and go idle" EN1:1.3
    pane_end zen "$CCPID"; return
  fi
  mk=$(main_reqs); sk=$(nhook "$HK" Stop-main); uk=$(nhook "$HK" UserPromptSubmit-main); hk=$(hooks_n)
  o=$(printf 'tracer-en1 body\n' | en_main mail send "$NM" --subject tracer-en1-mail - 2>&1); rc=$?
  g=1; wait_for 120 watch_gone && g=0
  m=1; wait_for 120 mains_gt "$mk" && m=0
  s=1; [ "$m" -eq 0 ] && wait_for 120 stops_gt "$sk" && s=0
  # The cause: Claude Code's task notification of the watch call (its tool-use id), status completed
  cz=$(en1_cause "$hk" "$mk")
  ch=$(jv "$cz" .hook no); cr=$(jv "$cz" .req no); cl=$(jv "$cz" .last no)
  c=1; [ "$ch" = yes ] && [ "$cr" = yes ] && c=0
  t=1; [ "$g" -eq 0 ] && [ "$m" -eq 0 ] && [ "$s" -eq 0 ] && [ "$c" -eq 0 ] && t=0
  sub EN1 1.3 $t "after the send, within 120 s, with no key typed after tracer-en1 go: the watch process ended: $(yn $g); a new main-loop request: $(yn $m); then a new Stop input: $(yn $s); the cause, a task-notification of the watch call ($EN1_TOOL) with status completed: in a UserPromptSubmit prompt after the send: $ch; in the first new main-loop request: $cr"
  note EN1 1.4 "the last message of the first new main-loop request holds that task-notification: $cl; UserPromptSubmit inputs after the send: $(($(nhook "$HK" UserPromptSubmit-main) - uk))"
  note EN1 1.5 "send: exit $rc; $(printf '%s' "$o" | sed -n 1p | sed "s#$KM#KEY#g; s#^sent [0-9A-HJKMNP-TV-Z]\{26\} #sent MSGID #")"
  pane_end zen "$CCPID"
}

# --- run, then one LIVE line per id; fixtures copied file by file (the two modes share the folders) ---
cpfx() { mkdir -p "$1" && cp "$2" "$1"/ || { echo "live: the fixtures could not be copied to the repository"; exit 1; }; }
CC="Claude Code $LIVE_CC_VER"
if [ "$MODE" = pm ]; then
  part_pm1; part_cc23
  finish PM1 "$LIVE_CC_VER" "$FXC/pm1.txt" "$CC" "1.1 1.2 1.3" "$OUTC/pm1.txt"
  finish PM2 "$LIVE_CC_VER" "$FXC/pm2.txt" "$CC" "2.1 2.2" "$OUTC/pm2.txt"
  finish PM3 "$LIVE_CC_VER" "$FXC/pm3.txt" "$CC" "3.1 3.2" "$OUTC/pm3.txt"
  tm kill-server 2>/dev/null
  for f in pm1.txt pm2.txt pm3.txt; do cpfx "$OUTC" "$FXC/$f"; done
elif [ "$MODE" = en1 ]; then
  part_en
  stop_mock
  tm kill-server 2>/dev/null
  en_sweep
  ZV=$("$ZYGO_BIN" --version 2>/dev/null | sed -n 1p)
  finish LC_EN "$LIVE_CC_VER" "$BASE/lc_en.txt" "$CC, ${ZV:-zygo ?}, $TVL" "L.1 L.2 L.2n L.3 L.4 L.5"
  if grep -Eq '^1[.][12] FAIL ' "$REC/EN1.txt" 2>/dev/null || ! grep -Eq '^1[.]2 ok ' "$REC/EN1.txt" 2>/dev/null; then
    echo "live: EN1 not run: $(sed -n 's/^1[.][12] FAIL //p' "$REC/EN1.txt" 2>/dev/null | sed -n 1p)"
  else
    finish EN1 "$LIVE_CC_VER" "$FXC/en1.txt" "$CC, ${ZV:-zygo ?}, $TVL" "1.1 1.2 1.3" "$OUTC/en1.txt"
    cpfx "$OUTC" "$FXC/en1.txt"
  fi
else
  part_m12
  ZV=$(renv "$ZYGO_BIN" --version 2>/dev/null | sed -n 1p)
  finish M12 "$LIVE_CC_VER" "$FXC/m12.txt" "$CC, ${ZV:-zygo ?}, $TVL" "12.1 12.2 12.3" "$OUTC/m12.txt"
  tm kill-server 2>/dev/null
  cpfx "$OUTC" "$FXC/m12.txt"
fi
live_done "$REPO_DIR/fixtures"
