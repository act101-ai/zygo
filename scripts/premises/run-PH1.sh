#!/bin/sh
# Premise PH1 (plugin host design PH§8 PP1, D26; node PH-19): the hook-path cost of one precompiled first-party plugin.
# It times `zygo hook statusline` of a session whose plugins.json names `zygo-hud` (its precompiled file in the cache)
# against the same call of a session with no plugins.json. Pass: the added time is under 10 ms at the median.
#
# Usage: sh scripts/premises/run-PH1.sh [--zygo <release zygo>] [--runs <n>] [--warm <n>] [--out <folder>]
#   --zygo: default target/release/zygo (cargo build --release --locked -p zygo).
#   --runs: timed calls of each arm (default 300); --warm: untimed calls of each arm first (default 20).
#   --out: the record folder (default fixtures/plugin-host/ph1); the script writes result.json and samples.json.
# Needs: the built plugin target/plugins/zygo-hud (sh scripts/build-plugins.sh zygo-hud), python3 and git. No agent, no
# network, no key. Everything runs under env -i with a scratch HOME in a folder of $TMPDIR; the script removes it on
# exit 0 and keeps it (named on stderr) otherwise.
#
# Setup as a user has it: a local git marketplace with zygo-hud, added and approved with `zygo marketplace add`, then
# one `zygo claude` launch whose client is a stub (a shell script that saves the session's view.json and plugins.json
# and exits; no agent runs). The launch writes plugins.json, the usage store and the precompiled file of zygo-hud. The
# hud arm is a session folder with that view.json and plugins.json; the none arm has the view.json only.
#
# The two arms are timed in turns (hud, none, hud, none, ...), so a change of the machine load reaches both. The time
# of a call is the wall time from the start of the process to its exit, measured by the driver (python3
# time.perf_counter_ns). A render of zygo-hud calls the plugin once for each segment it declares (19 calls): the
# measured cost holds them all. The record holds the raw times, the median of each arm, the difference of the medians
# (the added time of PP1), the median of the paired differences, the load average before and after, and the machine
# (OS, architecture, CPU model, CPU count): never a host name, a user name or a path.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
ZYGO_BIN=$ROOT/target/release/zygo
RUNS=300
WARM=20
OUT=$ROOT/fixtures/plugin-host/ph1
HUD=$ROOT/target/plugins/zygo-hud
while [ $# -gt 0 ]; do
  case $1 in
    --zygo) ZYGO_BIN=$2; shift 2 ;;
    --runs) RUNS=$2; shift 2 ;;
    --warm) WARM=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    *) echo "run-PH1: usage: run-PH1.sh [--zygo <bin>] [--runs <n>] [--warm <n>] [--out <folder>]" >&2; exit 2 ;;
  esac
done
[ -x "$ZYGO_BIN" ] || { echo "run-PH1: no zygo at $ZYGO_BIN (cargo build --release --locked -p zygo)" >&2; exit 1; }
[ -f "$HUD/zygo/plugin.wasm" ] && [ -f "$HUD/zygo/plugin.toml" ] ||
  { echo "run-PH1: zygo-hud is not built (sh scripts/build-plugins.sh zygo-hud)" >&2; exit 1; }

S=$(mktemp -d "${TMPDIR:-/tmp}/run-PH1.XXXXXX")
trap 'rc=$?; if [ $rc -eq 0 ]; then rm -rf "$S"; else echo "run-PH1: kept $S (exit $rc)" >&2; fi' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
H=$S/home
R=$S/repo
M=$S/market/ph1
STUB=$S/bin
SAVED=$S/saved
mkdir -p "$H" "$R" "$STUB" "$SAVED"
git_() { GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -c user.name=t -c user.email=t@t -c commit.gpgsign=false -c tag.gpgsign=false "$@"; }
git_ -C "$R" init -q -b main
git_ -C "$R" commit -q --allow-empty -m init

# A local git marketplace `ph1` with the built zygo-hud, tag v1.0.0 (no network).
VERSION=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' "$HUD/zygo/plugin.toml" | head -n 1)
mkdir -p "$M/plugins/zygo-hud" "$M/.claude-plugin"
cp -R "$HUD/.claude-plugin" "$HUD/zygo" "$M/plugins/zygo-hud/"
printf '{"name":"ph1","owner":{"name":"ph1"},"plugins":[{"name":"zygo-hud","source":"./plugins/zygo-hud","description":"The zygo plugin zygo-hud.","version":"%s"}]}\n' \
  "$VERSION" >"$M/.claude-plugin/marketplace.json"
git_ -C "$M" init -q -b main
git_ -C "$M" add -A
git_ -C "$M" commit -q -m ph1
git_ -C "$M" tag v1.0.0

# The config: the built-in marketplace off (no sync, no network), one model on a provider that is never called.
cat >"$H/config.toml" <<T
[[marketplace]]
name = "act101"
ref = ""

