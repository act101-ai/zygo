#!/bin/sh
# Premise PH5 (plugin host design PH§8 PP5, D26; node PH-19): the proxy-path cost of one pass-through plugin stage.
# It times model requests through the local proxy of a `zygo claude` session whose active set holds one plugin with a
# pass-through proxy stage (`on-request` and `on-response` give `pass`), against the same requests of a session with no
# plugin, both on the mock upstream of lib.sh. Pass: the added time is under 1 ms at the median.
#
# Usage: sh scripts/premises/run-PH5.sh [--zygo <release zygo>] [--rounds <n>] [--requests <n>] [--warm <n>] [--out <folder>]
#   --zygo: default target/release/zygo (cargo build --release --locked -p zygo).
#   --rounds: launches of each arm, in turns (default 6); --requests: timed requests of each launch (default 100);
#   --warm: untimed requests at the start of each launch (default 5).
#   --out: the record folder (default fixtures/plugin-host/ph5); the script writes result.json and samples.json.
# Needs: python3, git, cargo with the wasm32-wasip2 target of rust-toolchain.toml and the crates of plugins/Cargo.lock
# in the cargo cache (sh scripts/build-plugins.sh fetches them); the plugin is built with --offline. No agent, no
# network, no key: the mock accepts only the dummy key of lib.sh.
#
# Setup, as a user has it: the plugin `ph5-pass` is built for wasm32-wasip2 in the scratch folder (its source is written
# here; it uses plugins/zygo-plugin-api), put in a local git marketplace, added and approved with `zygo marketplace add`
# in the home of the pass arm. The home of the none arm has no marketplace. Each launch is `zygo claude` whose client is
# a stub (a python3 program, not an agent): it reads the session token as Claude Code does (`apiKeyHelper` of the
# session's settings.json), then sends the requests to ANTHROPIC_BASE_URL with ANTHROPIC_CUSTOM_HEADERS on one
# keep-alive connection (TCP_NODELAY), one at a time, and times each from the send to the last byte of the streamed
# reply (python3 time.perf_counter_ns). The launches of the two arms run in turns (pass, none, pass, none, ...).
# Checks: every timed reply is 200; each usage row of the pass arm names the plugin set of ph5-pass alone and each row of
# the none arm a set with no plugin; no plugin fault row. usage_rows of the record: "<status> <rows>" of each arm.
set -eu
N2_AGENTS=" "   # no agent (lib.sh checks none): the client is the stub below
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
ROUNDS=6
REQS=100
WARM=5
OUT=$REPO_DIR/fixtures/plugin-host/ph5
while [ $# -gt 0 ]; do
  case $1 in
    --zygo) ZYGO_BIN=$2; shift 2 ;;
    --rounds) ROUNDS=$2; shift 2 ;;
    --requests) REQS=$2; shift 2 ;;
    --warm) WARM=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    *) echo "run-PH5: usage: run-PH5.sh [--zygo <bin>] [--rounds <n>] [--requests <n>] [--warm <n>] [--out <folder>]" >&2; exit 2 ;;
  esac
done
[ -x "$ZYGO_BIN" ] || { echo "run-PH5: no zygo at $ZYGO_BIN (cargo build --release --locked -p zygo)" >&2; exit 1; }
W=$N2_SCRATCH/ph5
mkdir -p "$W/bin" "$W/times" "$W/pass/src"
git_() { GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -c user.name=t -c user.email=t@t -c commit.gpgsign=false -c tag.gpgsign=false "$@"; }

# The plugin ph5-pass: a pass-through proxy stage. cargo runs in the repository, so rust-toolchain.toml picks the
# toolchain; the crate is its own workspace in the scratch folder, with the lock file of plugins/.
cat >"$W/pass/Cargo.toml" <<T
[package]
name = "ph5-pass"
version = "1.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
zygo-plugin-api = { path = "$REPO_DIR/plugins/zygo-plugin-api" }

