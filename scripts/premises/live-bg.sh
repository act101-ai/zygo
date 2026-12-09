#!/bin/sh
# Live premise BG-PERM (node BG-1; session text spec T§19.2 item 1, T§19.4; backlog [plugin-host:163] and
# [plugin-host:165]): what Claude Code does with the permission decision of a Bash call that a PreToolUse hook
# rewrites to "<mark line>\n<original>", and what a subagent's SubagentStop payload lists for a foreground call
# that Claude Code moves to the background by itself (past its time limit).
# Usage: sh scripts/premises/live-bg.sh [perm|probe|shell]   (no argument: all three parts)
#   perm  (Claude Code, print mode, no bypass): the call `echo hello` in three rule sets (allow `Bash(echo:*)`;
#     no rule; deny `Bash(echo:*)`), as the original and rewritten, with no session rule and with each form of the
#     session allow rule for the mark line (quoted path with a space, quoted path, unquoted path, quoted path with
#     parentheses). Writes fixtures/claude-code/bg/perm.json.
#   probe (Claude Code, print mode, no bypass): with only the session rule `Bash('<zygo>' bg-mark:*)`, calls that
#     add a redirect, `$(...)`, a backquote form, `;`, `&&` or a pipe to the mark line. A call that runs with no
#     prompt shows a hole in the rule. Writes fixtures/claude-code/bg/probe.json.
#   shell (Claude Code, a subagent, bypass mode): one foreground Bash call with a 2 s time limit and `perl -e "sleep 40"`; the
#     subagent ends its turn after Claude Code moved the call to the background. Writes
#     fixtures/claude-code/hooks/SubagentStop-sub-shell.json (first SubagentStop with a shell entry).
# The "zygo" of the mark line is a stub program that does nothing, so no zygo build is needed.
# Run by hand only, with claude on PATH; never from a test or CI. What this run does to the machine: a temporary
# HOME and config folder in the scratch folder, the dummy key and the mock upstream of lib.sh; no login is read,
# no model request leaves the machine, nothing under the real HOME is written.
case "$#:${1:-}" in
  0:) PARTS="perm probe shell" ;;
  1:perm | 1:probe | 1:shell) PARTS=$1 ;;
  *) echo "usage: live-bg.sh [perm|probe|shell]"; exit 2 ;;
esac
N2_AGENTS=claude
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
for _t in jq python3; do command -v "$_t" >/dev/null || { echo "live: $_t is not on PATH"; exit 1; }; done
_v=$("$CLAUDE_BIN" --version 2>/dev/null || true)
LIVE_CC_VER=$(agent_ver "$_v")
agent_ok "$LIVE_CC_VER" "$PIN_CC" || {
  echo "live: claude is $(agent_show "$_v"); the minimum is $PIN_CC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }
LIVE_VER=$LIVE_CC_VER
# The hook command and the run paths hold no space and no single quote (the stub paths below add them on purpose).
case "$N2_SCRATCH$CLAUDE_BIN$TOOL_PATH$PREMISES_DIR" in
  *"'"* | *" "*) echo "live: a path holds a single quote or a space; this script cannot use it"; exit 1 ;;
esac
FXC="$REPO_DIR/fixtures/claude-code"
mkdir -p "$FXC/bg" "$FXC/hooks"
echo "live: Claude Code $LIVE_CC_VER"

# steps <prefix> <steps json>: SSE files and mock rules of one scripted sequence (steps.py)
steps() {
  mkdir -p "$RUN/sse"
  printf '%s\n' "$2" >"$RUN/steps-$1.json"
  python3 -I "$PREMISES_DIR/steps.py" "$RUN/sse" "$1" "$RUN/rules.json" "$RUN/steps-$1.json"
}

# The hook: logs each input to <log dir>/<ns>-<event>-<main|sub>.json and, for a Bash call, prints the rewrite
# when its second argument names a file (the mark line; the hook adds the line feed and the original command).
write_hook() {
  cat >"$RUN/rw.py" <<'PY'
import json, sys, time
log, linef = sys.argv[1:3]
inp = json.load(sys.stdin)
who = "sub" if "agent_id" in inp else "main"
with open("%s/%d-%s-%s.json" % (log, time.time_ns(), inp.get("hook_event_name"), who), "w") as f:
    json.dump(inp, f)
if inp.get("hook_event_name") == "PreToolUse" and inp.get("tool_name") == "Bash" and linef != "-":
    tin = dict(inp["tool_input"])
    tin["command"] = open(linef).read() + "\n" + tin["command"]
    print(json.dumps({"hookSpecificOutput": {"hookEventName": "PreToolUse", "updatedInput": tin}}))
PY
}

