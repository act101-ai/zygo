#!/bin/sh
# Live checks on the pinned OpenCode 2.x through zygo, mock upstream (node N38; ported to OpenCode 2 by
# OC-10, V§6.5; OC-11 runs it): OC-AUTO, OC-SHAPES, OC-THROW. No key; the mock answers only the dummy
# key. The V2 probe plugin (opencode/zygo-probe-v2) sits in the user config folder
# $H/.config/opencode/plugins/zygo-probe/ (zygo sets no OPENCODE_CONFIG_DIR, V§6.1.4; premise
# probe-config-dir holds) and appends each hook call to $RUN/plugin-log/calls.jsonl.
# OC-11 adds OC-PARSE (the D61 w and cc parser readings) and OC2-LIVE (V§13 item 21, steps a to f, in a
# workspace on a private tmux server; record fixtures/opencode/live/run-2x.json). Only OpenCode is needed
# (N2_AGENTS).
N2_AGENTS=opencode
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
_oc_v=$("$OPENCODE_BIN" --version 2>/dev/null || true)
LIVE_OC_VER=$(agent_ver "$_oc_v")
agent_ok "$LIVE_OC_VER" "$PIN_OC" || {
  echo "live: opencode is $(agent_show "$_oc_v"); the minimum is $PIN_OC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }
LIVE_VER=$LIVE_OC_VER
# Every part: no models.dev fetch, no zygo update check.
BASEV="OPENCODE_DISABLE_MODELS_FETCH=1 ZYGO_NO_UPDATE_CHECK=1"
FX="$REPO_DIR/fixtures/opencode/live"
mkdir -p "$FX"
TX='"extra": {"body": "\"tools\": \\[\\{"}'

steps() {
  mkdir -p "$RUN/sse"
  printf '%s\n' "$2" >"$RUN/steps-$1.json"
  python3 -I "$PREMISES_DIR/steps.py" "$RUN/sse" "$1" "$RUN/rules.json" "$RUN/steps-$1.json"
}
oc_run() { # <name>: a run with the V2 probe plugin in the user config folder
  live_run "$1"
  mkdir -p "$H/.config/opencode/plugins"
  cp -R "$PREMISES_DIR/opencode/zygo-probe-v2" "$H/.config/opencode/plugins/zygo-probe"
  LIVE_VARS="$BASEV N2_OC_LOG=$RUN/plugin-log"
}
probe_loaded() {
  grep -q '"hook":"setup.start"' "$RUN/plugin-log/calls.jsonl" 2>/dev/null && return 0
  result OC-SHAPES fail "probe plugin not loaded from the user config folder"
  exit 1
}
# hook_event <hook> <tool>: the event of the first call of <hook> (tool.execute.before or
# tool.execute.after) for <tool>, from the probe log; nothing when there is none.
hook_event() {
  jq -c --arg h "$1" --arg t "$2" 'select(.hook == $h and .data.event.tool == $t) | .data.event' \
    "$RUN/plugin-log/calls.jsonl" 2>/dev/null | sed -n '1p'
}

# OC-AUTO: zygo opencode --yolo gives `run --standalone --auto` (V§6.3.3, V§13 item 11).
# The run parts (OC-AUTO, OC-SHAPES, OC-THROW) stop after 120 s.
LIVE_TIMEOUT=120
oc_run ocauto
start_mock; mock_config "$RUN/zygo.toml"
rc=0
run_zygo opencode --yolo -- run "tracer-ocauto say hi" </dev/null >"$RUN/out.txt" 2>"$RUN/err.txt" || rc=$?
stop_mock
{ echo "exit $rc"; echo "stderr:"; cat "$RUN/err.txt"; } >"$RUN/oc-auto.txt"
scrub "$RUN/oc-auto.txt" >"$FX/oc-auto.txt"
n=$(body_has 'tracer-ocauto' "$RUN"/rec/[0-9]*.json | wc -l | tr -d ' ')
if [ "$rc" -eq 0 ] && [ "$n" -gt 0 ]; then r=pass; else r=fail; fi
result OC-AUTO "$r" "opencode --auto run …: exit $rc, $n request(s) with the prompt"

# OC-SHAPES: the execute.before/after events of six tools (V2 names; write and edit take `path`, PV3).
# OC-SHAPES and OC-THROW pass --auto after the run subcommand and run as role code (zygo denies edit
# to the main role, so write and edit would not exist).
oc_run ocshapes
python3 -I "$PREMISES_DIR/make_files.py" "$R/files"
start_web "$R/files"
LIVE_VARS="$LIVE_VARS NODE_EXTRA_CA_CERTS=$WEB_CA"
steps ocs '{"trigger": "tracer-ocshapes go", '"$TX"', "steps": [
  {"tool": "read", "input": {"filePath": "'"$R"'/files/README.txt"}},
  {"tool": "grep", "input": {"pattern": "tracer"}},
  {"tool": "glob", "input": {"pattern": "**/*.txt"}},
  {"tool": "webfetch", "input": {"url": "'"$WEB_URL"'/page.html", "format": "text"}},
  {"tool": "write", "input": {"path": "'"$R"'/new.txt", "content": "tracer write"}},
  {"tool": "edit", "input": {"path": "'"$R"'/new.txt", "oldString": "tracer write", "newString": "tracer edited"}},
  {"text": "ocshapes done"}]}'