[profile.release]
opt-level = "s"
lto = true
codegen-units = 1
debug = false
strip = true
panic = "abort"

[workspace]
T
cp "$REPO_DIR/plugins/Cargo.lock" "$W/pass/Cargo.lock"
cat >"$W/pass/src/lib.rs" <<T
//! ph5-pass: a proxy stage that gives \`pass\` for each request and each response (premise PH5).
zygo_plugin_api::wit_bindgen::generate!({
    path: "$REPO_DIR/crates/zygo-plugin-host/wit",
    inline: "package zygo:ph5; world pass { export zygo:host/proxy-stage@1.0.0; }",
    world: "zygo:ph5/pass",
    runtime_path: "zygo_plugin_api::wit_bindgen::rt",
});
use exports::zygo::host::proxy_stage::{Guest, RequestMeta, ResponseMeta, StageResult};
struct Pass;
impl Guest for Pass {
    fn on_request(_name: String, _meta: RequestMeta, _body: Vec<u8>) -> StageResult {
        StageResult::Pass
    }
    fn on_response(_name: String, _meta: ResponseMeta, _events: Vec<String>) -> StageResult {
        StageResult::Pass
    }
}
export!(Pass);
T
(cd "$REPO_DIR" && cargo build --quiet --offline --release --manifest-path "$W/pass/Cargo.toml" --target wasm32-wasip2 \
  --target-dir "$W/pass-target") || { echo "run-PH5: the build of ph5-pass failed" >&2; exit 1; }
WASM=$W/pass-target/wasm32-wasip2/release/ph5_pass.wasm
[ -f "$WASM" ] || { echo "run-PH5: the build wrote no $WASM" >&2; exit 1; }

# The local git marketplace ph5, tag v1.0.0.
M=$W/market/ph5
mkdir -p "$M/.claude-plugin" "$M/plugins/ph5-pass/.claude-plugin" "$M/plugins/ph5-pass/zygo"
cp "$WASM" "$M/plugins/ph5-pass/zygo/plugin.wasm"
printf '{"name":"ph5-pass","version":"1.0.0","description":"A pass-through proxy stage."}\n' >"$M/plugins/ph5-pass/.claude-plugin/plugin.json"
printf 'name = "ph5-pass"\nversion = "1.0.0"\ninterface = [1]\nwasm = "plugin.wasm"\n\n[contributes]\nstages = ["pass"]\n' \
  >"$M/plugins/ph5-pass/zygo/plugin.toml"
printf '{"name":"ph5","owner":{"name":"ph5"},"plugins":[{"name":"ph5-pass","source":"./plugins/ph5-pass","description":"A pass-through proxy stage.","version":"1.0.0"}]}\n' \
  >"$M/.claude-plugin/marketplace.json"
git_ -C "$M" init -q -b main
git_ -C "$M" add -A
git_ -C "$M" commit -q -m ph5
git_ -C "$M" tag v1.0.0

# The stub client.
cat >"$W/bin/claude" <<'C'
#!/bin/sh
case "${1:-}" in --version) echo "2.1.336 (Claude Code)"; exit 0 ;; esac
exec python3 -I - "$@" <<'PY'
import http.client, json, os, socket, subprocess, sys, time, urllib.parse
args = sys.argv[1:]
settings = json.load(open(args[args.index("--settings") + 1]))
token = subprocess.run(settings["apiKeyHelper"], shell=True, capture_output=True, text=True).stdout.strip()
base = urllib.parse.urlsplit(os.environ["ANTHROPIC_BASE_URL"])
hdr = {"content-type": "application/json", "anthropic-version": "2023-06-01", "x-api-key": token}
for line in os.environ.get("ANTHROPIC_CUSTOM_HEADERS", "").splitlines():
    k, _, v = line.partition(":")
    hdr[k.strip()] = v.strip()
body = json.dumps({"model": "lead", "max_tokens": 64, "stream": True,
                   "system": [{"type": "text", "text": "You are the stub client of premise PH5."}],
                   "messages": [{"role": "user", "content": "ph5 " * 500}]}).encode()

