#!/bin/sh
# Premise PA5 (auth providers design A§7, A§5.4; node AP-1, D4): Claude Code logged in with its own
# login and ANTHROPIC_BASE_URL set sends the role names of `--model lead`, `/model lead` and a subagent
# `model = "code"` unchanged as `model`. Pass: the three `model` values are lead, lead and code.
# Usage: sh scripts/premises/live-login-roles.sh        (PA5, the record above)
#        sh scripts/premises/live-login-roles.sh pa8    (PA8, the record below)
#
# Premise PA8 (auth providers design A§7, A§5.4; node LM-1): in login mode a `modelPicker` row with
# `behavesAs` set to a `claude-` model lets Claude Code take `lead` as that model. The `pa8` run starts
# two interactive sessions, each with `/model lead` and one turn: `behaves_as` (the row has `behavesAs`)
# and `control` (the same row without it). Pass: `control` shows Claude Code's unknown-model warning and
# `behaves_as` shows none. Writes fixtures/claude-code/live/pa8/result.json (premise, claude_code_version,
# date, the cases with `warning`, `requests`, `login` and `model`, and `result`).
# Writes fixtures/claude-code/live/pa5/result.json (the record: premise, claude_code_version, date,
# result and the cases flag_model, slash_model, subagent_model, each with `sent` and `model`) and
# fixtures/claude-code/live/pa5/requests.json (one line of metadata for each request the recorder saw).
# It writes no record when a case got no main request, when a request carried no login, or when a
# capture holds the login token prefix.
#
# Method (as scripts/premises/live-passthrough.sh): the real HOME, no key, no CLAUDE_CONFIG_DIR, so
# Claude Code uses the operator's stored login. ANTHROPIC_BASE_URL is a local recorder (below), which
# answers each model request itself: no model request leaves the machine. The recorder never writes a
# header value or a body; for each request it keeps the path, the `model`, the scheme word of the
# Authorization header, whether x-api-key was present, and which markers the request held.
#
# What this run does to the operator's machine:
# - Claude Code reads the operator's login (~/.claude, or the macOS Keychain item) and may refresh it
#   and call api.anthropic.com at start, as it normally does. The script never runs a login command.
# - --setting-sources project and --strict-mcp-config: the operator's user settings (hooks, plugins,
#   apiKeyHelper) and MCP servers are not loaded. DISABLE_AUTOUPDATER=1 is set.
# - Claude Code writes a transcript folder under ~/.claude/projects/ (named after the run's temporary
#   repository path) and a "projects" entry for that path in ~/.claude.json; the interactive case
#   answers the folder trust question yes for that one temporary path. On every exit after the first
#   Claude Code start the script deletes the transcript folder whose name is that path's name and the
#   "projects" entry of exactly that path (the real path and the path as written), and changes no other
#   folder, key or entry; it writes ~/.claude.json by a rename in the same folder and leaves it as it is
#   when it does not parse. It leaves nothing of its own behind.
# - `/model lead` writes "model": "lead" into ~/.claude/settings.json (Claude Code saves it as the default
#   of new sessions). The script saves the old value first and sets it back at the end and on every
#   exit; a Claude Code session that starts during the run can still read "lead".
# - Variables of an enclosing Claude Code or zygo session (CLAUDE*, ANTHROPIC*) are dropped.
# - The interactive case uses a tmux server of its own (a socket in the run folder).
N2_AGENTS=claude
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
FX="$REPO_DIR/fixtures/claude-code/live/pa5"
# The login token prefix, built from two parts (no literal in this file).
P_LOGIN="sk-ant""-"
TO=${PA5_TIMEOUT:-120}   # seconds for each case