start_mock "$RUN/rules.json"; mock_config "$RUN/zygo.toml"
run_zygo opencode -- run --auto -m zygo/code "tracer-ocshapes go" </dev/null >"$RUN/out.txt" 2>"$RUN/err.txt" || true
stop_mock; stop_web
probe_loaded
missing=""
for t in read grep glob webfetch write edit; do
  for w in before after; do
    f="$RUN/tool.execute.$w-$t.json"
    hook_event "tool.execute.$w" "$t" >"$f"
    if [ -s "$f" ]; then scrub "$f" >"$FX/tool.execute.$w-$t.json"; else missing="$missing $w-$t"; fi
  done
done
keys() { [ -s "$RUN/tool.execute.before-$1.json" ] && jq -c '.input | keys' "$RUN/tool.execute.before-$1.json" || echo none; }
wf=$(jq -r '.result.output.output // .result.error // "" | tostring | .[0:60]' "$RUN/tool.execute.after-webfetch.json" 2>/dev/null || echo none)
if [ -z "$missing" ]; then r=pass; else r=fail; fi
result OC-SHAPES "$r" "missing:${missing:- none}; edit args $(keys edit); write args $(keys write); webfetch after: $wf"

# OC-THROW: the redaction guard's deny, thrown in tool.execute.before, blocks a write.
oc_run octhrow
steps oct '{"trigger": "tracer-octhrow go", '"$TX"', "steps": [
  {"tool": "write", "input": {"path": "'"$R"'/deny.txt", "content": "[REDACTED:live]"}},
  {"text": "octhrow done"}]}'
start_mock "$RUN/rules.json"; mock_config "$RUN/zygo.toml"
run_zygo opencode -- run --auto -m zygo/code "tracer-octhrow go" </dev/null >"$RUN/out.txt" 2>"$RUN/err.txt" || true
stop_mock
f=$(body_has 'toolu_oct_00_write' "$RUN"/rec/[0-9]*.json | tail -n 1)
denied=""
if [ -n "$f" ]; then
  jq '.body.messages[-1]' "$f" >"$RUN/oc-throw.json"
  scrub "$RUN/oc-throw.json" >"$FX/oc-throw.json"
  grep -q 'marks a secret zygo removed' "$RUN/oc-throw.json" && denied=yes
fi
if [ ! -e "$R/deny.txt" ] && [ -n "$denied" ]; then r=pass; else r=fail; fi
result OC-THROW "$r" "deny.txt exists: $([ -e "$R/deny.txt" ] && echo yes || echo no); deny text in the next request: ${denied:-no}"