def conn():
    c = http.client.HTTPConnection(base.hostname, base.port)
    c.connect()
    c.sock.setsockopt(socket.IPPROTO_TCP, socket.TCP_NODELAY, 1)
    return c

c = conn()
times, status = [], []
warm, n = int(os.environ["PH5_WARM"]), int(os.environ["PH5_N"])
for i in range(warm + n):
    t0 = time.perf_counter_ns()
    c.request("POST", base.path.rstrip("/") + "/v1/messages", body=body, headers=hdr)
    r = c.getresponse()
    r.read()
    t = (time.perf_counter_ns() - t0) / 1e6
    if i >= warm:
        times.append(round(t, 3))
        status.append(r.status)
    if r.will_close:
        c.close()
        c = conn()
json.dump({"times": times, "status": status}, open(os.environ["PH5_OUT"], "w"))
PY
C
chmod +x "$W/bin/claude"
TOOL_PATH="$W/bin:$TOOL_PATH"

# The two homes on one mock.
live_run ph5-none
start_mock
MOCK_RUN=$RUN
mock_config "$RUN/zygo.toml"
printf '[[marketplace]]\nname = "act101"\nref = ""\n' >>"$RUN/zygo.toml"
NONE_RUN=$RUN NONE_H=$H NONE_R=$R
live_run ph5-pass
mock_config "$RUN/zygo.toml"
printf '[[marketplace]]\nname = "act101"\nref = ""\n' >>"$RUN/zygo.toml"
PASS_RUN=$RUN PASS_H=$H PASS_R=$R
echo y | live_exec "$ZYGO_BIN" marketplace add "$M" --name ph5 --ref v1.0.0 --enable ph5-pass >"$W/add.txt" 2>&1 ||
  { cat "$W/add.txt" >&2; echo "run-PH5: zygo marketplace add failed" >&2; exit 1; }

# arm <name>: select the home of the arm.
arm() {
  case $1 in
    pass) RUN=$PASS_RUN H=$PASS_H R=$PASS_R ;;
    none) RUN=$NONE_RUN H=$NONE_H R=$NONE_R ;;
  esac
}
LOAD_BEFORE=$(uptime | sed 's/.*load average[s]*: *//')
i=1
while [ "$i" -le "$ROUNDS" ]; do
  for a in pass none; do
    arm "$a"
    LIVE_VARS="PH5_N=$REQS PH5_WARM=$WARM PH5_OUT=$W/times/$a-$i.json" run_zygo claude -- -p ph5 </dev/null >"$W/launch-$a-$i.txt" 2>&1 ||
      { cat "$W/launch-$a-$i.txt" >&2; echo "run-PH5: launch $a $i failed" >&2; exit 1; }
    [ -s "$W/times/$a-$i.json" ] || { cat "$W/launch-$a-$i.txt" >&2; echo "run-PH5: launch $a $i timed nothing" >&2; exit 1; }
  done
  i=$((i + 1))
done
LOAD_AFTER=$(uptime | sed 's/.*load average[s]*: *//')
RUN=$MOCK_RUN
stop_mock

for a in pass none; do
  arm "$a"
  sqlite3 "$H/.local/share/zygo/usage.db" "select coalesce((select group_concat(plugin) from plugin_sets s where s.set_id = r.plugin_set), '-') || ' ' || r.status || ' ' || count(*) from requests r group by r.plugin_set, r.status" >"$W/rows-$a.txt"
  sqlite3 "$H/.local/share/zygo/usage.db" "select count(*) from plugin_faults" >"$W/faults-$a.txt"
done

python3 -I - "$W" "$OUT" "$ROUNDS" "$REQS" "$WARM" "$LOAD_BEFORE" "$LOAD_AFTER" "$("$ZYGO_BIN" --version 2>/dev/null | head -n 1)" \
  "$(wc -c <"$WASM" | tr -d ' ')" <<'PY'