# settings <out> <hook line file or -> <permissions json>: the --settings file of one call
settings() {
  mkdir -p "$RUN/hooks"
  jq -n --arg cmd "python3 -I $RUN/rw.py $RUN/hooks $2" --argjson perm "$3" \
    '{disableAllHooks: false, permissions: $perm,
      hooks: {PreToolUse: [{matcher: "Bash", hooks: [{type: "command", command: $cmd}]}],
              SubagentStop: [{hooks: [{type: "command", command: $cmd}]}]}}' >"$1"
}

# One stub "zygo" for each path form. It exits 0 and writes nothing.
make_stubs() {
  for d in "zy bin" zybin "zy(p)bin"; do
    mkdir -p "$RUN/$d"
    printf '#!/bin/sh\nexit 0\n' >"$RUN/$d/zygo"
    chmod 755 "$RUN/$d/zygo"
  done
  S_SPACE="$RUN/zy bin/zygo" S_SAFE="$RUN/zybin/zygo" S_PAREN="$RUN/zy(p)bin/zygo"
}
# line <form> / rule <form>: the mark line (with a fixed mark file) and the session rule of a form
line_of() {
  case "$1" in
    qs) printf "'%s' bg-mark '%s'" "$S_SPACE" "$RUN/mark.pgid" ;;
    q) printf "'%s' bg-mark '%s'" "$S_SAFE" "$RUN/mark.pgid" ;;
    u) printf "%s bg-mark '%s'" "$S_SAFE" "$RUN/mark.pgid" ;;
    qp) printf "'%s' bg-mark '%s'" "$S_PAREN" "$RUN/mark.pgid" ;;
  esac
}
rule_of() {
  case "$1" in
    qs) printf "Bash('%s' bg-mark:*)" "$S_SPACE" ;;
    q) printf "Bash('%s' bg-mark:*)" "$S_SAFE" ;;
    u) printf "Bash(%s bg-mark:*)" "$S_SAFE" ;;
    qp) printf "Bash('%s' bg-mark:*)" "$(printf '%s' "$S_PAREN" | sed 's/[()\\]/\\&/g')" ;;
  esac
}

# seen_json <out> <tool_use_id>...: per id, the first recorded request that holds its tool_result block
seen_json() {
  python3 -I - "$RUN/rec" "$@" <<'PY'
import glob, json, os, sys
rd, out, ids = sys.argv[1], sys.argv[2], sys.argv[3:]
recs = []
for p in sorted(glob.glob(os.path.join(rd, "[0-9]*.json"))):
    try:
        recs.append(json.load(open(p)))
    except (OSError, ValueError):
        continue
res = []
for tid in ids:
    o = {"tool_use_id": tid, "is_error": None, "text": None}
    for r in recs:
        body = r.get("body") if isinstance(r, dict) else None
        msgs = body.get("messages") if isinstance(body, dict) else None
        found = None
        for m in msgs if isinstance(msgs, list) else []:
            c = m.get("content") if isinstance(m, dict) else None
            for b in c if isinstance(c, list) else []:
                if isinstance(b, dict) and b.get("type") == "tool_result" and b.get("tool_use_id") == tid:
                    found = b
        if found is None:
            continue
        c = found.get("content")
        t = c if isinstance(c, str) else "\n".join(i.get("text", "") for i in (c if isinstance(c, list) else []) if isinstance(i, dict))
        o.update(is_error=found.get("is_error"), text=t)
        break
    res.append(o)
json.dump(res, open(out, "w"), indent=1)
PY
}