# code_config <file>: mock_config, then a second model live-mock-code at the mock for the role code (the
# usage row of a code request names it).
code_config() {
  mock_config "$1"
  cat >>"$1" <<T
[[model]]
id = "live-mock-code"

  [model.facts]
  reasoning = "switchable"
  reasoning_default_on = true
  effort_levels = ["low", "medium", "high", "xhigh", "max"]
  max_output_tokens = 128000
  context_window = 1000000
  sampling = false
  vision = true
  structured_output = "native"
  forced_tool_choice = true
  verified_on = 2026-11-18
  source = "scripts/premises/live-opencode.sh: mock upstream"

  [[model.route]]
  provider = "mock"
  upstream_model = "live-mock-code"

T
  sed '/^\[role\.code\]$/{n;s/"live-mock"/"live-mock-code"/;}' "$1" >"$1.new"
  mv "$1.new" "$1"
}
# req_info <text>: "<model><TAB><last user text>" of the last recorded request with a tools list whose
# body holds <text>; nothing when none.
req_info() {
  python3 -I - "$1" "$RUN"/rec/[0-9]*.json <<'PY'
import json, sys
m, out = sys.argv[1], ""
for f in sorted(sys.argv[2:]):
    try:
        b = json.load(open(f)).get("body")
    except (OSError, ValueError, AttributeError):
        continue
    if not isinstance(b, dict) or not b.get("tools") or m not in json.dumps(b, ensure_ascii=False):
        continue
    users = [x for x in b.get("messages", []) if isinstance(x, dict) and x.get("role") == "user"]
    if not users:
        continue
    c = users[-1].get("content")
    t = c if isinstance(c, str) else " ".join(p.get("text", "") for p in c or [] if isinstance(p, dict) and p.get("type") == "text")
    out = "%s\t%s" % (b.get("model", ""), " ".join(t.split()))
print(out)
PY
}
# first_err <file>: OpenCode's own error line (the line after an ERROR or ERRORS heading); else its first line that says
# something (no blank line, no heading, no "plugin <name>: <x> not found" line of a marketplace plugin), blanks and colour
# codes removed. A zygo warning line (a plugin that needs approval) comes before the error and is not the error.
first_err() {
  _fe=$(sed 's/\x1b\[[0-9;]*m//g; s/^[[:space:]]*//' "$1" | sed -n '/^ERRORS\{0,1\}$/{n;p;q;}' | cut -c1-160)
  [ -z "$_fe" ] || { echo "$_fe"; return; }
  sed 's/\x1b\[[0-9;]*m//g; s/^[[:space:]]*//' "$1" | sed -n '/^$/d; /^ERRORS\{0,1\}$/d; /^plugin [^ ]*: .* not found$/d; p' | sed -n '1p' | cut -c1-160
}

