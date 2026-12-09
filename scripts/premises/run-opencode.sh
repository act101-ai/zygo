#!/bin/sh
# The OpenCode premises on OpenCode 2.x (P5-33, docs/roadmap/phase-5-opencode-2-premises.md).
# OC-1: the V premises PV1 to PV8 and the three probes of V§11 (the OpenCode 2 design spec).
# run-all.sh calls this script with OC2_PARTS=all. It needs OpenCode 2.x and writes fixtures/opencode/
# (OC-10, V§6.5: the one OpenCode premise script; the 1.x scripts are removed).
#
# OC2_PARTS (environment; default v):
# - v: the guards, then only the V part. It writes only the key v_premises of
#   fixtures/opencode/result.json and the folder fixtures/opencode/v-premises/; the other keys
#   and files stay. It starts no curl call to an outside host, and model traffic goes to the mock.
#   That OpenCode made no outside call is proved only by an empty rec/connect.txt of the mock (each
#   refused tunnel is printed as a "premises: note:" line); a direct connection that ignores the
#   proxy variables is not seen.
# - all: the P5-33 parts, then the V part. The P5-33 parts write fixtures/opencode/ again and get
#   the published config schema from https://opencode.ai/config.json with curl. They do not run as in
#   P5-33: the executable is the copy in the run folder, `oc` and the TUI pane add
#   OPENCODE_DISABLE_MODELS_FETCH=1, and the private `opencode serve` of the P5-33 part does not have
#   it. The results can thus differ from the P5-33 fixtures.
# Each other value: exit 1.
#
# Isolation (every OpenCode process of this script):
# - The executable is a copy in the run folder ($RUN/bin/opencode); the binary on PATH is not run.
# - Before the first OpenCode process, exit 1 when /etc/opencode exists, an OpenCode folder of the
#   owner is a prefix of the run folder, or the executable is not the copy in the run folder.
# - env -i with HOME, XDG_CONFIG_HOME, XDG_DATA_HOME, XDG_CACHE_HOME, XDG_STATE_HOME and TMPDIR in
#   the run folder; `opencode debug paths` must name only paths in the run folder (with and without
#   OPENCODE_CONFIG_DIR), else exit 1.
# - OPENCODE_DISABLE_AUTOUPDATE=1 for each process; OPENCODE_DISABLE_MODELS_FETCH=1 for `oc`, `oc_in`,
#   the TUI pane and the private server of PV5. In the V part also HTTPS_PROXY, HTTP_PROXY and
#   ALL_PROXY = the mock (it refuses a tunnel and records it in rec/connect.txt) and
#   NO_PROXY=127.0.0.1,localhost.
# - Every command that can reach a server has --standalone (a private server, child of the client)
#   or --server <url of the private `opencode serve --port 0` that this script starts>. No command
#   reaches the shared background service of the user (127.0.0.1:49374 on the "latest" channel);
#   the script never calls upgrade, service, reload or uninstall.
# - Model traffic goes to the mock upstream (mock_upstream.py); the session key is made at run time.
# - The TUI runs in a tmux server of its own (-S <socket in a mktemp folder of its own>, -f /dev/null).
# - At the end the script stops its servers and exits 1 if a process with its run folder as working
#   directory or HOME=<run home> in its environment still runs. The V part checks this after each
#   premise too. `own_procs` reads /proc only: where there is no /proc (macOS) it lists nothing, and
#   the process check proves nothing.
case "${OC2_PARTS:-v}" in
  v | all) ;;
  *) echo "premises: OC2_PARTS must be v or all"; exit 1 ;;
esac
OC2_PARTS=${OC2_PARTS:-v}
N2_AGENTS=opencode
. "$(dirname "$0")/lib.sh"
FX="$REPO_DIR/fixtures/opencode"
PROBE="$PREMISES_DIR/opencode/v2_probe.py"
new_run OC2
mkdir -p "$RUN/tmp" "$RUN/sess dir" "$RUN/sse" "$RUN/help" "$RUN/cap" "$RUN/empty-ocdir" "$RUN/bin"
# The executable: a copy in the run folder; the first folder of TOOL_PATH (lib.sh: the folder of the
# binary on PATH) is the folder of the copy.
cp "$OPENCODE_BIN" "$RUN/bin/opencode"
OPENCODE_BIN="$RUN/bin/opencode"
TOOL_PATH="$RUN/bin:${TOOL_PATH#*:}"
OCDIR="$RUN/ocdir" PLOG="$RUN/plog-s1" MARK=server-env DELAY=0 PW="" INLINE="{}" SERVE_PID="" VNET="" V_BG="" V_PW=""
RULES="$RUN/rules.json"
# The tmux socket: in a short folder of its own (a socket path has a length limit; the run folder can be long).
TMUX_DIR=$(mktemp -d "${TMPDIR:-/tmp}/oc2tm.XXXXXX")
TMUX_SOCK="$TMUX_DIR/s"
now() { python3 -I -c 'import time; print("%.3f" % time.time())'; }
since() { python3 -I -c 'import sys, time; print("%.1f" % (time.time() - float(sys.argv[1])))' "$1"; }
timing() { echo "$1 $2" >>"$RUN/cap/timing.txt"; }