v=$("$CLAUDE_BIN" --version 2>/dev/null || true)
LIVE_VER=$(agent_ver "$v")
agent_ok "$LIVE_VER" "$PIN_CC" || {
  echo "live: claude is $(agent_show "$v"); the minimum is $PIN_CC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }

MODE=${1:-pa5}
case $MODE in pa5 | pa8) ;; *) echo "usage: sh scripts/premises/live-login-roles.sh [pa5|pa8]"; exit 2 ;; esac
[ "$MODE" = pa5 ] || FX="$REPO_DIR/fixtures/claude-code/live/pa8"
live_run pa5
REC="$RUN/rec"
TM="$RUN/tmux.sock"
# `/model lead` saves the model as the default of new sessions in the user settings file (seen with
# 2.1.336: "Set model to lead and saved as your default for new sessions"), even with
# --setting-sources project. model_keep saves the `model` value of that file before the slash case;
# model_put sets it back (or removes the key when it was absent) and changes no other key. Both run
# only on that file; pa5_end calls model_put on every exit after model_keep ran.
USER_SETTINGS="$HOME/.claude/settings.json"
MODEL_SAVED="$RUN/user-model.json"
model_keep() {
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
}
model_put() {
  [ -s "$MODEL_SAVED" ] || return 0
  python3 -I - "$USER_SETTINGS" "$MODEL_SAVED" <<'PY' || echo "live: could not set back the model of $USER_SETTINGS; see $MODEL_SAVED" >&2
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
tmp = src + ".pa5-tmp"
with open(tmp, "w") as f:
    json.dump(d, f, indent=2, ensure_ascii=False)
    f.write("\n")
os.chmod(tmp, os.stat(src).st_mode & 0o7777)
os.replace(tmp, src)
print("live: set back the model of the user settings file")
PY
  rm -f "$MODEL_SAVED"
}
# cc_clean <repository path>...: the end of every run (pa5_end). When Claude Code started (CC_STARTED), removes what
# it wrote for the run's temporary repositories: the transcript folder of ~/.claude/projects whose name is that path's name
# (every character that is not a letter or a digit becomes "-"; the real path and the path as written), and the
# `projects` entries of exactly those paths in ~/.claude.json. No other folder, key or entry changes. The file
# is written by a rename in the same folder, read again just before the rename, and tried again when it changed
# in between; a file that does not parse is left as it is.
CC_STARTED=""
cc_clean() {
  [ -n "$CC_STARTED" ] || return 0
  CC_STARTED=""
  python3 -I - "$HOME/.claude/projects" "$HOME/.claude.json" "$@" <<'PY' || echo "live: could not clean up the run's Claude Code files (a transcript folder, an entry in ~/.claude.json)" >&2
import json, os, re, shutil, sys
projects, cj = sys.argv[1:3]
paths = {f(r) for r in sys.argv[3:] for f in (os.path.realpath, os.path.abspath)}
names = {re.sub(r"[^A-Za-z0-9]", "-", p) for p in paths}
for name in sorted(names):
    d = os.path.join(projects, name)
    if os.path.isdir(d) and not os.path.islink(d):
        shutil.rmtree(d)
        print("live: removed the transcript folder " + name)
for attempt in range(5):
    try:
        raw = open(cj, "rb").read()
        data = json.loads(raw)
    except (OSError, ValueError):
        break
    entries = data.get("projects") if isinstance(data, dict) else None
    hit = [p for p in paths if isinstance(entries, dict) and p in entries]
    if not hit:
        break
    for p in hit:
        del entries[p]
    tmp = "%s.live-%d" % (cj, os.getpid())
    with open(tmp, "w") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write("\n")
    os.chmod(tmp, os.stat(cj).st_mode & 0o7777)
    try:
        again = open(cj, "rb").read()
    except OSError:
        again = None
    if again == raw:
        os.replace(tmp, cj)
        print("live: removed the projects entry of " + ", ".join(sorted(hit)))
        break
    os.unlink(tmp)
else:
    sys.exit(1)
PY
}
# The tmux server of the slash case is killed on every exit, the saved model is set back, the run's
# transcript folder and projects entry are removed, then live_end runs.
tmx() { tmux -S "$TM" -f /dev/null "$@"; }
pa5_end() { tmx kill-server 2>/dev/null || true; model_put; cc_clean "$R"; live_end "$1"; }
trap 'pa5_end $?' EXIT
trap 'pa5_end 129' HUP
trap 'pa5_end 130' INT
trap 'pa5_end 141' PIPE
trap 'pa5_end 143' TERM