# OC-PARSE: the OpenCode 2.4.3 parser readings that D61 (w), (z), (cc) assume (D69 o; D61 t has no probe here). Each call
# stops after 20 s. A reading that differs from D61 is recorded as it is (a backlog line, not a fix here).
live_run ocparse
LIVE_VARS=$BASEV LIVE_TIMEOUT=20
start_mock; code_config "$RUN/zygo.toml"
P="$RUN/oc-parse.txt"
: >"$P"
# P1 (z): `--auto false`: false is the value of --auto (the prompt is "tracer-parse-bool").
rc=0; run_zygo opencode -- run --auto false "tracer-parse-bool" </dev/null >"$RUN/p1.out" 2>"$RUN/p1.err" || rc=$?
i=$(req_info tracer-parse-bool); t=${i#*"	"}
case "$t" in "tracer-parse-bool") p1=value ;; *"false tracer-parse-bool"*) p1=positional ;; *) p1="no request (exit $rc: $(first_err "$RUN/p1.err"))" ;; esac
echo "P1 run --auto false \"tracer-parse-bool\": exit $rc; prompt: ${t:-none}; reading: false is $p1" >>"$P"
# P2 (cc): an unknown flag takes the next word (the prompt is "tracer-parse-unknown").
rc=0; run_zygo opencode -- run --tracer-x val "tracer-parse-unknown" </dev/null >"$RUN/p2.out" 2>"$RUN/p2.err" || rc=$?
i=$(req_info tracer-parse-unknown); t=${i#*"	"}
case "$t" in "tracer-parse-unknown") p2=value ;; *"val tracer-parse-unknown"*) p2=positional ;; *) p2="no request (exit $rc: $(first_err "$RUN/p2.err"))" ;; esac
echo "P2 run --tracer-x val \"tracer-parse-unknown\": exit $rc; prompt: ${t:-none}; reading: val is $p2" >>"$P"
# P3 (w): the cluster -m<v> is --model <v> (the request goes to live-mock-code, the role code).
rc=0; run_zygo opencode -- run -mzygo/code "tracer-parse-cluster" </dev/null >"$RUN/p3.out" 2>"$RUN/p3.err" || rc=$?
i=$(req_info tracer-parse-cluster); p3=${i%%"	"*}
echo "P3 run -mzygo/code \"tracer-parse-cluster\": exit $rc; model of the request: ${p3:-none (exit $rc: $(first_err "$RUN/p3.err"))}" >>"$P"
# P4 (w): the config of the session, with its agents entries that hold only a model, is accepted.
rc=0; run_zygo opencode -- debug config </dev/null >"$RUN/dc.json" 2>"$RUN/p4.err" || rc=$?
# The output is a list of the config sources; the agents entries are in the one that has "agent" or "agents".
p4=$(jq -c '[.. | objects | select(has("agent") or has("agents")) | (.agent // .agents) | {build: .build, title: .title}] | .[0] // "no agent entries"' "$RUN/dc.json" 2>/dev/null || echo "not JSON")
echo "P4 debug config: exit $rc; $p4; stderr: $(first_err "$RUN/p4.err")" >>"$P"
# P5 and P6 (w, [phase5:96]): a TUI launch with -m<v>, and with a --model that has no value, raw (no zygo, so
# zygo removes no flag) and with no user plugin in the config folder: the error line is OpenCode's own. No terminal.
raw_row() { # <label> <args...>: the exit code and the error line (the line after the ERROR heading) of a raw call
  l=$1; shift
  rc=0; live_exec "$OPENCODE_BIN" "$@" </dev/null >"$RUN/raw.out" 2>&1 || rc=$?
  e=$(sed 's/\x1b\[[0-9;]*m//g; s/^[[:space:]]*//' "$RUN/raw.out" | sed -n '/^ERRORS\{0,1\}$/{n;p;q;}' | cut -c1-160)
  if [ "$rc" -eq 124 ]; then e="ran to the bound (accepted)"; fi
  echo "$l args=$*; exit $rc; reading: ${e:-no error line}" >>"$P"
}
raw_row P5 -mzygo/code
raw_row P6 --model
# P9 and P10 (OP-2): `-m=<v>` for run (through zygo: the model of the request) and for the TUI (raw); `--auto --auto`
# for run (through zygo: the prompt reaches the mock when the flag is accepted twice).
rc=0; run_zygo opencode -- run -m=zygo/code "tracer-parse-eq" </dev/null >"$RUN/p9.out" 2>"$RUN/p9.err" || rc=$?
i=$(req_info tracer-parse-eq); p9=${i%%"	"*}
echo "P9 args=run -m=zygo/code; exit $rc; reading: model of the request ${p9:-none (exit $rc: $(first_err "$RUN/p9.err"))}" >>"$P"
raw_row P9 -m=zygo/code
rc=0; run_zygo opencode -- run --auto --auto "tracer-parse-twice" </dev/null >"$RUN/p10.out" 2>"$RUN/p10.err" || rc=$?
i=$(req_info tracer-parse-twice); t=${i#*"	"}
echo "P10 args=run --auto --auto; exit $rc; reading: prompt ${t:-none (exit $rc: $(first_err "$RUN/p10.err"))}" >>"$P"
# P11 (OP-2): the TUI forms of --standalone that are not a bare flag (raw; the TUI runs to the bound when it accepts them).
raw_row P11 --standalone=false
raw_row P11 --standalone false
raw_row P11 --no-standalone
stop_mock
# P7 (cc): which help an unknown root flag before `service` gives; only --help runs, so the service is not
# reached. Line 2 of each help text names it (line 1 is DESCRIPTION in both).
root_l=$(sed -n '2p' "$REPO_DIR/fixtures/opencode/help/opencode.txt" | sed 's/^ *//')
svc_l=$(sed -n '2p' "$REPO_DIR/fixtures/opencode/help/service.txt" | sed 's/^ *//')
help_of() {
  live_exec "$OPENCODE_BIN" "$@" </dev/null >"$RUN/p7.out" 2>&1 || true
  if grep -qF -- "$root_l" "$RUN/p7.out"; then echo root; elif grep -qF -- "$svc_l" "$RUN/p7.out"; then echo service; else echo "neither ($(first_err "$RUN/p7.out"))"; fi
}
p7a=$(help_of --pure service --help)
p7b=$(help_of -m service --help)
echo "P7 --pure service --help: $p7a help; -m service --help: $p7b help" >>"$P"
# P8 ([phase5:212]): which command the walk of `subcommand` finds; only --help runs. A flag before the word that names a
# command takes no word, except a root value flag (`--session`, `-s`, `--log-level`, ...) and a boolean before `true`.
help_reading() {
  live_exec "$OPENCODE_BIN" "$@" </dev/null >"$RUN/p8.out" 2>&1 || true
  # The root help lists each command name with its text, so the root help is tested first.
  if grep -qF -- "$root_l" "$RUN/p8.out"; then echo "root help"; return; fi
  for c in service pair; do
    if grep -qF -- "$(sed -n '2p' "$REPO_DIR/fixtures/opencode/help/$c.txt" | sed 's/^ *//')" "$RUN/p8.out"; then echo "$c help"; return; fi
  done
  echo "neither ($(first_err "$RUN/p8.out"))"
}
for f in "--session service --help" "--pure X service --help" "-xs pair --help" "X service --help" \
  "--model X pair --help" "--print-logs true pair --help" "--print-logs X pair --help" "--log-level pair --help" \
  "--log-level debug pair --help" "--session X service --help"; do
  # shellcheck disable=SC2086
  echo "P8 args=$f; reading: $(help_reading $f)" >>"$P"
done
# P12 ([phase5:80]): where --standalone goes after a group; the group alone prints its help.
for f in "machine --standalone list" "machine list --standalone" "session --standalone list" "session list --standalone" \
  "auth --standalone list" "auth list --standalone" "machine --standalone" "session --standalone" "auth --standalone"; do
  rc=0
  # shellcheck disable=SC2086
  live_exec "$OPENCODE_BIN" $f </dev/null >"$RUN/p12.out" 2>&1 || rc=$?
  e=$(sed 's/\x1b\[[0-9;]*m//g' "$RUN/p12.out" | sed -n '/--standalone starts a server/p' | cut -c1-160)
  echo "P12 args=$f; exit $rc; reading: ${e:-no refusal line}" >>"$P"
done
LIVE_TIMEOUT=
scrub "$P" >"$FX/oc-parse.txt"
if [ "$p1" = value ] && [ "$p2" = value ] && [ "$p3" = live-mock-code ] && [ "$p4" != "not JSON" ] && [ "$p4" != '"no agent entries"' ] && [ "$p7a" = service ] && [ "$p7b" = service ]; then
  r=pass
else
  r=fail
fi
result OC-PARSE "$r" "P1 false is $p1; P2 val is $p2; P3 model ${p3:-none}; P4 debug config $([ "$p4" = "not JSON" ] && echo 'not JSON' || echo JSON); P5, P6 recorded; P7 $p7a, $p7b help"

# OC2-LIVE (V§13 item 21): steps a to f in a workspace (loadout oc21: one shell pane) on a private tmux
# server; zygo opencode is started by hand in that pane (AU9). Record fixtures/opencode/live/run-2x.json.
command -v tmux >/dev/null 2>&1 || { echo "live: OC2-LIVE needs tmux"; exit 1; }
live_run oc21
C41=$(seq 1 41 | sed 's/^/l/; s/$/\\n/' | tr -d '\n')
steps b '{"trigger": "tracer-oc21-b say", '"$TX"', "steps": [{"text": "tracer-oc21-b-reply"}]}'
steps c '{"trigger": "tracer-oc21-c go", '"$TX"', "steps": [
  {"tool": "write", "input": {"path": "'"$R"'/big.txt", "content": "'"$C41"'"}},
  {"text": "tracer-oc21-c-done"}]}'
