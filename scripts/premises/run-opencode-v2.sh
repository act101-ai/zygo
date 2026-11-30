#!/bin/sh
# P5-33: the OpenCode premises on OpenCode 2.x (docs/roadmap/phase-5-opencode-2-premises.md).
# Writes fixtures/opencode-v2/. run-all.sh does not call this script: zygo supports OpenCode 1.x only
# until the OpenCode 2 track is done, and fixtures/opencode/ stays the 1.x capture.
#
# Isolation (every OpenCode process of this script):
# - env -i with HOME, XDG_CONFIG_HOME, XDG_DATA_HOME, XDG_CACHE_HOME, XDG_STATE_HOME and TMPDIR in
#   the run folder; `opencode debug paths` must name only paths in the run folder, else exit 1.
# - Every command that can reach a server has --standalone (a private server, child of the client)
#   or --server <url of the private `opencode serve --port 0` that this script starts>. No command
#   reaches the shared background service of the user (127.0.0.1:49374 on the "latest" channel);
#   the script never calls upgrade, service, reload or uninstall.
# - Model traffic goes to the mock upstream (mock_upstream.py); the session key is made at run time.
# - The TUI runs in a tmux server of its own (-S <socket in the run folder>, -f /dev/null).
# - At the end the script stops its servers and exits 1 if a process with its run folder as working
#   directory or in its command line still runs (Linux: /proc; elsewhere: ps command lines only).
N2_AGENTS=opencode
. "$(dirname "$0")/lib.sh"
FX="$REPO_DIR/fixtures/opencode-v2"
PROBE="$PREMISES_DIR/opencode/v2_probe.py"
new_run OC2
mkdir -p "$RUN/tmp" "$RUN/sess dir" "$RUN/sse" "$RUN/help" "$RUN/cap" "$RUN/empty-ocdir"
OCDIR="$RUN/ocdir" PLOG="$RUN/plog-s1" MARK=server-env DELAY=0 PW="" INLINE="{}" SERVE_PID=""
# The tmux socket: in a short folder of its own (a socket path has a length limit; the run folder can be long).
TMUX_DIR=$(mktemp -d "${TMPDIR:-/tmp}/oc2tm.XXXXXX")
TMUX_SOCK="$TMUX_DIR/s"
now() { python3 -I -c 'import time; print("%.3f" % time.time())'; }
since() { python3 -I -c 'import sys, time; print("%.1f" % (time.time() - float(sys.argv[1])))' "$1"; }
timing() { echo "$1 $2" >>"$RUN/cap/timing.txt"; }

# oc <args>: OpenCode isolated, in the repo. INLINE, OCDIR, PLOG, MARK, DELAY and PW are read at call time
# (an empty OCDIR: no OPENCODE_CONFIG_DIR; an empty PW: no OPENCODE_PASSWORD).
oc() {
  (cd "$R" && env -i PATH="$TOOL_PATH" TERM=xterm-256color HOME="$H" XDG_CONFIG_HOME="$H/.config" \
    XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" TMPDIR="$RUN/tmp" \
    OPENCODE_DISABLE_AUTOUPDATE=1 N2_OC_LOG="$PLOG" N2_MCP_LOG="$RUN/mcp.log" N2_OC_MARK="$MARK" N2_OC_SETUP_DELAY_MS="$DELAY" \
    ${OCDIR:+OPENCODE_CONFIG_DIR="$OCDIR"} OPENCODE_CONFIG_CONTENT="$INLINE" ${PW:+OPENCODE_PASSWORD="$PW"} "$OPENCODE_BIN" "$@" </dev/null)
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
# own_procs: the processes of this run (working directory or command line in the run folder), mock and tmux left out.
own_procs() {
  for d in /proc/[0-9]*; do
    [ -d "$d" ] || continue
    c=$(readlink "$d/cwd" 2>/dev/null || true)
    case "$c" in "$RUN"*|"$RUNP"*) n=${d#/proc/}; [ "$n" = "$$" ] || ps -o pid=,args= -p "$n" 2>/dev/null || true ;; esac
  done | grep -v 'mock_upstream.py' | grep -v 'tmux' | grep -v ' ps -o ' | grep -v 'run-opencode-v2.sh' || true
}
oc2_end() {
  [ -z "$SERVE_PID" ] || kill "$SERVE_PID" 2>/dev/null || true
  [ ! -S "$TMUX_SOCK" ] || tm kill-server 2>/dev/null || true
  rm -rf "$TMUX_DIR"
}
n2_trap_chain oc2_end

# --- Guards: version and paths -------------------------------------------------------------------
RUNP=$(cd "$RUN" && pwd -P)
VER=$(oc --version)
case "$VER" in *v2.*|2.*) ;; *) echo "premises: run-opencode-v2.sh needs OpenCode 2.x on PATH, found: $VER"; exit 1 ;; esac
oc debug paths >"$RUN/cap/paths.txt"
if awk '{print $2}' "$RUN/cap/paths.txt" | grep -v -e "^$RUN" -e "^$RUNP" | grep -q .; then
  echo "premises: a path of opencode debug paths is outside the run folder:"; cat "$RUN/cap/paths.txt"; exit 1