# The recorder: an Anthropic Messages endpoint on 127.0.0.1. It reads the case name from $RUN/case at
# each request. In the case subagent_model, the first main request (the PA5-MAIN marker, tools, no
# subagent marker) gets a tool_use of the agent tool for the subagent zygo-code; every other
# /v1/messages request gets the text "ready"; count_tokens gets a count; any other path 404.
python3 -I - "$REC" "$RUN/case" "$RUN/port" <<'PY' >"$RUN/recorder.log" 2>&1 &
import json, os, sys, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

rec, case_file, port_file = sys.argv[1:4]
lock = threading.Lock()
state = {"n": 0, "spawned": set()}


def sse(model, blocks, stop):
    ev = [("message_start", {"type": "message_start", "message": {
        "id": "msg_pa5", "type": "message", "role": "assistant", "model": model, "content": [],
        "stop_reason": None, "stop_sequence": None, "usage": {"input_tokens": 10, "output_tokens": 1}}})]
    for i, b in enumerate(blocks):
        if b["type"] == "text":
            ev += [("content_block_start", {"type": "content_block_start", "index": i, "content_block": {"type": "text", "text": ""}}),
                   ("content_block_delta", {"type": "content_block_delta", "index": i, "delta": {"type": "text_delta", "text": b["text"]}})]
        else:
            ev += [("content_block_start", {"type": "content_block_start", "index": i, "content_block": dict(b, input={})}),
                   ("content_block_delta", {"type": "content_block_delta", "index": i, "delta": {"type": "input_json_delta", "partial_json": json.dumps(b["input"])}})]
        ev.append(("content_block_stop", {"type": "content_block_stop", "index": i}))
    ev += [("message_delta", {"type": "message_delta", "delta": {"stop_reason": stop, "stop_sequence": None}, "usage": {"output_tokens": 1}}),
           ("message_stop", {"type": "message_stop"})]
    return "".join("event: %s\ndata: %s\n\n" % (e, json.dumps(d)) for e, d in ev).encode()


def text_of(v):
    return json.dumps(v, ensure_ascii=False)


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, code, ctype, data):
        self.send_response(code)
        self.send_header("content-type", ctype)
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_any(self):
        n = int(self.headers.get("content-length") or 0)
        raw = self.rfile.read(n) if n else b""
        try:
            case = open(case_file).read().strip()
        except OSError:
            case = ""
        auth = self.headers.get("authorization")
        try:
            body = json.loads(raw) if raw else {}
        except ValueError:
            body = {}
        if not isinstance(body, dict):
            body = {}
        model = body.get("model") if isinstance(body.get("model"), str) else None
        msgs = body.get("messages") if isinstance(body.get("messages"), list) else []
        last = next((m for m in reversed(msgs) if isinstance(m, dict) and m.get("role") == "user"), {})
        tools = [t.get("name") for t in body.get("tools") or [] if isinstance(t, dict)]
        agent_tool = next((t for t in ("Agent", "Task") if t in tools), None)
        sub = "PA5-SUBAGENT-PROMPT" in text_of(body.get("system"))
        main = "PA5-MAIN" in text_of(last.get("content")) and bool(tools) and not sub
        tool_result = '"tool_result"' in text_of(last.get("content"))
        path = self.path.split("?", 1)[0]
        with lock:
            state["n"] += 1
            seq = state["n"]
            spawn = (case == "subagent_model" and main and agent_tool and not tool_result
                     and case not in state["spawned"])
            if spawn:
                state["spawned"].add(case)
        if self.command == "POST" and path.endswith("/v1/messages/count_tokens"):
            reply = "count"
        elif self.command == "POST" and path.endswith("/v1/messages"):
            reply = "tool_use" if spawn else "text"
        else:
            reply = "404"
        r = {"seq": seq, "case": case, "method": self.command, "path": path, "model": model,
             "auth_scheme": auth.split(" ", 1)[0] if auth else None,
             "x_api_key": self.headers.get("x-api-key") is not None,
             "tools": bool(tools), "main": main, "subagent": sub, "tool_result": tool_result, "reply": reply}
        with open(os.path.join(rec, "%04d.json" % seq), "w") as f:
            json.dump(r, f)
        if reply == "count":
            self.send(200, "application/json", b'{"input_tokens": 10}')
        elif reply == "404":
            self.send(404, "application/json", b'{"type":"error","error":{"type":"not_found_error","message":"pa5 recorder"}}')
        else:
            if spawn:
                blocks = [{"type": "tool_use", "id": "toolu_pa5", "name": agent_tool, "input": {
                    "description": "PA5 check", "prompt": "Reply with the word ready.", "subagent_type": "zygo-code"}}]
                stop = "tool_use"
            else:
                blocks, stop = [{"type": "text", "text": "ready"}], "end_turn"
            if body.get("stream"):
                self.send(200, "text/event-stream", sse(model or "", blocks, stop))
            else:
                self.send(200, "application/json", json.dumps({
                    "id": "msg_pa5", "type": "message", "role": "assistant", "model": model or "",
                    "content": blocks, "stop_reason": stop, "stop_sequence": None,
                    "usage": {"input_tokens": 10, "output_tokens": 1}}).encode())

    do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do_HEAD = handle_any


srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
tmp = port_file + ".tmp"
open(tmp, "w").write(str(srv.server_address[1]))
os.rename(tmp, port_file)
srv.serve_forever()
PY
REC_PID=$!
LIVE_PIDS="$LIVE_PIDS $REC_PID"
i=0
until [ -s "$RUN/port" ]; do
  kill -0 "$REC_PID" 2>/dev/null || { echo "live: the recorder did not start"; cat "$RUN/recorder.log"; exit 1; }
  i=$((i + 1)); [ $i -lt 100 ] || { echo "live: the recorder wrote no port"; exit 1; }
  sleep 0.1
done
URL="http://127.0.0.1:$(cat "$RUN/port")"

# The settings that login mode writes for the roles (A§5.4): availableModels and modelPicker.
cat >"$RUN/settings.json" <<'J'
{
  "availableModels": ["lead", "code"],
  "modelPicker": { "options": [
    { "model": "lead", "label": "lead", "description": "PA5 role lead" },
    { "model": "code", "label": "code", "description": "PA5 role code" }
  ] }
}
J
# PA8: the same rows with `behavesAs` on `lead` (`claude-opus-5-5`, the account default that PA5 saw).
cat >"$RUN/settings-behaves.json" <<'J'
{
  "availableModels": ["lead", "code"],
  "modelPicker": { "options": [
    { "model": "lead", "label": "lead", "description": "PA8 role lead", "behavesAs": "claude-opus-5-5" },
    { "model": "code", "label": "code", "description": "PA8 role code" }
  ] }
}
J
AGENTS='{"zygo-code":{"description":"PA5 check agent. Use it when the user asks for the zygo-code agent.","prompt":"PA5-SUBAGENT-PROMPT Reply with the word ready.","model":"code"}}'

# The environment of each case: the caller's CLAUDE* and ANTHROPIC* variables dropped, the recorder as
# the base URL. One file read by /bin/sh, so the tmux case gets the same words.
{
  echo "for v in \$(env | grep -E '^(CLAUDE|ANTHROPIC)[A-Za-z0-9_]*=' | cut -d= -f1); do unset \"\$v\"; done"
  echo "export ANTHROPIC_BASE_URL='$URL' CLAUDE_CODE_GATEWAY_HINT_HEADERS=1 DISABLE_AUTOUPDATER=1 NO_PROXY='127.0.0.1,localhost' no_proxy='127.0.0.1,localhost'"
  echo "cd '$R'"
} >"$RUN/env.sh"
BASE="--setting-sources project --strict-mcp-config"
COMMON="$BASE --settings $RUN/settings.json"