[[model]]
id = "ph1-model"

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
  source = "scripts/premises/run-PH1.sh: no request is made"

  [[model.route]]
  provider = "none"
  upstream_model = "ph1-model"

[provider.none]
kind = "api-key"
base_url = "http://127.0.0.1:9"
dialects = ["anthropic"]
key = "env:PH1_KEY"

T
for r in lead design plan triage review code read; do printf '[role.%s]\nmodel = "ph1-model"\n\n' "$r" >>"$H/config.toml"; done

ENVV="PATH=$STUB:/usr/bin:/bin HOME=$H ZYGO_CONFIG=$H/config.toml PH1_KEY=ph1-unused TERM=xterm-256color LANG=C.UTF-8"
# The approval of zygo-hud: `zygo marketplace add` with the answer y (a version approval, as with no terminal).
# shellcheck disable=SC2086
echo y | (cd "$R" && env -i $ENVV "$ZYGO_BIN" marketplace add "$M" --name ph1 --ref v1.0.0 --enable zygo-hud) >"$S/add.txt" 2>&1 ||
  { cat "$S/add.txt" >&2; echo "run-PH1: zygo marketplace add failed" >&2; exit 1; }

# A stub client, not an agent: `zygo claude` starts it in place of Claude Code. It saves the view.json and plugins.json
# that the launcher wrote to the session folder, and exits. The launch also makes the usage store with its tables and
# the precompiled file of zygo-hud, as for a real session.
cat >"$STUB/claude" <<'C'
#!/bin/sh
case "${1:-}" in --version) echo "2.1.336 (Claude Code)"; exit 0 ;; esac
cp "$ZYGO_SESSION_DIR/view.json" "$ZYGO_SESSION_DIR/plugins.json" "$PH1_SAVED/"
C
chmod +x "$STUB/claude"
# shellcheck disable=SC2086
(cd "$R" && env -i $ENVV PH1_SAVED="$SAVED" "$ZYGO_BIN" claude -- -p ph1) </dev/null >"$S/launch.txt" 2>&1 ||
  { cat "$S/launch.txt" >&2; echo "run-PH1: the launch with the stub client failed" >&2; exit 1; }
[ -s "$SAVED/plugins.json" ] && [ -s "$SAVED/view.json" ] ||
  { cat "$S/launch.txt" >&2; echo "run-PH1: the launch wrote no plugins.json or view.json" >&2; exit 1; }
[ -f "$H/.local/share/zygo/usage.db" ] || { echo "run-PH1: the launch made no usage store" >&2; exit 1; }
DIGEST=$(python3 -I -c 'import json,sys; p=json.load(open(sys.argv[1]))["plugins"]; assert [x["name"] for x in p]==["zygo-hud"], p; print(p[0]["digest"])' "$SAVED/plugins.json")

python3 -I - "$H" "$R" "$SAVED" "$DIGEST" "$ZYGO_BIN" "$RUNS" "$WARM" "$S/out.json" <<'PY'
import json, os, platform, shutil, statistics, subprocess, sys, time
home, repo, saved, digest, zygo, runs, warm, out = sys.argv[1:9]
runs, warm = int(runs), int(warm)
sessions = os.path.join(home, ".cache", "zygo", "sessions")

def session(name, plugins):
    # A session folder with the launcher's view.json, and its plugins.json for the hud arm.
    d = os.path.join(sessions, name)
    os.makedirs(d)
    shutil.copy(os.path.join(saved, "view.json"), d)
    if plugins:
        shutil.copy(os.path.join(saved, "plugins.json"), d)
    return d

arms = {"hud": session("ph1hud", True), "none": session("ph1none", False)}
# The status line input of Claude Code (the keys the HUD reads).
payload = json.dumps({"session_id": "ph1", "cwd": repo, "workspace": {"current_dir": repo, "project_dir": repo},
                      "model": {"id": "claude-opus-4-7", "display_name": "Opus 4.7"}, "version": "2.1.336",
                      "effort": "high"}).encode()

def env(d):
    return {"PATH": "/usr/bin:/bin", "HOME": home, "ZYGO_CONFIG": os.path.join(home, "config.toml"),
            "ZYGO_SESSION_DIR": d, "TERM": "xterm-256color", "COLUMNS": "200", "LANG": "C.UTF-8"}

def call(arm):
    t0 = time.perf_counter_ns()
    p = subprocess.run([zygo, "hook", "statusline"], input=payload, env=env(arms[arm]), cwd=repo, capture_output=True)
    t1 = time.perf_counter_ns()
    if p.returncode != 0:
        sys.exit(f"run-PH1: zygo hook statusline ({arm}) exit {p.returncode}: {p.stderr.decode(errors='replace')}")
    return (t1 - t0) / 1e6, p.stdout.decode(errors="replace")

cwasm_dir = os.path.join(home, ".cache", "zygo", "plugins")
# The launch wrote the precompiled file of zygo-hud.
cw = [f for f in os.listdir(cwasm_dir) if f.startswith(digest + "-") and f.endswith(".cwasm")] if os.path.isdir(cwasm_dir) else []
if len(cw) != 1:
    sys.exit(f"run-PH1: no precompiled file of zygo-hud after the launch: {cw}")