steps d '{"trigger": "tracer-oc21-d go", '"$TX"', "steps": [
  {"tool": "subagent", "input": {"agent": "zygo-code", "description": "oc21 child", "prompt": "tracer-oc21-d-child"}},
  {"text": "tracer-oc21-d-done"}]}'
steps dc '{"trigger": "tracer-oc21-d-child", '"$TX"', "steps": [{"text": "tracer-oc21-d-child-reply"}]}'
steps e '{"trigger": "tracer-oc21-e go", '"$TX"', "steps": [{"text": "tracer-oc21-e-reply"}]}'
steps f '{"trigger": "tracer-oc21-f go", '"$TX"', "steps": [{"text": "tracer-oc21-f-reply"}]}'
start_mock "$RUN/rules.json"; code_config "$RUN/zygo.toml"
cat >>"$RUN/zygo.toml" <<'T'
[workspace]
drain_timeout = "60s"

[loadout.oc21]
[[loadout.oc21.window]]
name = "oc"
[[loadout.oc21.window.pane]]
kind = "shell"
T
# The private tmux server: tmux's own socket choice under TMUX_TMPDIR (zygo up with no $TMUX, up.rs D18).
TMUX_DIR=$(mktemp -d "${TMPDIR:-/tmp}/oc11tm.XXXXXX")
tm() { env -u TMUX TMUX_TMPDIR="$TMUX_DIR" tmux "$@"; }
oc21_end() { tm kill-server 2>/dev/null || true; rm -rf "$TMUX_DIR"; }
n2_trap_chain oc21_end
LIVE_VARS="$BASEV TMUX_TMPDIR=$TMUX_DIR SHELL=/bin/sh" LIVE_TIMEOUT=90
TS=zygo-repo
wait_text() { # <fixed text> <seconds>: poll the pane every 0.5 s
  i=0
  until tm capture-pane -p -t "=$TS:" 2>/dev/null | grep -qF -- "$1"; do
    i=$((i + 1)); [ $i -lt $(($2 * 2)) ] || return 1
    sleep 0.5
  done
}
wait_req() { # <text> <seconds>: until a recorded request holds the text
  i=0
  while ! grep -lF -- "$1" "$RUN"/rec/[0-9]*.json >/dev/null 2>&1; do
    i=$((i + 1)); [ $i -lt $(($2 * 2)) ] || return 1
    check_abort; sleep 0.5
  done
}
send() { tm send-keys -t "=$TS:" -l "$1"; sleep 0.5; tm send-keys -t "=$TS:" Enter; }
pane() { tm capture-pane -p -t "=$TS:" 2>/dev/null || echo "(no pane)"; }
pub() { scrub "$RUN/$1" >"$FX/run-2x-$1"; }   # <file in $RUN>: the evidence fixture run-2x-<file>
newer() { find "$RUN/rec" -name '[0-9]*.json' -newer "$1" | sort; }   # the requests recorded after <mark file>
: >"$RUN/steps.jsonl"
S_ALL=""
step() { # <id> <pass|fail> <mark> <evidence files of $FX without the run-2x- prefix...>
  _id=$1 _r=$2 _m=$3; shift 3
  _ev='[]'
  for _e in "$@"; do _ev=$(printf '%s' "$_ev" | jq -c --arg p "fixtures/opencode/live/run-2x-$_e" '. + [$p]'); done
  jq -nc --arg id "$_id" --arg result "$_r" --arg mark "$_m" --argjson evidence "$_ev" \
    '{id: $id, result: $result, mark: $mark, evidence: $evidence}' >>"$RUN/steps.jsonl"
  S_ALL="$S_ALL $_id=$_r"
}
usage_text() { run_zygo usage --session "$SID" >"$RUN/$1" 2>&1 || true; }