import datetime, json, os, platform, statistics, subprocess, sys
w, out, rounds, reqs, warm, lb, la, zv, wasm_bytes = sys.argv[1:10]
rounds = int(rounds)
data = {a: [json.load(open(os.path.join(w, "times", f"{a}-{i}.json"))) for i in range(1, rounds + 1)] for a in ("pass", "none")}
for a, launches in data.items():
    bad = [s for l in launches for s in l["status"] if s != 200]
    if bad:
        sys.exit(f"run-PH5: {a}: replies that are not 200: {bad[:5]}")
rows = {a: open(os.path.join(w, f"rows-{a}.txt")).read().split("\n") for a in ("pass", "none")}
rows = {a: [r for r in v if r] for a, v in rows.items()}
faults = {a: int(open(os.path.join(w, f"faults-{a}.txt")).read().strip() or 0) for a in ("pass", "none")}
# Each line: the plugins of the row's set (- for none), the status, the count.
if len(rows["pass"]) != 1 or not rows["pass"][0].startswith("ph5-pass 200 "):
    sys.exit(f"run-PH5: the pass arm's usage rows are not all 200 rows of the set of ph5-pass: {rows['pass']}")
if len(rows["none"]) != 1 or not rows["none"][0].startswith("- 200 "):
    sys.exit(f"run-PH5: the none arm's usage rows are not all 200 rows of a set with no plugin: {rows['none']}")
if faults["pass"] or faults["none"]:
    sys.exit(f"run-PH5: plugin fault rows: {faults}")
p = [t for l in data["pass"] for t in l["times"]]
n = [t for l in data["none"] for t in l["times"]]
mp, mn = statistics.median(p), statistics.median(n)
added = round(mp - mn, 3)
per_round = [round(statistics.median(a["times"]) - statistics.median(b["times"]), 3) for a, b in zip(data["pass"], data["none"])]

def cpu():
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    try:
        return subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True, text=True).stdout.strip()
    except OSError:
        return ""

def load(s):
    return [float(x) for x in s.replace(",", " ").split()[:3]]

result = "pass" if added < 1.0 else "fail"
osn = platform.system().lower()
rec = {
    "premise": "PH5",
    "result": result,
    "spec": "plugin host design PH§8 PP5",
    "date": datetime.date.today().isoformat(),
    "platform": osn,
    "bound": "the added time of one request through a pass-through plugin stage is under 1 ms at the median",
    "added_median_ms": added,
    "median_pass_ms": round(mp, 3),
    "median_none_ms": round(mn, 3),
    "added_median_per_round_ms": per_round,
    "rounds": rounds, "requests_per_launch": int(reqs), "warm_per_launch": int(warm),
    "load_before": load(lb), "load_after": load(la),
    "machine": {"os": osn, "arch": platform.machine(), "cpu": cpu(), "cpus": os.cpu_count()},
    "zygo": zv, "plugin": "ph5-pass", "plugin_wasm_bytes": int(wasm_bytes),
    "usage_rows": {"pass": rows["pass"][0].split(" ", 1)[1], "none": rows["none"][0].split(" ", 1)[1]},
    "plugin_fault_rows": 0,
    "method": "scripts/premises/run-PH5.sh: launches of the two arms in turns; time = send to the last byte of the streamed reply",
}
os.makedirs(out, exist_ok=True)
with open(os.path.join(out, "result.json"), "w") as f:
    json.dump(rec, f, indent=2, ensure_ascii=False)
    f.write("\n")
with open(os.path.join(out, "samples.json"), "w") as f:
    json.dump({"unit": "ms", "pass": [l["times"] for l in data["pass"]], "none": [l["times"] for l in data["none"]]}, f)
    f.write("\n")
print(f"run-PH5: {result}: added median {added} ms (pass {round(mp, 3)}, none {round(mn, 3)}; per round {per_round}); load {lb} -> {la}")
PY