cwasm = os.path.join(cwasm_dir, cw[0])
mtime = os.stat(cwasm).st_mtime_ns

for _ in range(warm):
    call("hud"); call("none")
load_before = os.getloadavg()
hud, none = [], []
out_hud = out_none = None
for _ in range(runs):
    t, o = call("hud"); hud.append(round(t, 3)); out_hud = o
    t, o = call("none"); none.append(round(t, 3)); out_none = o
load_after = os.getloadavg()

if os.stat(cwasm).st_mtime_ns != mtime:
    sys.exit("run-PH1: the precompiled file was written again during the timed calls (a compile, not a load)")
log = ""
for a in arms.values():
    p = os.path.join(a, "log")
    log += open(p, errors="replace").read() if os.path.exists(p) else ""
faults = [l for l in log.splitlines() if "plugin" in l]
if faults:
    sys.exit(f"run-PH1: plugin lines in the session log: {faults[:3]}")
if out_hud == out_none:
    sys.exit("run-PH1: the hud arm printed the same status line as the arm with no plugin: zygo-hud gave no segment")

def strip(s):
    import re
    return re.sub(r"\x1b\[[0-9;]*m", "", s)

def cpu():
    try:
        for l in open("/proc/cpuinfo"):
            if l.startswith("model name"):
                return l.split(":", 1)[1].strip()
    except OSError:
        pass
    try:
        return subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip()
    except OSError:
        return ""

mh, mn = statistics.median(hud), statistics.median(none)
added = round(mh - mn, 3)
paired = round(statistics.median([a - b for a, b in zip(hud, none)]), 3)
json.dump({
    "hud": hud, "none": none, "median_hud_ms": round(mh, 3), "median_none_ms": round(mn, 3), "added_median_ms": added,
    "paired_median_ms": paired, "load_before": [round(x, 2) for x in load_before],
    "load_after": [round(x, 2) for x in load_after], "cpu": cpu(), "cpus": os.cpu_count(),
    "os": platform.system().lower(), "arch": platform.machine(), "cwasm": cw[0].split("-", 1)[1],
    "line_hud": strip(out_hud), "line_none": strip(out_none),
}, open(out, "w"))
PY

python3 -I - "$S/out.json" "$OUT" "$("$ZYGO_BIN" --version 2>/dev/null | head -n 1)" "$RUNS" "$WARM" "$(wc -c <"$HUD/zygo/plugin.wasm" | tr -d ' ')" "$HUD" <<'PY'
import datetime, json, os, sys, tomllib
src, out, zv, runs, warm, wasm_bytes = sys.argv[1:7]
m = json.load(open(src))
bound = 10.0
result = "pass" if m["added_median_ms"] < bound else "fail"
os.makedirs(out, exist_ok=True)
rec = {
  "premise": "PH1",
  "result": result,
  "spec": "plugin host design PH§8 PP1",
  "date": datetime.date.today().isoformat(),
  "platform": m["os"],
  "not_run": ["macos"] if m["os"] == "linux" else ["linux"],
  "bound": "the added time of zygo hook statusline with zygo-hud precompiled is under 10 ms at the median",
  "added_median_ms": m["added_median_ms"],
  "median_hud_ms": m["median_hud_ms"],
  "median_none_ms": m["median_none_ms"],
  "paired_median_ms": m["paired_median_ms"],
  "runs": int(runs), "warm": int(warm),
  "load_before": m["load_before"], "load_after": m["load_after"],
  "machine": {"os": m["os"], "arch": m["arch"], "cpu": m["cpu"], "cpus": m["cpus"]},
  "zygo": zv, "engine": m["cwasm"].removesuffix(".cwasm"), "plugin": "zygo-hud", "plugin_wasm_bytes": int(wasm_bytes),
  "segment_calls_per_render": len(tomllib.load(open(os.path.join(sys.argv[7], "zygo", "plugin.toml"), "rb"))["contributes"]["segments"]),
  "line_hud": m["line_hud"], "line_none": m["line_none"],
  "method": "scripts/premises/run-PH1.sh: arms timed in turns; time = process start to exit (python3 perf_counter_ns)",
}
json.dump(rec, open(os.path.join(out, "result.json"), "w"), indent=2, ensure_ascii=False)
open(os.path.join(out, "result.json"), "a").write("\n")
json.dump({"unit": "ms", "hud": m["hud"], "none": m["none"]}, open(os.path.join(out, "samples.json"), "w"))
open(os.path.join(out, "samples.json"), "a").write("\n")
print(f"run-PH1: {result}: added median {m['added_median_ms']} ms (hud {m['median_hud_ms']}, none {m['median_none_ms']}, "
      f"paired {m['paired_median_ms']}); load {m['load_before']} -> {m['load_after']}")
PY