ok=1
run_zygo up --loadout oc21 --no-attach >"$RUN/up-1.txt" 2>&1 || ok=0
TS=$(tm list-sessions -F '#{session_name}' 2>/dev/null | sed -n '1p')
TS=${TS:-zygo-repo}
if [ "$ok" = 1 ]; then
  send "'$ZYGO_BIN' opencode"
  wait_text ctrl+p 40 || ok=0
fi
sleep 1
# a: zygo opencode starts the TUI; zygo status in a second shell shows the session.
SID=$(ls -t "$H/.cache/zygo/sessions" 2>/dev/null | sed -n '1p')
_lv=$LIVE_VARS
# The CLI finds the session from ZYGO_SESSION_DIR (SessionDir::from_env); ZYGO_SESSION gives its id.
LIVE_VARS="$LIVE_VARS ZYGO_SESSION=$SID ZYGO_SESSION_DIR=$H/.cache/zygo/sessions/$SID"
run_zygo status >"$RUN/a-status.txt" 2>&1 || true
LIVE_VARS=$_lv
{ echo "--- zygo up ---"; cat "$RUN/up-1.txt"; echo "--- pane ---"; pane; } >>"$RUN/a-status.txt"
pub a-status.txt
if [ "$ok" = 1 ] && [ -n "$SID" ] && grep -qx "session: $SID" "$RUN/a-status.txt"; then
  step a pass "session: $SID" a-status.txt
else
  step a fail "the TUI ($([ "$ok" = 1 ] && echo started || echo 'not started: no ctrl+p in 40 s')) or the line session: <id> in zygo status is missing" a-status.txt
  ok=0
fi
# b: a prompt gets the mock reply; zygo usage counts the request.
if [ "$ok" = 1 ]; then
  wb=1
  send "tracer-oc21-b say hi"
  wait_req "tracer-oc21-b say" 30 && wait_text tracer-oc21-b-reply 30 || wb=0
  sleep 2
  usage_text b-usage.txt
  { echo "--- pane ---"; pane; } >>"$RUN/b-usage.txt"
  pub b-usage.txt
  n=$(sed -n 's/^requests: \([0-9]*\)$/\1/p' "$RUN/b-usage.txt")
  if [ "$wb" = 1 ] && [ "${n:-0}" -ge 1 ]; then
    step b pass "requests: $n" b-usage.txt
  else
    step b fail "reply in the pane: $([ "$wb" = 1 ] && echo yes || echo no); requests: ${n:-none}" b-usage.txt
  fi
else
  step b fail "not reached: step a failed" a-status.txt