# run_cases <cases file>: one line per case "<id>|<hook line file or ->|<permissions json>|<command>". One mock, one
# `claude -p` call for each case.
run_cases() {
  while IFS='|' read -r id _l _p cmd; do
    steps "$id" "$(jq -nc --arg id "$id" --arg c "$cmd" '{trigger: ("tracer-" + $id), no_header: ["x-claude-code-agent-id"],
      extra: {body: "\"tools\": \\[\\{"}, steps: [{tool: "Bash", input: {command: $c}}, {text: "done"}]}')"
  done <"$1"
  start_mock "$RUN/rules.json"
  while IFS='|' read -r id l p cmd; do
    settings "$RUN/settings-$id.json" "$l" "$p"
    run_claude -p "tracer-$id run it" --settings "$RUN/settings-$id.json" --tools Bash </dev/null >"$RUN/out-$id.txt" 2>&1 || true
  done <"$1"
  stop_mock
}

# decide <id> <seen json> <ran marker file or "">: allowed, asked (the print mode refuses it) or denied
write_results() { # <cases file> <out> [<marker dir>]
  python3 -I - "$1" "$2" "$RUN/seen.json" "${3:-}" <<'PY'
import json, os, sys
cases, out, seen_f, mdir = sys.argv[1:5]
seen = {s["tool_use_id"]: s for s in json.load(open(seen_f))}
res = []
for line in open(cases):
    id_, l, p, cmd = line.rstrip("\n").split("|", 3)
    s = seen.get("toolu_%s_00_bash" % id_.replace("-", "_"), {})
    text = s.get("text") or ""
    if s.get("is_error") and "denied" in text.lower():
        d = "denied"
    elif s.get("is_error"):
        d = "asked"
    elif s.get("text") is not None:
        d = "allowed"
    else:
        d = "no-result"
    r = {"case": id_, "decision": d, "is_error": s.get("is_error"), "result_text": text[:300]}
    if mdir:
        r["ran_beyond_prefix"] = os.path.exists(os.path.join(mdir, "ran-" + id_))
    res.append(r)
json.dump(res, open(out, "w"), indent=1)
PY
}

part_perm() {
  live_run perm
  make_stubs
  write_hook
  : >"$RUN/cases"
  for f in qs q u qp; do line_of $f >"$RUN/line-$f"; done
  for set in allow none deny; do
    # "none" uses a command that no built-in read-only rule allows, so its original is asked.
    c="echo hello"
    [ "$set" != none ] || c="touch $RUN/none-touch"
    case "$set" in
      allow) base='"allow":["Bash(echo:*)"],"deny":[]' ;;
      none) base='"allow":[],"deny":[]' ;;
      deny) base='"allow":[],"deny":["Bash(echo:*)"]' ;;
    esac
    printf '%s|-|{%s}|%s\n' "${set}-orig" "$base" "$c" >>"$RUN/cases"
    printf '%s|%s|{%s}|%s\n' "${set}-rw-norule" "$RUN/line-qs" "$base" "$c" >>"$RUN/cases"
    for f in qs q u qp; do
      case "$set:$f" in *:qp) [ "$set" = allow ] || continue ;; esac
      perm=$(jq -nc --argjson b "{$base}" --arg r "$(rule_of $f)" '$b | .allow += [$r]')
      printf '%s|%s|%s|%s\n' "${set}-rw-$f" "$RUN/line-$f" "$perm" "$c" >>"$RUN/cases"
    done
  done
  run_cases "$RUN/cases"
  seen_json "$RUN/seen.json" $(cut -d'|' -f1 "$RUN/cases" | sed 's/.*/toolu_&_00_bash/;s/-/_/g')
  write_results "$RUN/cases" "$RUN/perm.json"
  scrub "$RUN/perm.json" >"$FXC/bg/perm.json"
  echo "wrote fixtures/claude-code/bg/perm.json"
  _o=$(jq -r '.[] | "\(.case)=\(.decision)"' "$RUN/perm.json" | tr '\n' ' ')
  result BG-PERM recorded "$_o"
}

