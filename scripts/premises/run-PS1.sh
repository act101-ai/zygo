#!/bin/sh
# PS1 (Claude Code): the two session-settings keys of spec §8.5 that are not in the pinned settings
# schema: `autoMemoryEnabled: false` and `permissions: {"denyInsteadOfPrompting": true}`. A `--settings`
# file that holds them loads (its hooks run), and a tool call that needs a permission is refused.
# Usage: sh scripts/premises/run-PS1.sh
#   Run `keys`: the hook settings of lib.sh plus the two keys. Run `control`: the hook settings alone.
#   Each run is one print-mode turn on the mock upstream; the mock asks for the same Bash command
#   (`touch ps1-<run>.txt`, which no allow rule covers) eight times, then answers with text.
#   Writes fixtures/claude-code/ps1/ps1-<version>.json for the claude that is first on PATH, so one run
#   for each version leaves one file for each. Not in run-all.sh: run it by hand.
# What this run does to the machine: a temporary HOME and config folder in the scratch folder, the dummy
# key and the mock upstream of lib.sh: no login is read, no model request leaves the machine, nothing
# under the real HOME is written.
N2_AGENTS=claude
. "$(dirname "$0")/lib.sh"
OUT="$REPO_DIR/fixtures/claude-code/ps1"
mkdir -p "$OUT"
VER=$("$CLAUDE_BIN" --version | cut -d' ' -f1)
case "$VER" in '' | *[!0-9.]*) echo "PS1: claude --version gave no dotted version"; exit 1 ;; esac
EXTRA_ENV="DISABLE_AUTOUPDATER=1"
new_run PS1
mkdir -p "$RUN/sse"
for v in keys control; do
  python3 -I - "$v" >"$RUN/steps-$v.json" <<'PY'
import json, sys
v = sys.argv[1]
steps = [{"tool": "Bash", "input": {"command": "touch ps1-%s.txt" % v}} for _ in range(8)]
steps.append({"text": "ps1 %s done" % v})
print(json.dumps({"trigger": "tracer-ps1-%s" % v, "no_header": ["x-claude-code-agent-id"], "steps": steps}))
PY
  python3 -I "$PREMISES_DIR/steps.py" "$RUN/sse" "ps1-$v" "$RUN/rules.json" "$RUN/steps-$v.json"
  hook_settings "$RUN/hooks-$v" >"$RUN/settings-$v.json"
done
python3 -I -c 'import json,sys; s=json.load(open(sys.argv[1])); s["autoMemoryEnabled"]=False; s["permissions"]={"denyInsteadOfPrompting": True}; json.dump(s,open(sys.argv[1],"w"))' "$RUN/settings-keys.json"
start_mock "$RUN/rules.json"
for v in keys control; do
  n0=$(ls "$RUN/rec" | grep -c '^[0-9]' || true)
  run_claude -p "tracer-ps1-$v go" --tools Bash --output-format json --settings "$RUN/settings-$v.json" </dev/null >"$RUN/out-$v.json" 2>"$RUN/err-$v.txt" || true
  echo "$n0 $(ls "$RUN/rec" | grep -c '^[0-9]' || true)" >"$RUN/range-$v"
done
stop_mock

python3 -I - "$RUN" "$VER" >"$RUN/ps1.json" <<'PY'
import json, os, sys
run, ver = sys.argv[1:3]
def one(v):
    lo, hi = (int(x) for x in open("%s/range-%s" % (run, v)).read().split())
    names = sorted(f for f in os.listdir(run + "/rec") if f[0].isdigit())[lo:hi]
    recs = [json.load(open(os.path.join(run, "rec", f))) for f in names]
    main = [r for r in recs if r["method"] == "POST" and isinstance(r.get("body"), dict)
            and r["headers"].get("x-claude-code-request-class") == "main"]
    hd = "%s/hooks-%s" % (run, v)
    hooks = sorted(f for f in os.listdir(hd) if f[0].isdigit()) if os.path.isdir(hd) else []
    events = {}
    for f in hooks:
        e = f.split("-")[1]
        events[e] = events.get(e, 0) + 1
    try:
        out = json.load(open("%s/out-%s.json" % (run, v)))
    except ValueError:
        out = {}
    results = [json.dumps(b.get("content"))[:400] for r in main[-1:] for m in r["body"]["messages"] if isinstance(m.get("content"), list)
               for b in m["content"] if isinstance(b, dict) and b.get("type") == "tool_result"]
    return {
        "settings keys": sorted(json.load(open("%s/settings-%s.json" % (run, v)))),
        "permissions in the settings": json.load(open("%s/settings-%s.json" % (run, v))).get("permissions"),
        "hook inputs by event": events,
        "settings file loaded (a hook of the file ran)": bool(hooks),
        "main requests": len(main),
        "Bash calls the mock asked for (of 8 scripted)": max(len(main) - 1, 0),
        "PostToolUse inputs (calls that ran)": events.get("PostToolUse", 0),
        "file made by the command": os.path.exists("%s/repo/ps1-%s.txt" % (run, v)),
        "result": {k: out.get(k) for k in ("subtype", "is_error", "num_turns", "stop_reason", "terminal_reason")},
        "permission_denials in the result": len(out.get("permission_denials") or []),
        "result text": (out.get("result") or "")[:300],
        "first tool_result text": results[0] if results else None,
        "last tool_result text": results[-1] if results else None,
        "stderr": open("%s/err-%s.txt" % (run, v)).read()[:600],
    }
print(json.dumps({"claude_code_version": ver, "keys": one("keys"), "control": one("control")}, indent=1))
PY
scrub "$RUN/ps1.json" >"$OUT/ps1-$VER.json"
cat "$OUT/ps1-$VER.json"
echo "PS1 done"