fi
# c: a lead edit of 41 new lines is refused with the T1 text. The limit applies only during an execute run (L§6.12),
# and OpenCode has no hook that starts one, so the step writes the run record.
if [ "$ok" = 1 ]; then
  printf '{"skill":"execute-work","started":0}' >"$H/.cache/zygo/sessions/$SID/execute-run.json"
  send "tracer-oc21-c go"
  wait_text tracer-oc21-c-done 40 || true
  f=$(body_has 'toolu_c_00_write' "$RUN"/rec/[0-9]*.json | sed -n '$p')
  if [ -n "$f" ]; then jq '.body.messages[-1]' "$f" >"$RUN/c-request.json"; else { echo "no request after the write"; echo "--- pane ---"; pane; } >"$RUN/c-request.json"; fi
  pub c-request.json
  m=$(grep -o 'zygo: this edit is above the lead edit limit[^(]*([^)]*)' "$RUN/c-request.json" | sed -n '1p' || true)
  if [ ! -e "$R/big.txt" ] && [ -n "$m" ] && grep -q 'would be 41 changed lines (limit 40)' "$RUN/c-request.json"; then
    step c pass "$m" c-request.json
  else
    step c fail "big.txt exists: $([ -e "$R/big.txt" ] && echo yes || echo no); T1 text: ${m:-none}" c-request.json
  fi
else
  step c fail "not reached: step a failed" a-status.txt
fi
# d: a subagent of the role code runs on its model; zygo usage shows the row.
if [ "$ok" = 1 ]; then
  send "tracer-oc21-d go"
  # The 2.x pane shows the subagent as "↳ Zygo-Code finished · <description>", not the reply text after it.
  wait_text 'Zygo-Code finished' 60 || true
  sleep 2
  usage_text d-usage.txt
  usage_rows "$RUN/d-usage.json" >/dev/null
  { echo "--- usage rows (role_served, model) ---"; jq -c '.[] | [.role_served, .model]' "$RUN/d-usage.json" 2>/dev/null || true; echo "--- pane ---"; pane; } >>"$RUN/d-usage.txt"
  pub d-usage.txt
  m=$(grep '^  code live-mock-code: ' "$RUN/d-usage.txt" | sed -n '1p' || true)
  if jq -e 'any(.[]; .role_served == "code" and .model == "live-mock-code")' "$RUN/d-usage.json" >/dev/null 2>&1 && [ -n "$m" ]; then
    step d pass "$m" d-usage.txt
  else
    step d fail "no usage row of role code on live-mock-code" d-usage.txt
  fi
else
  step d fail "not reached: step a failed" a-status.txt