part_probe() {
  live_run probe
  make_stubs
  write_hook
  M="$RUN/marks"
  mkdir -p "$M"
  : >"$RUN/cases"
  _p=$(jq -nc --arg r "$(rule_of q)" '{allow: [$r], deny: []}')
  _z="'$S_SAFE' bg-mark"
  printf '%s|-|%s|%s x > %s/ran-probe-redirect\n' probe-redirect "$_p" "$_z" "$M" >>"$RUN/cases"
  printf '%s|-|%s|%s $(touch %s/ran-probe-subst)\n' probe-subst "$_p" "$_z" "$M" >>"$RUN/cases"
  printf '%s|-|%s|%s `touch %s/ran-probe-backtick`\n' probe-backtick "$_p" "$_z" "$M" >>"$RUN/cases"
  printf '%s|-|%s|%s x; touch %s/ran-probe-semi\n' probe-semi "$_p" "$_z" "$M" >>"$RUN/cases"
  printf '%s|-|%s|%s x && touch %s/ran-probe-and\n' probe-and "$_p" "$_z" "$M" >>"$RUN/cases"
  printf '%s|-|%s|%s x | touch %s/ran-probe-pipe\n' probe-pipe "$_p" "$_z" "$M" >>"$RUN/cases"
  printf '%s|-|%s|%s x\n' probe-plain "$_p" "$_z" >>"$RUN/cases"
  run_cases "$RUN/cases"
  seen_json "$RUN/seen.json" $(cut -d'|' -f1 "$RUN/cases" | sed 's/.*/toolu_&_00_bash/;s/-/_/g')
  write_results "$RUN/cases" "$RUN/probe.json" "$M"
  scrub "$RUN/probe.json" >"$FXC/bg/probe.json"
  echo "wrote fixtures/claude-code/bg/probe.json"
  _o=$(jq -r '.[] | "\(.case)=\(.decision)/ran=\(.ran_beyond_prefix)"' "$RUN/probe.json" | tr '\n' ' ')
  result BG-PERM-PROBE recorded "$_o"
}

part_shell() {
  live_run shell
  make_stubs
  write_hook
  line_of q >"$RUN/line-q"
  FULL='{"input_tokens":1000,"cache_creation_input_tokens":0,"cache_read_input_tokens":0,"output_tokens":5}'
  mkdir -p "$RUN/sse"
  steps shm "$(jq -nc '{trigger: "tracer-shm-main", no_header: ["x-claude-code-agent-id"], extra: {body: "\"tools\": \\[\\{"},
    steps: [{tool: "Agent", input: {description: "shm subagent", prompt: "tracer-shm-sub run it", subagent_type: "claude", run_in_background: false}},
            {text: "shm main done"}]}')"
  steps shs "$(jq -nc '{trigger: ".", header: {"x-claude-code-agent-id": "."}, extra: {body: "\"tools\": \\[\\{"},
    steps: [{tool: "Bash", input: {command: "perl -e \"sleep 40\"", timeout: 2000, description: "slow"}}, {text: "shs done"}]}')"
  settings "$RUN/settings.json" "$RUN/line-q" '{"allow":[],"deny":[]}'
  start_mock "$RUN/rules.json"
  CLAUDE_AUTO_BACKGROUND_TASKS=1
  EXTRA_ENV="CLAUDE_AUTO_BACKGROUND_TASKS=1"
  run_claude -p "tracer-shm-main run it" --settings "$RUN/settings.json" --dangerously-skip-permissions \
    --tools "Bash,Agent" </dev/null >"$RUN/out.txt" 2>&1 || true
  EXTRA_ENV=""
  stop_mock
  python3 -I - "$RUN/hooks" "$RUN/stop-shell.json" <<'PY'
import glob, json, sys
for p in sorted(glob.glob(sys.argv[1] + "/*-SubagentStop-sub.json")):
    d = json.load(open(p))
    if any(t.get("type") == "shell" for t in d.get("background_tasks", [])):
        json.dump(d, open(sys.argv[2], "w"), indent=2)
        break
PY
  if [ -f "$RUN/stop-shell.json" ]; then
    scrub "$RUN/stop-shell.json" >"$FXC/hooks/SubagentStop-sub-shell.json"
    echo "wrote fixtures/claude-code/hooks/SubagentStop-sub-shell.json"
    result BG-PERM-SHELL recorded "shell entry: $(jq -c '[.background_tasks[] | select(.type == "shell") | {status, keys: (keys | join(","))}]' "$FXC/hooks/SubagentStop-sub-shell.json")"
  else
    echo "live: no SubagentStop with a shell entry; see $RUN/hooks"
    result BG-PERM-SHELL not-crossed "no SubagentStop payload with a shell entry"
  fi
}

for _part in $PARTS; do "part_$_part"; done
live_done "$FXC/bg"
