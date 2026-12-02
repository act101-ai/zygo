#!/bin/sh
# Live checks on the pinned OpenCode 2.x through zygo, mock upstream (node N38; ported to OpenCode 2 by
# OC-10, V§6.5; OC-11 runs it): OC-AUTO, OC-SHAPES, OC-THROW. No key; the mock answers only the dummy
# key. The V2 probe plugin (opencode/zygo-probe-v2) sits in the user config folder
# $H/.config/opencode/plugins/zygo-probe/ (zygo sets no OPENCODE_CONFIG_DIR, V§6.1.4; premise
# probe-config-dir holds) and appends each hook call to $RUN/plugin-log/calls.jsonl.
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
pinned_agents
LIVE_VER=$LIVE_OC_VER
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
  LIVE_VARS="N2_OC_LOG=$RUN/plugin-log"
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

live_done "$FX"