fi
# e: a mail to the member reaches the next model request as the mail line; the pane text is recorded.
TUI=""
if [ "$ok" = 1 ]; then
  run_zygo mail ls >"$RUN/e-ls.txt" 2>&1 || true
  key=$(awk '$1 != "mail" && $1 != "no" && NF == 3 { print $1; exit }' "$RUN/e-ls.txt")
  key=${key:-all}
  touch "$RUN/e-mark"
  printf 'tracer-oc21-mail\n' | live_exec "$ZYGO_BIN" mail send "$key" --subject oc21 - >"$RUN/e-send.txt" 2>&1 || true
  sleep 2
  send "tracer-oc21-e go"
  wait_text tracer-oc21-e-reply 40 || true
  sleep 2
  pane >"$RUN/e-tui.txt"
  pub e-tui.txt
  # shellcheck disable=SC2046
  f=$(body_has 'new messages; read them with mail_read' $(newer "$RUN/e-mark") | sed -n '$p')
  if [ -n "$f" ]; then
    jq '[.body.messages[] | select(tostring | test("new messages; read them with mail_read"))]' "$f" >"$RUN/e-request.json"
  else
    { echo "no request with the mail line after the send (mail ls, then send):"; cat "$RUN/e-ls.txt" "$RUN/e-send.txt"; } >"$RUN/e-request.json"
  fi
  pub e-request.json
  m=$(grep -o 'zygo: 1 new messages; read them with mail_read' "$RUN/e-request.json" | sed -n '1p' || true)
  l=$(grep -F 'new messages' "$RUN/e-tui.txt" | sed -n '1p' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//' || true)
  # The synthetic message shows in the pane by its description "zygo mail" (opencode-plugin.js), not by its text.
  d=$(grep -F 'zygo mail' "$RUN/e-tui.txt" | sed -n '1p' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//' || true)
  if [ -n "$l" ]; then
    TUI="shown in the pane: $l"
  elif [ -n "$d" ]; then
    TUI="shown as one line \"$d\" (the synthetic message's description) before the turn; its text is not shown"
  else
    TUI="not shown in the pane text; the line is in the request only"
  fi
  if [ -n "$m" ]; then step e pass "$m" e-request.json e-tui.txt; else step e fail "no request after the send holds the mail line" e-request.json e-tui.txt; fi
  cp "$H/.cache/zygo/sessions/$SID/session.log" "$RUN/session-1.log" 2>/dev/null || echo "(no session.log)" >"$RUN/session-1.log"
else
  step e fail "not reached: step a failed" a-status.txt
  cp "$H/.cache/zygo/sessions/$SID/session.log" "$RUN/session-1.log" 2>/dev/null || echo "(no session.log)" >"$RUN/session-1.log"
fi
# f: zygo down ends the member; a second zygo up resumes the conversation.
if [ "$ok" = 1 ]; then
  drc=0; run_zygo down >"$RUN/f-down.txt" 2>&1 || drc=$?
  echo "exit $drc" >>"$RUN/f-down.txt"
  gone=no i=0
  while [ $i -lt 140 ]; do tm has-session -t "=$TS" 2>/dev/null || { gone=yes; break; }; i=$((i + 1)); sleep 0.5; done
  echo "session gone before the second up: $gone" >>"$RUN/f-down.txt"
  run_zygo ls >>"$RUN/f-down.txt" 2>&1 || true
  run_zygo up --no-attach >"$RUN/up-2.txt" 2>&1 || true
  { echo "--- second zygo up ---"; cat "$RUN/up-2.txt"; } >>"$RUN/f-down.txt"
  pub f-down.txt
  wait_text ctrl+p 40 || true
  sleep 2
  pane >"$RUN/f-tui.txt"
  pub f-tui.txt
  touch "$RUN/f-mark"
  send "tracer-oc21-f go"
  wait_req "tracer-oc21-f go" 30 || true
  # shellcheck disable=SC2046
  f=$(body_has 'tracer-oc21-f go' $(newer "$RUN/f-mark") | sed -n '1p')
  if [ -n "$f" ]; then
    jq '[.body.messages[] | select(.role == "user") | .content | if type == "string" then . else (map(.text? // empty) | join(" ")) end]' "$f" >"$RUN/f-request.json"
  else
    echo "no request with tracer-oc21-f go after the second up" >"$RUN/f-request.json"
  fi
  pub f-request.json
  if [ "$drc" = 0 ] && [ "$gone" = yes ] && grep -q 'tracer-oc21-b say' "$RUN/f-request.json"; then
    step f pass "resumed: the first request after up holds tracer-oc21-b" f-down.txt f-request.json f-tui.txt
  else
    step f fail "down exit $drc; session gone: $gone; the request after up holds tracer-oc21-b: $(grep -q 'tracer-oc21-b say' "$RUN/f-request.json" && echo yes || echo no)" f-down.txt f-request.json f-tui.txt
  fi
  S2=$(ls -t "$H/.cache/zygo/sessions" 2>/dev/null | grep -vx "$SID" | sed -n '1p' || true)
  cp "$H/.cache/zygo/sessions/${S2:-$SID}/session.log" "$RUN/session-2.log" 2>/dev/null || echo "(no session.log)" >"$RUN/session-2.log"
  run_zygo down >"$RUN/f-down-2.txt" 2>&1 || true
else
  step f fail "not reached: step a failed" a-status.txt
  echo "(not reached)" >"$RUN/session-2.log"
fi
LIVE_TIMEOUT=
stop_mock
tm kill-server 2>/dev/null || true
r=pass
case "$S_ALL" in *=fail*) r=fail ;; esac
result OC2-LIVE "$r" "$(echo $S_ALL)"
{ cat "$RUN/session-1.log"; echo "--- after zygo up (resume) ---"; cat "$RUN/session-2.log"; echo "--- LIVE lines ---"; grep '^LIVE ' "$N2_SCRATCH/results.txt" || true; } >"$RUN/session.txt"
scrub "$RUN/session.txt" >"$FX/run-2x-session.txt"
jq -s --arg v "$LIVE_OC_VER" --arg tui "$TUI" '{opencode: $v, steps: (map({key: .id, value: (del(.id))}) | from_entries)} | .steps.e.tui = $tui' \
  "$RUN/steps.jsonl" >"$RUN/run-2x.json"
scrub "$RUN/run-2x.json" >"$FX/run-2x.json"

live_done "$FX"