fi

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

# --- Scripted model replies -----------------------------------------------------------------------
step() { # <prefix> <steps json>
  echo "$2" >"$RUN/steps-$1.json"
  python3 -I "$PREMISES_DIR/steps.py" "$RUN/sse" "$1" "$RUN/rules.json" "$RUN/steps-$1.json"
}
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
# The 1.x probe plugin (a V1 file plugin) beside the V2 one: does a V1 plugin run?
cp "$PREMISES_DIR/opencode/zygo-probe.js" "$OCDIR/plugins/zygo.js"
# The same V2 plugin under another id, for the `plugins` config key of the native-shape run.
sed 's/id: "zygo-probe"/id: "zygo-probe-by-key"/' "$PREMISES_DIR/opencode/zygo-probe-v2/index.js" >"$RUN/plugin-by-key/index.js"
printf -- '---\nname: zygo-probe-skill\ndescription: tracer-v2-skill description\n---\nProbe skill body.\n' >"$OCDIR/skills/zygo-probe-skill/SKILL.md"
printf -- '---\ndescription: tracer-v2-file-agent description\nmode: subagent\n---\ntracer-v2-file-agent-prompt\n' >"$OCDIR/agents/zygo-file-agent.md"
printf -- '---\ndescription: tracer-v2-file-command description\n---\ntracer-v2-file-command body: $ARGUMENTS\n' >"$OCDIR/commands/zygo-file-cmd.md"
cfg() { python3 -I "$PROBE" config "$1" "$MOCK_URL" "$RUN" "$PREMISES_DIR" "$DUMMY_KEY"; }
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
  pane() { # <file> <opencode args>: the pane command, from a file under /bin/sh
    f=$1; shift
    {
      printf "cd '%s' && exec env -i PATH='%s' TERM=xterm-256color HOME='%s' XDG_CONFIG_HOME='%s/.config' XDG_DATA_HOME='%s/.local/share' XDG_CACHE_HOME='%s/.cache' XDG_STATE_HOME='%s/.local/state' TMPDIR='%s/tmp' OPENCODE_DISABLE_AUTOUPDATE=1 N2_OC_LOG='%s' N2_MCP_LOG='%s/mcp.log' N2_OC_MARK=tui-env N2_OC_SETUP_DELAY_MS=0 OPENCODE_CONFIG_DIR='%s' " \
        "$R" "$TOOL_PATH" "$H" "$H" "$H" "$H" "$H" "$RUN" "$PLOG" "$RUN" "$OCDIR"
      printf "OPENCODE_CONFIG_CONTENT=\"\$(cat '%s/inline-tui.json')\" '%s' %s\n" "$RUN" "$OPENCODE_BIN" "$*"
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
  pane "$RUN/pane-1.sh" --standalone --auto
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
  pane "$RUN/pane-2.sh" --standalone "--session=$TSID"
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
echo "opencode-v2 done"