# print_case <case> <claude args>: one print-mode run, bounded by $TO seconds (SIGALRM).
print_case() {
  c=$1; shift
  CC_STARTED=1
  printf '%s\n' "$c" >"$RUN/case"
  rc=0
  (
    . "$RUN/env.sh"
    exec perl -e 'alarm shift; exec @ARGV or exit 127' "$TO" "$CLAUDE_BIN" "$@" </dev/null >"$RUN/$c.out" 2>"$RUN/$c.err"
  ) || rc=$?
  echo "live: $c exit $rc, stdout: $(tr -d '\r\n' <"$RUN/$c.out" | cut -c1-60)"
}

if [ "$MODE" = pa5 ]; then
  # shellcheck disable=SC2086
  print_case flag_model -p --model lead $COMMON -- "PA5-MAIN: reply with the single word ready."
  # shellcheck disable=SC2086
  print_case subagent_model -p --model lead $COMMON --agents "$AGENTS" -- \
    "PA5-MAIN: run the zygo-code agent once, then reply with the single word ready."

fi

# interactive <case> <settings file>: an interactive session in tmux; /model lead, then one turn. The
# panes go to slash-<case>-{start,model,turn}.txt.
interactive() {
  ic=$1; is=$2
  CC_STARTED=1
  printf '%s\n' "$ic" >"$RUN/case"
  pane() { tmx capture-pane -p -t "=pa5:" 2>/dev/null || true; }
  keys() { tmx send-keys -t "=pa5:" "$@" 2>/dev/null || true; }
  echo ". '$RUN/env.sh'; exec '$CLAUDE_BIN' $BASE --settings $is" >"$RUN/slash.sh"
  tmx new-session -d -s pa5 -x 200 -y 50 "/bin/sh $RUN/slash.sh"
  # wait_pane <seconds> <fixed text>
  wait_pane() { j=0; until pane | grep -qF -- "$2"; do j=$((j + 1)); [ $j -lt $(($1 * 2)) ] || return 1; sleep 0.5; done; }
  # main_seen: a main request of this case is recorded.
  main_seen() { grep -lE "\"case\": \"$ic\"" "$REC"/*.json 2>/dev/null | xargs grep -l '"main": true' 2>/dev/null | grep -q .; }
  PTR=$(printf '\342\235\257')   # U+276F, the pointer of a Claude Code menu
  j=0
  while :; do
    s=$(pane)
    case $s in
      *"Yes, I trust"*)
        case $(printf '%s\n' "$s" | grep -F "Yes, I trust" | tail -n 1) in
          *"$PTR"*) keys Enter ;;
          *) keys Up ;;
        esac
        sleep 1 ;;
      *"for shortcuts"* | *"$PTR "*) break ;;
    esac
    j=$((j + 1)); [ $j -lt $((TO * 2)) ] || break
    sleep 0.5
  done
  sleep 2
  pane >"$RUN/slash-$ic-start.txt"
  keys -l "/model lead"; sleep 1; keys Enter; sleep 3
  pane >"$RUN/slash-$ic-model.txt"
  keys -l "PA5-MAIN: reply with the single word ready."; sleep 1; keys Enter
  j=0
  until main_seen; do j=$((j + 1)); [ $j -lt $((TO * 2)) ] || break; sleep 0.5; done
  wait_pane 30 ready || true
  pane >"$RUN/slash-$ic-turn.txt"
  keys -l "/exit"; sleep 1; keys Enter; sleep 3
  tmx kill-server 2>/dev/null || true
}

model_keep
if [ "$MODE" = pa5 ]; then
  interactive slash_model "$RUN/settings.json"
else
  interactive behaves_as "$RUN/settings-behaves.json"
  interactive control "$RUN/settings.json"
fi
model_put
printf '%s\n' done >"$RUN/case"

# The record. Exit 2 (no record) when a case has no main request or a request carried no login.
mkdir -p "$RUN/out"
st=0
python3 -I - "$REC" "$RUN/out" "$LIVE_VER" "$(date +%Y-%m-%d)" "$MODE" "$RUN" <<'PY' || st=$?
import glob, json, os, re, sys
rec, out, ver, date, mode, run = sys.argv[1:7]
rows = [json.load(open(f)) for f in sorted(glob.glob(os.path.join(rec, "[0-9]*.json")))]
if mode == "pa8":
    cases = [("behaves_as", "lead", "main"), ("control", "lead", "main")]
    record = {"premise": "PA8", "claude_code_version": ver, "date": date}
else:
    cases = [("flag_model", "lead", "main"), ("slash_model", "lead", "main"), ("subagent_model", "code", "subagent")]
    record = {"premise": "PA5", "claude_code_version": ver, "date": date}
# The unknown-model warning of Claude Code 2.1.340 (`Claude Code doesn't recognize the model "lead", so it assumes a
# context window of 1m tokens. ...`), as its pane shows it after `/model lead` or after the turn.
WARN = re.compile(r"doesn.t recognize the model")


def warned(case):
    text = ""
    for part in ("model", "turn"):
        try:
            text += open(os.path.join(run, "slash-%s-%s.txt" % (case, part))).read()
        except OSError:
            pass
    return bool(WARN.search(text))

problems, ok = [], True
for case, sent, kind in cases:
    mine = [r for r in rows if r["case"] == case and r["reply"] != "404"]
    hit = next((r for r in mine if r[kind] and r["model"]), None)
    login = bool(mine) and all(r["auth_scheme"] == "Bearer" and not r["x_api_key"] for r in mine)
    if hit is None:
        problems.append("%s: no %s request with a model" % (case, kind))
    if mine and not login:
        problems.append("%s: a request carried no login (Authorization Bearer, no x-api-key)" % case)
    entry = {"sent": sent, "requests": len(mine), "login": login}
    if hit is not None:
        entry["model"] = hit["model"]
        ok &= hit["model"] == sent
    if mode == "pa8":
        entry["warning"] = warned(case)
    record[case] = entry
if mode == "pa8":
    ok &= not record["behaves_as"]["warning"] and record["control"]["warning"]
    if not record["control"]["warning"]:
        problems.append("control: no unknown-model warning in the pane (the control does not show the effect)")
record["result"] = "pass" if ok else "fail"
json.dump(rows, open(os.path.join(out, "requests.json"), "w"), indent=1)
open(os.path.join(out, "requests.json"), "a").write("\n")
json.dump(record, open(os.path.join(out, "result.json"), "w"), indent=2)
open(os.path.join(out, "result.json"), "a").write("\n")
for p in problems:
    print("live: " + p)
sys.exit(2 if problems else 0)
PY
leaks=$(grep -ralF -e "$P_LOGIN" "$REC" "$RUN/out" "$RUN"/*.out "$RUN"/*.err "$RUN"/slash-*.txt 2>/dev/null | sed "s#^$RUN/##" | tr '\n' ' ')
cat "$RUN/out/result.json" 2>/dev/null || true
if [ -n "$leaks" ]; then
  result "$(echo "$MODE" | tr a-z A-Z)" fail "the login token prefix in: $leaks; no record written"
  exit 1
fi
if [ "$st" -ne 0 ]; then
  echo "live: no record written; captures in $RUN (kept when N2_SCRATCH is set)"
  exit 1
fi
mkdir -p "$FX"
cp "$RUN/out/result.json" "$FX/"
[ "$MODE" = pa5 ] && cp "$RUN/out/requests.json" "$FX/"
r=$(jq -r '.result' "$FX/result.json")
if [ "$MODE" = pa8 ]; then
  result PA8 "$r" "warning: behaves_as $(jq -r '.behaves_as.warning' "$FX/result.json"), control $(jq -r '.control.warning' "$FX/result.json")"
else
  result PA5 "$r" "model: flag_model $(jq -r '.flag_model.model' "$FX/result.json"), slash_model $(jq -r '.slash_model.model' "$FX/result.json"), subagent_model $(jq -r '.subagent_model.model' "$FX/result.json")"
fi
live_done "$FX"