# oc <args>: OpenCode isolated, in the repo. INLINE, OCDIR, PLOG, MARK, DELAY and PW are read at call time
# (an empty OCDIR: no OPENCODE_CONFIG_DIR; an empty PW: no OPENCODE_PASSWORD). VNET: the proxy words
# of the V part (empty outside it).
oc() {
  # shellcheck disable=SC2086
  (cd "$R" && env -i PATH="$TOOL_PATH" TERM=xterm-256color HOME="$H" XDG_CONFIG_HOME="$H/.config" \
    XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" TMPDIR="$RUN/tmp" \
    OPENCODE_DISABLE_AUTOUPDATE=1 OPENCODE_DISABLE_MODELS_FETCH=1 $VNET \
    N2_OC_LOG="$PLOG" N2_MCP_LOG="$RUN/mcp.log" N2_OC_MARK="$MARK" N2_OC_SETUP_DELAY_MS="$DELAY" \
    ${OCDIR:+OPENCODE_CONFIG_DIR="$OCDIR"} OPENCODE_CONFIG_CONTENT="$INLINE" ${PW:+OPENCODE_PASSWORD="$PW"} "$OPENCODE_BIN" "$@" </dev/null)
}
# oc_in <fifo> <args>: oc with the FIFO as its input; the subshell becomes OpenCode (exec), so $! is its pid.
oc_in() {
  f=$1; shift
  # shellcheck disable=SC2086
  (cd "$R" && exec env -i PATH="$TOOL_PATH" TERM=xterm-256color HOME="$H" XDG_CONFIG_HOME="$H/.config" \
    XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" TMPDIR="$RUN/tmp" \
    OPENCODE_DISABLE_AUTOUPDATE=1 OPENCODE_DISABLE_MODELS_FETCH=1 $VNET \
    N2_OC_LOG="$PLOG" N2_MCP_LOG="$RUN/mcp.log" N2_OC_MARK="$MARK" N2_OC_SETUP_DELAY_MS="$DELAY" \
    ${OCDIR:+OPENCODE_CONFIG_DIR="$OCDIR"} OPENCODE_CONFIG_CONTENT="$INLINE" ${PW:+OPENCODE_PASSWORD="$PW"} "$OPENCODE_BIN" "$@" <"$f")
}
# ocb <seconds> <out> <args>: oc with a time bound (a stuck run is stopped); the exit status goes to <out>.rc.
ocb() {
  s=$1 o=$2; shift 2
  (rc=0; oc "$@" >"$o" 2>&1 || rc=$?; echo $rc >"$o.rc") &
  p=$!; i=0
  while kill -0 $p 2>/dev/null && [ $i -lt $((s * 5)) ]; do sleep 0.2; i=$((i + 1)); done
  if kill -0 $p 2>/dev/null; then pkill -P $p 2>/dev/null || true; kill $p 2>/dev/null || true; echo timeout >"$o.rc"; fi
  wait $p 2>/dev/null || true
  check_abort
}
tm() { tmux -S "$TMUX_SOCK" -f /dev/null "$@"; }
# own_procs: the processes of this run (working directory or command line in the run folder, or
# HOME=<run home> in the environment: a process of the run that left the run folder), mock and tmux left out.
own_procs() {
  for d in /proc/[0-9]*; do
    [ -d "$d" ] || continue
    n=${d#/proc/}
    c=$(readlink "$d/cwd" 2>/dev/null || true)
    case "$c" in
      "$RUN"* | "$RUNP"*) [ "$n" = "$$" ] || ps -o pid=,args= -p "$n" 2>/dev/null || true ;;
      *) if { tr '\0' '\n' <"$d/environ"; } 2>/dev/null | grep -qx "HOME=$H"; then [ "$n" = "$$" ] || ps -o pid=,args= -p "$n" 2>/dev/null || true; fi ;;
    esac
  done | grep -v 'mock_upstream.py' | grep -v 'tmux' | grep -v ' ps -o ' | grep -v 'run-opencode.sh' || true
}
# kill_tree <pid>: SIGTERM to a process that this script started and to each process below it.
kill_tree() {
  for _kt in $(pgrep -P "$1" 2>/dev/null || true); do kill_tree "$_kt"; done
  kill "$1" 2>/dev/null || true
}
# bg_waited <pid>: after `wait <pid>`, the id is no longer one of this run (it may be given to another
# process), so oc2_end must not signal it: remove it from V_BG.
bg_waited() {
  _n=""
  for _x in $V_BG; do [ "$_x" = "$1" ] || _n="$_n $_x"; done
  V_BG=$_n
}
oc2_end() {
  [ -z "$SERVE_PID" ] || kill "$SERVE_PID" 2>/dev/null || true
  for _bg in $V_BG; do kill_tree "$_bg"; done
  [ ! -S "$TMUX_SOCK" ] || tm kill-server 2>/dev/null || true
  rm -rf "$TMUX_DIR"
}
n2_trap_chain oc2_end

# --- Guards: version and paths -------------------------------------------------------------------
RUNP=$(cd "$RUN" && pwd -P)
HP=$(cd "$H" && pwd -P)
# The file-only guards, before the first OpenCode process.
if [ -e /etc/opencode ]; then
  echo "premises: /etc/opencode exists on this machine; a system config changes the results"; exit 1
fi
for _d in "$OWNER_HOME/.config/opencode" "$OWNER_HOME/.local/share/opencode" "$OWNER_HOME/.local/state/opencode" \
  "$OWNER_HOME/.cache/opencode" "$OWNER_HOME/.opencode"; do
  case "$RUNP/" in "$_d"/*) echo "premises: the run folder $RUNP is below the OpenCode folder $_d of the owner"; exit 1 ;; esac
done
_b=$(python3 -I -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$OPENCODE_BIN")
case "$_b" in "$RUNP"/*) ;; *) echo "premises: the executable $_b is not the copy in the run folder"; exit 1 ;; esac
VER=$(oc --version)
case "$VER" in *v2.*|2.*) ;; *) echo "premises: run-opencode.sh needs OpenCode 2.x on PATH, found: $VER"; exit 1 ;; esac
# paths_guard <label>: `opencode debug paths` with the OCDIR of the call; each path must be in the run folder.
paths_guard() {
  oc debug paths >"$RUN/cap/paths-$1.txt"
  if [ ! -s "$RUN/cap/paths-$1.txt" ] || awk '{print $2}' "$RUN/cap/paths-$1.txt" | grep -v -e "^$RUN" -e "^$RUNP" | grep -q .; then
    echo "premises: a path of opencode debug paths is outside the run folder:"; cat "$RUN/cap/paths-$1.txt"; exit 1
  fi
}
paths_guard configdir
_oc=$OCDIR
OCDIR=""
paths_guard no-configdir
OCDIR=$_oc
# Without OPENCODE_CONFIG_DIR the config path must be in the run home.
if ! awk '$1 == "config" {print $2}' "$RUN/cap/paths-no-configdir.txt" | grep -q -e "^$H/" -e "^$HP/"; then
  echo "premises: a path of opencode debug paths is outside the run folder:"; cat "$RUN/cap/paths-no-configdir.txt"; exit 1
fi
cp "$RUN/cap/paths-configdir.txt" "$RUN/cap/paths.txt"

# --- Helpers of the parts --------------------------------------------------------------------------
# step <prefix> <steps json>: scripted model replies; rules go to $RULES (read when the mock starts).
step() {
  echo "$2" >"$RUN/steps-$1.json"
  python3 -I "$PREMISES_DIR/steps.py" "$RUN/sse" "$1" "$RULES" "$RUN/steps-$1.json"
}
cfg() { python3 -I "$PROBE" config "$1" "$MOCK_URL" "$RUN" "$PREMISES_DIR" "$DUMMY_KEY"; }
# pane <file> <inline config file> <opencode args>: the pane command, from a file under /bin/sh. An
# empty OCDIR: no OPENCODE_CONFIG_DIR.
pane() {
  f=$1 inl=$2; shift 2
  {
    printf "cd '%s' && exec env -i PATH='%s' TERM=xterm-256color HOME='%s' XDG_CONFIG_HOME='%s/.config' XDG_DATA_HOME='%s/.local/share' XDG_CACHE_HOME='%s/.cache' XDG_STATE_HOME='%s/.local/state' TMPDIR='%s/tmp' OPENCODE_DISABLE_AUTOUPDATE=1 OPENCODE_DISABLE_MODELS_FETCH=1 %s N2_OC_LOG='%s' N2_MCP_LOG='%s/mcp.log' N2_OC_MARK='%s' N2_OC_SETUP_DELAY_MS=0 %s" \
      "$R" "$TOOL_PATH" "$H" "$H" "$H" "$H" "$H" "$RUN" "$VNET" "$PLOG" "$RUN" "$MARK" "${OCDIR:+OPENCODE_CONFIG_DIR='$OCDIR'}"
    printf "OPENCODE_CONFIG_CONTENT=\"\$(cat '%s')\" '%s' %s\n" "$inl" "$OPENCODE_BIN" "$*"
  } >"$f"
}
wait_req() { # <marker> [seconds]: until a recorded request holds the marker
  i=0
  while ! grep -l -- "$1" "$RUN"/rec/[0-9]*.json >/dev/null 2>&1; do
    i=$((i + 1)); [ $i -lt $((${2:-40} * 2)) ] || { echo "premises: no request with $1" >&2; return 1; }
    check_abort; sleep 0.5
  done
}
tui_pid() { own_procs | grep -v 'serve --stdio' | grep -- '--standalone' | awk '{print $1}' | head -1; }

if [ "$OC2_PARTS" = all ]; then
# --- E: help captures (no server is reached) ------------------------------------------------------
oc --help >"$RUN/help/opencode.txt" 2>&1 || true
for c in upgrade uninstall acp api debug auth mcp plugin models stats mini run session service reload machine pair serve; do
  oc "$c" --help >"$RUN/help/$c.txt" 2>&1 || true
done
for c in "debug config" "debug agents" "debug paths" "mcp list" "plugin list" "session list" "session export" "service status"; do
  # shellcheck disable=SC2086
  oc $c --help >"$RUN/help/$(echo "$c" | tr ' ' '-').txt" 2>&1 || true
done
# The TUI has no -m and no --agent: the parser refuses them before any server starts.
ocb 20 "$RUN/cap/tui-m.txt" --standalone -m zygo/lead
ocb 20 "$RUN/cap/tui-agent.txt" --standalone --agent plan
ocb 20 "$RUN/cap/run-command-flag.txt" run --standalone --command zygo-cmd x

# --- Scripted model replies (step: see the helpers) ------------------------------------------------
OVER='{"input_tokens":400000,"output_tokens":5}'
step hk '{"trigger": "tracer-v2-hooks", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-shell-original", "description": "echo"}},
 {"tool": "shell", "input": {"command": "echo tracer-v2-replace-me", "description": "echo"}},
 {"tool": "shell", "input": {"command": "echo tracer-v2-deny-me", "description": "echo"}},
 {"tool": "shell", "input": {"command": "echo tracer-v2-permdeny-me", "description": "echo"}},
 {"tool": "shell", "input": {"command": "echo tracer-v2-rewrite-me", "description": "echo"}},
 {"tool": "shell", "input": {"command": "printf \"out-line\\n\"; printf \"err-line\\n\" >&2", "description": "both streams"}},
 {"tool": "shell", "input": {"command": "echo sid=$OPENCODE_SESSION_ID", "description": "session id"}},
 {"text": "hooks done"}]}'
step mc '{"trigger": "tracer-v2-mcp", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "zygo_probe_tool", "input": {}},
 {"tool": "execute", "input": {"code": "return await tools.zygo.probe_tool({})"}},
 {"tool": "execute", "input": {"code": "return await tools.zygo.result_view({lines: 400})"}},
 {"tool": "execute", "input": {"code": "return await tools.zygo.result_view({lines: 40})"}},
 {"text": "mcp done"}]}'
step dr '{"trigger": "tracer-v2-direct", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "zygo_probe_tool", "input": {}},
 {"tool": "zygo_result_view", "input": {"lines": 400}},
 {"tool": "zygo_result_view", "input": {"lines": 40}},
 {"text": "direct done"}]}'
step sub '{"trigger": "tracer-v2-sub", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "subagent", "input": {"agent": "zygo-code", "description": "denied child", "prompt": "tracer-v2-deny child"}},
 {"tool": "subagent", "input": {"agent": "zygo-code", "description": "probe child", "prompt": "tracer-v2-child-prompt"}},
 {"text": "sub launched"}]}'
step cap '{"trigger": "tracer-v2-steps", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-steps-1", "description": "echo"}},
 {"tool": "shell", "input": {"command": "echo tracer-v2-steps-2", "description": "echo"}},
 {"text": "steps done"}]}'
step big '{"trigger": "tracer-v2-big", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-big-1", "description": "echo"}, "usage": '"$OVER"'},
 {"text": "big done"}]}'
step ask '{"trigger": "tracer-v2-ask-off", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-ask-off-ran", "description": "echo"}},
 {"text": "ask off done"}]}'
step aut '{"trigger": "tracer-v2-ask-auto", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-ask-auto-ran", "description": "echo"}},
 {"text": "ask auto done"}]}'
step race '{"trigger": "tracer-v2-race", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-replace-race", "description": "echo"}},
 {"text": "race done"}]}'
step nat '{"trigger": "tracer-v2-native", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-native-shell", "description": "echo"}},
 {"text": "native done"}]}'
python3 -I "$PROBE" summary >"$RUN/summary.txt"
python3 -I "$PREMISES_DIR/sse.py" text "$(cat "$RUN/summary.txt")" >"$RUN/sse/summary.sse"
python3 -I -c 'import json, sys
p = sys.argv[1]; r = json.load(open(p))
r.insert(0, {"name": "summary", "sse": sys.argv[2], "last": "You MUST summarize"})
json.dump(r, open(p, "w"))' "$RUN/rules.json" "$RUN/sse/summary.sse"

# The session key: made at run time, only in the token file (POC1). The mock takes it as its second credential.
MOCK_ALT_KEY="sess$(python3 -I -c 'import secrets; print(secrets.token_urlsafe(18))')"
(umask 077 && printf '%s' "$MOCK_ALT_KEY" >"$RUN/sess dir/token")
start_mock "$RUN/rules.json"

# --- Config layers and the config folder ----------------------------------------------------------
mkdir -p "$OCDIR/plugins" "$OCDIR/skills/zygo-probe-skill" "$OCDIR/agents" "$OCDIR/commands" "$H/.config/opencode" "$R/.opencode" "$RUN/plugin-by-key"
cp -R "$PREMISES_DIR/opencode/zygo-probe-v2" "$OCDIR/plugins/zygo-probe"
# The same V2 plugin under another id, for the `plugins` config key of the native-shape run.
sed 's/const id = "zygo-probe"/const id = "zygo-probe-by-key"/' "$PREMISES_DIR/opencode/zygo-probe-v2/index.js" >"$RUN/plugin-by-key/index.js"
printf -- '---\nname: zygo-probe-skill\ndescription: tracer-v2-skill description\n---\nProbe skill body.\n' >"$OCDIR/skills/zygo-probe-skill/SKILL.md"
printf -- '---\ndescription: tracer-v2-file-agent description\nmode: subagent\n---\ntracer-v2-file-agent-prompt\n' >"$OCDIR/agents/zygo-file-agent.md"
printf -- '---\ndescription: tracer-v2-file-command description\n---\ntracer-v2-file-command body: $ARGUMENTS\n' >"$OCDIR/commands/zygo-file-cmd.md"
cfg user >"$H/.config/opencode/opencode.json"
cfg project >"$R/.opencode/opencode.json"
cfg global >"$OCDIR/opencode.json"
cfg inline >"$RUN/inline.json"
cfg client >"$RUN/inline-client.json"
cfg native >"$RUN/inline-native.json"
cfg tui >"$RUN/inline-tui.json"
INLINE=$(cat "$RUN/inline.json")

# --- A, B: a private server; its environment holds the inline config and the config folder --------
T0=$(now)
(cd "$R" && exec env -i PATH="$TOOL_PATH" TERM=xterm-256color HOME="$H" XDG_CONFIG_HOME="$H/.config" \
  XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" TMPDIR="$RUN/tmp" \
  OPENCODE_DISABLE_AUTOUPDATE=1 N2_OC_LOG="$PLOG" N2_MCP_LOG="$RUN/mcp.log" N2_OC_MARK=server-env N2_OC_SETUP_DELAY_MS=0 \
  OPENCODE_CONFIG_DIR="$OCDIR" OPENCODE_CONFIG_CONTENT="$INLINE" "$OPENCODE_BIN" serve --port 0 --hostname 127.0.0.1 --print-logs \
  >"$RUN/serve.out" 2>&1 </dev/null) &
SERVE_PID=$!
i=0
while ! grep -q '^server listening on ' "$RUN/serve.out" 2>/dev/null; do
  kill -0 "$SERVE_PID" 2>/dev/null || { echo "premises: opencode serve ended early"; tail -5 "$RUN/serve.out"; exit 1; }
  i=$((i + 1)); [ $i -lt 300 ] || { echo "premises: opencode serve did not start"; exit 1; }
  sleep 0.1
done
timing "serve: start to 'server listening' (s)" "$(since "$T0")"
URL=$(sed -n 's/^server listening on //p' "$RUN/serve.out" | head -1)
SERVER_PW=$(sed -n 's/^server password //p' "$RUN/serve.out" | head -1)
case "$URL" in http://127.0.0.1:49374*|"") echo "premises: unexpected server URL '$URL'"; exit 1 ;; esac
[ -n "$SERVER_PW" ] || { echo "premises: opencode serve printed no password"; exit 1; }

# A client with no password, then every other client with it. The client environment names another
# inline config (header value "client-env") and another mark: the server must not see either.
INLINE=$(cat "$RUN/inline-client.json") MARK=client-env
ocb 30 "$RUN/cap/run-nopw.out" run --server "$URL" "tracer-v2-nopw"
PW=$SERVER_PW
api() { o=$1; shift; ocb 30 "$RUN/cap/$o" api --server "$URL" "$@"; }
# Before the first prompt: the server has not yet loaded the folder (agents and MCP servers are not complete).
api api-agent-early.json GET /api/agent
api api-mcp.json GET /api/mcp
api openapi.json GET /openapi.json
T0=$(now)
ocb 90 "$RUN/cap/run-hooks.out" run --server "$URL" --auto "tracer-v2-hooks use shell"
timing "run --server: one prompt with six tool calls (s)" "$(since "$T0")"
for p in config agent model provider plugin skill command; do api "api-$p.json" GET "/api/$p"; done
api api-mcp-after.json GET /api/mcp
ocb 30 "$RUN/cap/models.txt" models --server "$URL"
ocb 30 "$RUN/cap/debug-config.json" debug config --server "$URL"
ocb 30 "$RUN/cap/debug-agents.txt" debug agents --server "$URL"
ocb 30 "$RUN/cap/mcp-list.txt" mcp list --server "$URL"
ocb 30 "$RUN/cap/plugin-list.txt" plugin list --server "$URL"
ocb 90 "$RUN/cap/run-mcp.out" run --server "$URL" --auto "tracer-v2-mcp call the probe"
ocb 90 "$RUN/cap/run-sub.out" run --server "$URL" --auto "tracer-v2-sub start a child"
sleep 3
ocb 90 "$RUN/cap/run-steps.out" run --server "$URL" --auto --agent zygo-steps "tracer-v2-steps run two commands"
ocb 90 "$RUN/cap/run-big.out" run --server "$URL" --auto "tracer-v2-big go"
ocb 60 "$RUN/cap/run-mail.out" run --server "$URL" --auto "tracer-v2-mail tracer-v2-synthetic tracer-v2-ctxpart"
ocb 60 "$RUN/cap/run-ask-off.out" run --server "$URL" --agent zygo-ask "tracer-v2-ask-off run it"
ocb 60 "$RUN/cap/run-ask-auto.out" run --server "$URL" --auto --agent zygo-ask "tracer-v2-ask-auto run it"
ocb 60 "$RUN/cap/run-flags.out" run --server "$URL" -m zygo/code --agent plan "tracer-v2-model-flag"
# Sessions: resume by id, an unknown id of the "ses" form, an id of another form.
ocb 60 "$RUN/cap/run-first.out" run --server "$URL" --format json "tracer-v2-first-prompt"
ocb 30 "$RUN/cap/session-list.json" session list --server "$URL" --format json
SID=$(python3 -I "$PROBE" first-session "$RUN/cap/session-list.json")
ocb 60 "$RUN/cap/run-resume.out" run --server "$URL" -s "$SID" "tracer-v2-second-prompt"
ocb 60 "$RUN/cap/run-newid.out" run --server "$URL" --session=ses_zygoprobe0000000000000001 "tracer-v2-chosen-id"
ocb 60 "$RUN/cap/run-badid.out" run --server "$URL" --session=zygo-not-an-id "tracer-v2-bad-id"
# Commands: OpenCode 2 has no `run --command`; the server API runs a command.
api api-command-inline.json session.command --param "sessionID=$SID" -d '{"name":"zygo-cmd","text":"tracer-v2-cmd-args"}'
api api-command-file.json session.command --param "sessionID=$SID" -d '{"name":"zygo-file-cmd","text":"tracer-v2-filecmd-args"}'
sleep 3
ocb 30 "$RUN/cap/session-list-after.json" session list --server "$URL" --format json
api api-session.json GET /api/session
python3 -I "$PROBE" child-session "$PLOG/calls.jsonl" >"$RUN/cap/child-id.txt" || true
CHILD=$(cat "$RUN/cap/child-id.txt")
[ -z "$CHILD" ] || api api-session-child.json GET "/api/session/$CHILD"
# V§6.4.4: a deleted session gives the plugin session.deleted (data.sessionID); the event goes to events.json.
api api-session-delete.json DELETE "/api/session/$SID"
sleep 2
# Stop the private server with SIGTERM; it must end and leave no process.
T0=$(now)
kill "$SERVE_PID"
i=0; while kill -0 "$SERVE_PID" 2>/dev/null && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done
wait "$SERVE_PID" 2>/dev/null || true
timing "serve: SIGTERM to exit (s)" "$(since "$T0")"
SERVE_PID="" PW=""
sleep 1
own_procs >"$RUN/cap/procs-after-serve.txt"
mv "$RUN/mcp.log" "$RUN/mcp-s1.log" 2>/dev/null || true

# --- A: --standalone (a private server per client) -------------------------------------------------
INLINE=$(cat "$RUN/inline.json") MARK=standalone-env PLOG="$RUN/plog-standalone"
T0=$(now)
ocb 90 "$RUN/cap/run-standalone.out" run --standalone --print-logs "tracer-v2-standalone"
timing "run --standalone: one prompt, start to exit (s)" "$(since "$T0")"
own_procs >"$RUN/cap/procs-after-standalone.txt"
# C: a plugin whose setup waits 6 s; is the first prompt or the first tool call ahead of it?
DELAY=6000 PLOG="$RUN/plog-race"
T0=$(now)
ocb 120 "$RUN/cap/run-race.out" run --standalone --auto "tracer-v2-race"
timing "run --standalone with a plugin setup that waits 6 s (s)" "$(since "$T0")"
DELAY=0
# POC2: which config files can disable the zygo provider? `opencode models` with the inline config.
INLINE=$(cat "$RUN/inline.json") MARK=poc2 PLOG="$RUN/plog-poc2"
ocb 60 "$RUN/cap/poc2-a-user-disables-configdir-set.txt" models --standalone
OCDIR=""
ocb 60 "$RUN/cap/poc2-b-user-disables-no-configdir.txt" models --standalone
ocb 60 "$RUN/cap/poc2-b-debug-config.json" debug config --standalone
OCDIR="$RUN/ocdir"
cfg project-disable >"$R/.opencode/opencode.json"
ocb 60 "$RUN/cap/poc2-c-project-disables.txt" models --standalone
ocb 60 "$RUN/cap/poc2-c-run.out" run --standalone "tracer-v2-poc2-project-disable"
# B, D: the native V2 shape, without the user and project layers and without a config folder. The MCP
# server has codemode false and protocol "legacy"; the plugin comes from the `plugins` key.
rm -f "$H/.config/opencode/opencode.json" "$R/.opencode/opencode.json"
INLINE=$(cat "$RUN/inline-native.json") MARK=native-env PLOG="$RUN/plog-native" OCDIR="$RUN/empty-ocdir"
mv "$RUN/mcp.log" "$RUN/mcp-standalone.log" 2>/dev/null || true
ocb 60 "$RUN/cap/debug-config-native.json" debug config --standalone
ocb 60 "$RUN/cap/models-native.txt" models --standalone
ocb 90 "$RUN/cap/run-native.out" run --standalone --auto "tracer-v2-native use shell"
ocb 90 "$RUN/cap/run-direct.out" run --standalone --auto "tracer-v2-direct call the probe"
mv "$RUN/mcp.log" "$RUN/mcp-native.log" 2>/dev/null || true
OCDIR="$RUN/ocdir"

# --- E, H: the TUI in a private tmux server ---------------------------------------------------------
if command -v tmux >/dev/null 2>&1; then
  INLINE=$(cat "$RUN/inline-tui.json") MARK=tui-env PLOG="$RUN/plog-tui"
  # pane, wait_req and tui_pid: see the helpers.
  pane "$RUN/pane-1.sh" "$RUN/inline-tui.json" --standalone --auto
  T0=$(now)
  tm new-session -d -s t1 -x 160 -y 45 "/bin/sh '$RUN/pane-1.sh'; sleep 2"
  i=0; while ! tm capture-pane -p -t t1 2>/dev/null | grep -q 'ctrl+p'; do i=$((i + 1)); [ $i -lt 150 ] || break; sleep 0.2; done
  timing "TUI --standalone: start to the prompt box (s)" "$(since "$T0")"
  sleep 1
  tm capture-pane -p -t t1 >"$RUN/cap/tui-start.txt" 2>&1 || true
  own_procs >"$RUN/cap/procs-tui-running.txt"
  # Does the private server of --standalone listen on a TCP port? (Linux: ss)
  if command -v ss >/dev/null 2>&1; then
    awk '{print "pid=" $1 ","}' "$RUN/cap/procs-tui-running.txt" >"$RUN/cap/tui-pids.txt"
    ss -ltnpH 2>/dev/null | grep -c -F -f "$RUN/cap/tui-pids.txt" >"$RUN/cap/tui-listen.txt" || true
  fi
  # PM2: the text with send-keys -l, then a separate Enter.
  tm send-keys -t t1 -l "tracer-v2-tui-first"; sleep 0.5; tm send-keys -t t1 Enter
  wait_req tracer-v2-tui-first || true
  sleep 3
  tm capture-pane -p -t t1 >"$RUN/cap/tui-after-prompt.txt" 2>&1 || true
  # PW9: SIGTERM to the idle TUI process.
  TP=$(tui_pid)
  echo "tui pid found: $([ -n "$TP" ] && echo yes || echo no)" >"$RUN/cap/tui-term.txt"
  [ -z "$TP" ] || kill "$TP" 2>/dev/null || true
  i=0; while [ -n "$TP" ] && kill -0 "$TP" 2>/dev/null && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done
  echo "tui gone after SIGTERM: $([ -n "$TP" ] && ! kill -0 "$TP" 2>/dev/null && echo yes || echo no) (waited $i x 0.1 s)" >>"$RUN/cap/tui-term.txt"
  sleep 2
  own_procs >"$RUN/cap/procs-after-tui-term.txt"
  tm kill-server 2>/dev/null || true
  # Resume with --session=<id>; the id comes from the plugin log of the first TUI.
  TSID=$(python3 -I "$PROBE" tui-session "$PLOG/calls.jsonl" || true)
  PLOG="$RUN/plog-tui2"
  pane "$RUN/pane-2.sh" "$RUN/inline-tui.json" --standalone "--session=$TSID"
  tm new-session -d -s t2 -x 160 -y 45 "/bin/sh '$RUN/pane-2.sh'; sleep 2"
  i=0; while ! tm capture-pane -p -t t2 2>/dev/null | grep -q 'ctrl+p'; do i=$((i + 1)); [ $i -lt 150 ] || break; sleep 0.2; done
  sleep 2
  tm capture-pane -p -t t2 >"$RUN/cap/tui-resumed.txt" 2>&1 || true
  tm send-keys -t t2 -l "tracer-v2-tui-second"; sleep 0.5; tm send-keys -t t2 Enter
  wait_req tracer-v2-tui-second || true
  sleep 2
  # A: SIGKILL to the client; does its private server stay?
  TP=$(tui_pid)
  [ -z "$TP" ] || kill -9 "$TP" 2>/dev/null || true
  sleep 5
  own_procs >"$RUN/cap/procs-after-tui-kill.txt"
  tm kill-server 2>/dev/null || true
else
  echo "tmux not found" >"$RUN/cap/tui-skipped.txt"
fi
stop_mock

# --- Q7: the published config schema and the names in the executable --------------------------------
SCHEMA_URL=https://opencode.ai/config.json
curl -sSL --max-time 30 -o "$RUN/cap/config-schema.json" "$SCHEMA_URL" 2>"$RUN/cap/config-schema.err" || true
B=$(python3 -I -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$OPENCODE_BIN")
if command -v strings >/dev/null 2>&1; then
  strings -n 6 "$B" | grep -oE 'OPENCODE_[A-Z][A-Z0-9_]*' | sort | uniq -c >"$RUN/cap/binary-env-names.txt" || true
fi

# --- Results ----------------------------------------------------------------------------------------
# No file of the run but the token file holds the session key (POC1), the mock records and the
# captured API replies left out: the model and provider API replies do hold it (see the report).
grep -rl -- "$MOCK_ALT_KEY" "$RUN" 2>/dev/null | sed "s|^$RUN/||" | sort >"$RUN/cap/key-files.txt" || true
rm -rf "$FX"
mkdir -p "$FX"
python3 -I "$PROBE" analyze "$RUN" "$FX" "$VER" "$SCHEMA_URL" "$(date +%Y-%m-%d)" "$MOCK_ALT_KEY" "$SERVER_PW" "$DUMMY_KEY"
for f in $(cd "$FX" && find . -type f | sort); do
  scrub "$FX/$f" | sed -e "s/$MOCK_ALT_KEY/[session key omitted]/g" -e "s/$SERVER_PW/[server password omitted]/g" >"$RUN/scrubbed.tmp"
  cp "$RUN/scrubbed.tmp" "$FX/$f"
done
if grep -rq -e "$MOCK_ALT_KEY" -e "$SERVER_PW" "$FX"; then echo "premises: a fixture holds the session key or the server password"; exit 1; fi
oc2_end
sleep 1
own_procs >"$RUN/cap/procs-end.txt"
if [ -s "$RUN/cap/procs-end.txt" ]; then echo "premises: processes of this run still run:"; cat "$RUN/cap/procs-end.txt"; exit 1; fi
cat "$FX/result.json"
echo "opencode done"
fi

# --- V: the premises PV1 to PV8 and the three probes of V§11 (OC-1) ----------------------------------
# Each premise or probe: one function, run through `pv <id> <function>`. The function only captures
# (files in $RUN/v/, the plugin log $RUN/plog-<id>[-<part>]/calls.jsonl, the mock records); the rule
# of each id is code in `v2_probe.py v-analyze`. A function that cannot measure writes
# $RUN/v/<id>.skip with the reason. The record: v_record (also from the traps, so that a stop in the
# middle still writes it: the ids that ran keep their result, each other gets not-run).
mkdir -p "$RUN/v" "$RUN/v/skills/zygo-inline-skill" "$RUN/v/ocdir/skills/zygo-probe-skill" "$RUN/plugin-by-key" \
  "$H/.config/opencode" "$R/.opencode" "$RUN/empty-ocdir"
if [ ! -d "$TMUX_DIR" ]; then
  TMUX_DIR=$(mktemp -d "${TMPDIR:-/tmp}/oc2tm.XXXXXX")
  TMUX_SOCK="$TMUX_DIR/s"
fi
now_ms() { python3 -I -c 'import time; print(int(time.time() * 1000))'; }
V_DONE=""
# v_record: the record, one time: v-analyze, the scrub (scrub.py, then the session key and each server
# password of the run), the check that no file holds them, then fixtures/opencode/v-premises/ and
# the key v_premises of result.json. Status 1 on a fault, and nothing is written to the fixtures; it
# never calls exit (in the traps the later traps must still run: v_record_trap).
v_record() {
  [ -z "$V_DONE" ] || return 0
  V_DONE=1
  rm -rf "$RUN/v-out"
  mkdir -p "$RUN/v-out"
  python3 -I "$PROBE" v-analyze "$RUN" "$RUN/v-out" "$VER" || { echo "premises: v-analyze failed; nothing is written"; return 1; }
  for f in $(cd "$RUN/v-out" && find . -type f | sort); do
    scrub "$RUN/v-out/$f" >"$RUN/scrubbed.tmp" || { echo "premises: scrub failed for $f; nothing is written"; return 1; }
    V_SECRETS="${MOCK_ALT_KEY:-}
$V_PW" python3 -I -c 'import os, sys
t = open(sys.argv[1]).read()
for s in os.environ["V_SECRETS"].split():
    t = t.replace(s, "[secret omitted]")
open(sys.argv[2], "w").write(t)' "$RUN/scrubbed.tmp" "$RUN/v-out/$f" || { echo "premises: the secret scrub failed; nothing is written"; return 1; }
  done
  if ! V_SECRETS="${MOCK_ALT_KEY:-}
$V_PW" python3 -I -c 'import os, sys
bad = []
for d, _, fs in os.walk(sys.argv[1]):
    for f in fs:
        t = open(os.path.join(d, f), errors="replace").read()
        if any(s in t for s in os.environ["V_SECRETS"].split()):
            bad.append(os.path.join(d, f))
print("\n".join(bad))
sys.exit(1 if bad else 0)' "$RUN/v-out"; then
    echo "premises: a file of the V part holds the session key or a server password (the files above); nothing is written"; return 1
  fi
  rm -rf "$FX/v-premises"
  if [ -n "$(ls -A "$RUN/v-out/v-premises" 2>/dev/null)" ]; then cp -R "$RUN/v-out/v-premises" "$FX/v-premises" || return 1; fi
  python3 -I "$PROBE" v-merge "$FX" "$RUN/v-out/v_premises.json" || { echo "premises: v-merge failed"; return 1; }
}
v_record_trap() { v_record || echo "premises: the V record was not written" >&2; }
n2_trap_chain v_record_trap
# pv <id> <function>: one premise; <id>.ran after the function, unless it wrote <id>.skip. Then no
# process of the run may still run (10 s for the processes to end).
pv() {
  echo "premises: $1 starts"
  "$2"
  if [ -e "$RUN/v/$1.skip" ]; then
    echo "premises: $1 not measured: $(cat "$RUN/v/$1.skip")"
  else
    : >"$RUN/v/$1.ran"
  fi
  _i=0
  while [ -n "$(own_procs)" ] && [ $_i -lt 50 ]; do sleep 0.2; _i=$((_i + 1)); done
  _left=$(own_procs)
  if [ -n "$_left" ]; then echo "premises: a process of $1 still runs"; echo "$_left"; exit 1; fi
}
# wait_log <file> <text> [seconds]: until a line of the plugin log holds the text; 1 after the time.
wait_log() {
  _i=0
  while ! grep -q -F -- "$2" "$1" 2>/dev/null; do
    _i=$((_i + 1)); [ $_i -lt $((${3:-30} * 5)) ] || return 1
    sleep 0.2
  done
}

# Scripted model replies and rules of the V part (the mock reads the rules when it starts).
RULES="$RUN/rules-v.json"
rm -f "$RULES"
step pss '{"trigger": "tracer-v2-probe-server-socket", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "sleep 20", "description": "wait"}},
 {"text": "socket done"}]}'
step pipw '{"trigger": "tracer-v2-probe-inline-paths-watch", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "sleep 10", "description": "wait"}},
 {"text": "watch done"}]}'
step pv3 '{"trigger": "tracer-v2-pv3-edit", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "write", "input": {"filePath": "'"$R"'/pv3.txt", "content": "tracer-v2-pv3-one"}},
 {"tool": "edit", "input": {"filePath": "'"$R"'/pv3.txt", "oldString": "one", "newString": "two"}},
 {"text": "pv3 done"}]}'
step pv4p '{"trigger": "tracer-v2-pv4-parent", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "subagent", "input": {"agent": "zygo-code", "description": "pv4 child", "prompt": "tracer-v2-pv4-kid"}},
 {"text": "pv4 parent done"}]}'
step pv4k '{"trigger": "tracer-v2-pv4-kid", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "echo tracer-v2-pv4-kid-tool", "description": "echo"}},
 {"text": "kid done"}]}'
step pv5i '{"trigger": "tracer-v2-pv5-interrupt", "extra": {"body": "\"tools\""}, "steps": [
 {"tool": "shell", "input": {"command": "sleep 60", "description": "wait"}},
 {"text": "pv5 interrupt done"}]}'
printf '%s\n' '{"type": "error", "error": {"type": "invalid_request_error", "message": "tracer-v2-pv5-fail"}}' >"$RUN/v/pv5-fail-reply.json"
python3 -I -c 'import json, sys
p = sys.argv[1]; r = json.load(open(p))
r.insert(0, {"name": "pv5-fail", "json": sys.argv[2], "status": 400, "last": "tracer-v2-pv5-fail", "body": "\"tools\""})
json.dump(r, open(p, "w"), indent=1)' "$RULES" "$RUN/v/pv5-fail-reply.json"

# The session key (lines of the P5-33 part): made at run time, only in the token file.
if [ -z "${MOCK_ALT_KEY:-}" ]; then
  MOCK_ALT_KEY="sess$(python3 -I -c 'import secrets; print(secrets.token_urlsafe(18))')"
  (umask 077 && printf '%s' "$MOCK_ALT_KEY" >"$RUN/sess dir/token")
fi
start_mock "$RULES"
VNET="HTTPS_PROXY=$MOCK_URL HTTP_PROXY=$MOCK_URL ALL_PROXY=$MOCK_URL NO_PROXY=127.0.0.1,localhost"
sed 's/const id = "zygo-probe"/const id = "zygo-probe-by-key"/' "$PREMISES_DIR/opencode/zygo-probe-v2/index.js" >"$RUN/plugin-by-key/index.js"
printf -- '---\nname: zygo-probe-skill\ndescription: tracer-v2-skill description\n---\nProbe skill body.\n' >"$RUN/v/ocdir/skills/zygo-probe-skill/SKILL.md"
printf -- '---\nname: zygo-inline-skill\ndescription: tracer-v2-inline-skill description\n---\nInline skill body.\n' >"$RUN/v/skills/zygo-inline-skill/SKILL.md"
cfg native >"$RUN/inline-native.json"
cfg native-skill >"$RUN/inline-native-skill.json"
cfg native-edit >"$RUN/inline-native-edit.json"
DELAY=0 PW=""
user_probe() { # the probe plugin as a user plugin (id zygo-user-probe) in the run home
  mkdir -p "$H/.config/opencode/plugins/zygo-user-probe"
  sed 's/const id = "zygo-probe"/const id = "zygo-user-probe"/' "$PREMISES_DIR/opencode/zygo-probe-v2/index.js" \
    >"$H/.config/opencode/plugins/zygo-user-probe/index.js"
}

v_probe_config_dir() {
  user_probe
  mkdir -p "$H/.config/opencode/agents"
  printf -- '---\ndescription: tracer-v2-user-agent description\nmode: subagent\n---\ntracer-v2-user-agent-prompt\n' >"$H/.config/opencode/agents/zygo-user-agent.md"
  INLINE=$(cat "$RUN/inline-native.json") MARK=probe-config-dir
  OCDIR="$RUN/empty-ocdir" PLOG="$RUN/plog-probe-config-dir-a"
  ocb 60 "$RUN/v/pcd-a-agents.txt" debug agents --standalone
  ocb 90 "$RUN/v/pcd-a-run.out" run --standalone "tracer-v2-probe-config-dir-a"
  OCDIR="" PLOG="$RUN/plog-probe-config-dir-b"
  ocb 60 "$RUN/v/pcd-b-agents.txt" debug agents --standalone
  ocb 90 "$RUN/v/pcd-b-run.out" run --standalone "tracer-v2-probe-config-dir-b"
  rm -rf "$H/.config/opencode/plugins/zygo-user-probe" "$H/.config/opencode/agents/zygo-user-agent.md"
}

v_probe_server_socket() {
  if ! command -v ss >/dev/null 2>&1 || ! command -v curl >/dev/null 2>&1; then
    echo "ss or curl is not on PATH" >"$RUN/v/probe-server-socket.skip"; return 0
  fi
  INLINE=$(cat "$RUN/inline-native.json") OCDIR="" PLOG="$RUN/plog-probe-server-socket" MARK=probe-server-socket
  ocb 80 "$RUN/v/pss-run.out" run --standalone --auto "tracer-v2-probe-server-socket" &
  _bg=$!
  V_BG="$V_BG $_bg"
  _pid="" _i=0
  while [ -z "$_pid" ] && [ $_i -lt 150 ]; do
    _pid=$(own_procs | grep -- 'serve --stdio' | awk '{print $1}' | head -1)
    [ -n "$_pid" ] || { sleep 0.2; _i=$((_i + 1)); }
  done
  if [ -n "$_pid" ]; then
    echo "$_pid" >"$RUN/v/pss-pid.txt"
    # The server has started when the first model request came; the shell step then waits 20 s.
    wait_req tracer-v2-probe-server-socket 40 || true
    ss -ltnpH 2>/dev/null | grep -F "pid=$_pid," >"$RUN/v/pss-listen.txt" || true
    { tr '\0' '\n' <"/proc/$_pid/environ"; } 2>/dev/null | grep -c '^OPENCODE_PASSWORD=' >"$RUN/v/pss-pwcount.txt" || true
    _port=$(awk 'NR == 1 {n = split($4, a, ":"); print a[n]}' "$RUN/v/pss-listen.txt")
    : >"$RUN/v/pss-codes.txt"
    if [ -n "$_port" ]; then
      for _p in /api/config /api/provider /api/session; do
        _code=$(curl --noproxy '*' -s -o /dev/null -w '%{http_code}' --max-time 10 "http://127.0.0.1:$_port$_p" || true)
        echo "$_p $_code" >>"$RUN/v/pss-codes.txt"
      done
    fi
  fi
  wait "$_bg" 2>/dev/null || true
  bg_waited "$_bg"
}

v_probe_inline_paths() {
  user_probe
  INLINE=$(cat "$RUN/inline-native-skill.json") OCDIR="" PLOG="$RUN/plog-probe-inline-paths" MARK=probe-inline-paths
  ocb 60 "$RUN/v/pip-config.json" debug config --standalone
  ocb 90 "$RUN/v/pip-run.out" run --standalone "tracer-v2-probe-inline-paths"
  # A record only (not part of the rule): a new file in the skill folder while a run is active.
  PLOG="$RUN/plog-probe-inline-paths-watch"
  ocb 60 "$RUN/v/pip-watch.out" run --standalone --auto "tracer-v2-probe-inline-paths-watch" &
  _bg=$!
  V_BG="$V_BG $_bg"
  if wait_log "$PLOG/calls.jsonl" 'sleep 10' 30; then
    now_ms >"$RUN/v/pip-write-time.txt"
    printf 'tracer-v2-inline-skill second file\n' >"$RUN/v/skills/zygo-inline-skill/notes.md"
  fi
  wait "$_bg" 2>/dev/null || true
  bg_waited "$_bg"
  rm -rf "$H/.config/opencode/plugins/zygo-user-probe"
}

v_pv1() {
  INLINE=$(cat "$RUN/inline-native-skill.json") OCDIR="" PLOG="$RUN/plog-PV1-inline" MARK=pv1-inline
  ocb 90 "$RUN/v/pv1-inline-run.out" run --standalone "tracer-v2-pv1-inline"
  ocb 30 "$RUN/v/pv1-skill-api.json" api --standalone GET /api/skill
  INLINE=$(cat "$RUN/inline-native.json") OCDIR="$RUN/v/ocdir" PLOG="$RUN/plog-PV1-configdir" MARK=pv1-configdir
  ocb 90 "$RUN/v/pv1-configdir-run.out" run --standalone "tracer-v2-pv1-configdir"
}

v_pv2() {
  INLINE=$(cat "$RUN/inline-native.json") OCDIR="" PLOG="$RUN/plog-PV2" MARK=pv2
  rm -f "$R/.opencode/opencode.json" "$H/.config/opencode/opencode.json"
  ocb 60 "$RUN/v/pv2-base-models.txt" models --standalone
  ocb 90 "$RUN/v/pv2-base-run.out" run --standalone "tracer-v2-pv2-base"
  for _c in v1-project v1-user native-project native-user; do
    rm -f "$R/.opencode/opencode.json" "$H/.config/opencode/opencode.json"
    case "$_c" in
      v1-*) _t='{"$schema": "https://opencode.ai/config.json", "enabled_providers": ["other"]}' ;;
      *) _t='{"$schema": "https://opencode.ai/config.json", "policies": [{"action": "provider.use", "resource": "*", "effect": "deny"}]}' ;;
    esac
    case "$_c" in *-project) _f="$R/.opencode/opencode.json" ;; *) _f="$H/.config/opencode/opencode.json" ;; esac
    printf '%s\n' "$_t" >"$_f"
    cp "$_f" "$RUN/v/pv2-$_c-file.json"
    echo "$_f" >"$RUN/v/pv2-$_c-path.txt"
    ocb 60 "$RUN/v/pv2-$_c-models.txt" models --standalone
    ocb 60 "$RUN/v/pv2-$_c-config.json" debug config --standalone
    ocb 90 "$RUN/v/pv2-$_c-run.out" run --standalone "tracer-v2-pv2-$_c"
  done
  rm -f "$R/.opencode/opencode.json" "$H/.config/opencode/opencode.json"
}

v_pv6() {
  # `opencode acp` has no --standalone flag: with a service of the user present the call could reach it.
  if ! command -v ss >/dev/null 2>&1; then
    echo "no ss tool: the guard against the background service of the user cannot run" >"$RUN/v/PV6.skip"; return 0
  fi
  if ss -ltnH 2>/dev/null | grep -q ':49374 '; then
    echo "a listener on port 49374 (the background service of the user) exists; opencode acp has no --standalone flag and could reach it" >"$RUN/v/PV6.skip"; return 0
  fi
  # In a private network namespace (`unshare -rn`, loopback up) a process of the host cannot be reached: the process
  # check applies only when the run shares its network (an interface other than lo in /proc/net/dev).
  if awk -F: 'NR > 2 { gsub(/ /, "", $1); if ($1 != "lo") f = 1 } END { exit !f }' /proc/net/dev 2>/dev/null &&
    ps -eo pid=,args= | grep -F opencode | grep -q -e '--service'; then
    echo "a process outside the run has opencode and --service in its command line; opencode acp has no --standalone flag" >"$RUN/v/PV6.skip"; return 0
  fi
  INLINE=$(cat "$RUN/inline-native.json") OCDIR="" PLOG="$RUN/plog-PV6" MARK=pv6-acp-env
  mkfifo "$RUN/v/pv6.fifo"
  oc_in "$RUN/v/pv6.fifo" acp >"$RUN/v/pv6-out.txt" 2>&1 &
  _acp=$!
  V_BG="$V_BG $_acp"
  echo "$_acp" >"$RUN/v/pv6-acp-pid.txt"
  exec 7>"$RUN/v/pv6.fifo"
  printf '%s\n' '{"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": 1, "clientCapabilities": {}}}' >&7
  printf '%s\n' '{"jsonrpc": "2.0", "id": 2, "method": "session/new", "params": {"cwd": "'"$R"'", "mcpServers": []}}' >&7
  wait_log "$PLOG/calls.jsonl" '"setup.start"' 20 || true
  for _p in $(own_procs | awk '{print $1}'); do ps -o pid=,ppid=,args= -p "$_p" 2>/dev/null || true; done >"$RUN/v/pv6-procs1.txt"
  exec 7>&-
  kill "$_acp" 2>/dev/null || true
  _i=0
  while kill -0 "$_acp" 2>/dev/null && [ $_i -lt 25 ]; do sleep 0.2; _i=$((_i + 1)); done
  wait "$_acp" 2>/dev/null || true
  bg_waited "$_acp"
  sleep 1
  for _p in $(own_procs | awk '{print $1}'); do ps -o pid=,ppid=,args= -p "$_p" 2>/dev/null || true; done >"$RUN/v/pv6-procs2.txt"
  for _p in $(awk '{print $1}' "$RUN/v/pv6-procs2.txt"); do
    if { tr '\0' '\n' <"/proc/$_p/environ"; } 2>/dev/null | grep -qx "HOME=$H"; then kill "$_p" 2>/dev/null || true; fi
  done
}

v_pv7() {
  if ! command -v strings >/dev/null 2>&1; then
    echo "no strings tool" >"$RUN/v/PV7.skip"; return 0
  fi
  _b=$(python3 -I -c 'import os,sys; print(os.path.realpath(sys.argv[1]))' "$OPENCODE_BIN")
  strings -n 6 "$_b" | grep -E '/etc/opencode|Application Support/opencode|ProgramData|managed' | awk 'length($0) <= 200' | sort -u | sed -n '1,200p' >"$RUN/v/pv7-strings.txt" || true
  strings -n 6 "$_b" | grep -c -F 'opencode.json' >"$RUN/v/pv7-count-json.txt" || true
  strings -n 6 "$_b" | grep -c -F 'opencode.jsonc' >"$RUN/v/pv7-count-jsonc.txt" || true
}

v_pv3() {
  OCDIR="" MARK=pv3
  INLINE=$(cat "$RUN/inline-native.json") PLOG="$RUN/plog-PV3-denied"
  ocb 90 "$RUN/v/pv3-denied-run.out" run --standalone --auto "tracer-v2-pv3-denied"
  INLINE=$(cat "$RUN/inline-native-edit.json") PLOG="$RUN/plog-PV3-edit"
  ocb 120 "$RUN/v/pv3-edit-run.out" run --standalone --auto "tracer-v2-pv3-edit"
  [ ! -f "$R/pv3.txt" ] || cp "$R/pv3.txt" "$RUN/v/pv3-file.txt"
}

v_pv4() {
  INLINE=$(cat "$RUN/inline-native.json") OCDIR="" PLOG="$RUN/plog-PV4" MARK=pv4
  ocb 120 "$RUN/v/pv4-run.out" run --standalone --auto "tracer-v2-pv4-parent start"
}

v_pv5() {
  INLINE=$(cat "$RUN/inline-native.json") OCDIR="" PLOG="$RUN/plog-PV5" MARK=pv5
  # shellcheck disable=SC2086
  (cd "$R" && exec env -i PATH="$TOOL_PATH" TERM=xterm-256color HOME="$H" XDG_CONFIG_HOME="$H/.config" \
    XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" TMPDIR="$RUN/tmp" \
    OPENCODE_DISABLE_AUTOUPDATE=1 OPENCODE_DISABLE_MODELS_FETCH=1 $VNET N2_OC_LOG="$PLOG" N2_MCP_LOG="$RUN/mcp.log" \
    N2_OC_MARK=pv5 N2_OC_SETUP_DELAY_MS=0 OPENCODE_CONFIG_CONTENT="$INLINE" "$OPENCODE_BIN" serve --port 0 --hostname 127.0.0.1 --print-logs \
    >"$RUN/v/pv5-serve.out" 2>&1 </dev/null) &
  SERVE_PID=$!
  _i=0
  while ! grep -q '^server listening on ' "$RUN/v/pv5-serve.out" 2>/dev/null; do
    kill -0 "$SERVE_PID" 2>/dev/null || { echo "opencode serve ended early" >"$RUN/v/PV5.skip"; SERVE_PID=""; return 0; }
    _i=$((_i + 1))
    if [ $_i -ge 300 ]; then
      echo "opencode serve did not start in 30 s" >"$RUN/v/PV5.skip"
      kill_tree "$SERVE_PID"; wait "$SERVE_PID" 2>/dev/null || true; SERVE_PID=""; return 0
    fi
    sleep 0.1
  done
  _url=$(sed -n 's/^server listening on //p' "$RUN/v/pv5-serve.out" | head -1)
  PW=$(sed -n 's/^server password //p' "$RUN/v/pv5-serve.out" | head -1)
  V_PW="$V_PW $PW"
  case "$_url" in http://127.0.0.1:49374*|"") echo "premises: unexpected server URL '$_url'"; exit 1 ;; esac
  [ -n "$PW" ] || { echo "premises: opencode serve printed no password"; exit 1; }
  ocb 120 "$RUN/v/pv5-fail-run.out" run --server "$_url" "tracer-v2-pv5-fail"
  ocb 90 "$RUN/v/pv5-int-run.out" run --server "$_url" --auto "tracer-v2-pv5-interrupt" &
  _bg=$!
  V_BG="$V_BG $_bg"
  if wait_log "$PLOG/calls.jsonl" 'sleep 60' 30; then
    _sid=$(python3 -I -c 'import json, sys
for l in open(sys.argv[1]):
    try:
        c = json.loads(l)
    except ValueError:
        continue
    e = (c.get("data") or {}).get("event") or {}
    if c.get("hook") == "tool.execute.before" and "sleep 60" in json.dumps(e.get("input")):
        print(e.get("sessionID") or "")
        break' "$PLOG/calls.jsonl")
    ocb 30 "$RUN/v/pv5-interrupt.txt" api --server "$_url" session.interrupt --param "sessionID=$_sid"
    _i=0
    while [ $_i -lt 100 ] && ! python3 -I -c 'import json, sys
for l in open(sys.argv[1]):
    try:
        c = json.loads(l)
    except ValueError:
        continue
    d = c.get("data") or {}
    t = str(d.get("type", ""))
    if c.get("hook") == "event" and (d.get("data") or {}).get("sessionID") == sys.argv[2] and t.startswith("session.execution.") and t != "session.execution.started":
        sys.exit(0)
sys.exit(1)' "$PLOG/calls.jsonl" "$_sid"; do
      sleep 0.2; _i=$((_i + 1))
    done
  fi
  kill_tree "$_bg"
  wait "$_bg" 2>/dev/null || true
  bg_waited "$_bg"
  kill "$SERVE_PID" 2>/dev/null || true
  _i=0
  while kill -0 "$SERVE_PID" 2>/dev/null && [ $_i -lt 100 ]; do sleep 0.1; _i=$((_i + 1)); done
  wait "$SERVE_PID" 2>/dev/null || true
  SERVE_PID="" PW=""
}

v_pv8() {
  if ! command -v tmux >/dev/null 2>&1; then
    echo "no tmux tool" >"$RUN/v/PV8.skip"; return 0
  fi
  OCDIR="" PLOG="$RUN/plog-PV8" MARK=pv8
  pane "$RUN/pane-pv8.sh" "$RUN/inline-native.json" --standalone --auto
  tm new-session -d -s pv8 -x 160 -y 45 "/bin/sh '$RUN/pane-pv8.sh'; sleep 2"
  _i=0
  while ! tm capture-pane -p -t pv8 2>/dev/null | grep -q 'ctrl+p'; do _i=$((_i + 1)); [ $_i -lt 150 ] || break; sleep 0.2; done
  sleep 5
  if [ -f "$PLOG/calls.jsonl" ]; then cp "$PLOG/calls.jsonl" "$RUN/v/pv8-before.jsonl"; else : >"$RUN/v/pv8-before.jsonl"; fi
  tm send-keys -t pv8 -l "tracer-v2-pv8-first"
  sleep 0.5
  tm send-keys -t pv8 Enter
  wait_req tracer-v2-pv8-first || true
  sleep 3
  if [ -f "$PLOG/calls.jsonl" ]; then cp "$PLOG/calls.jsonl" "$RUN/v/pv8-after.jsonl"; else : >"$RUN/v/pv8-after.jsonl"; fi
  TP=$(tui_pid)
  [ -z "$TP" ] || kill "$TP" 2>/dev/null || true
  _i=0
  while [ -n "$TP" ] && kill -0 "$TP" 2>/dev/null && [ $_i -lt 100 ]; do sleep 0.1; _i=$((_i + 1)); done
  sleep 2
  tm kill-server 2>/dev/null || true
}

pv probe-config-dir v_probe_config_dir
pv probe-inline-paths v_probe_inline_paths
pv PV1 v_pv1
pv PV2 v_pv2
pv PV6 v_pv6
pv probe-server-socket v_probe_server_socket
pv PV3 v_pv3
pv PV4 v_pv4
pv PV5 v_pv5
pv PV8 v_pv8
pv PV7 v_pv7

stop_mock
if [ -s "$RUN/rec/connect.txt" ]; then
  sed 's/^/premises: note: refused connection to an outside host: /' "$RUN/rec/connect.txt"
fi
v_record || exit 1
oc2_end
sleep 1
own_procs >"$RUN/cap/procs-end-v.txt"
if [ -s "$RUN/cap/procs-end-v.txt" ]; then echo "premises: processes of this run still run:"; cat "$RUN/cap/procs-end-v.txt"; exit 1; fi
cat "$RUN/v-out/v_premises.json"
echo "opencode v done"
