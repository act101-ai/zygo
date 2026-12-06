#!/bin/sh
# Premise PH2 (plugin host design PH§8 PP2, D26; node PH-19): the size of the release `zygo` binary before and after
# the plugin engine. No pass bound: the operator reads the record (result "recorded").
#
# Usage: sh scripts/premises/run-PH2.sh [--before <commit>] [--after <commit>] [--out <folder>]
#   --before: default 292480d3 (work(PH-1): start, the plugin-host commit before the engine of node PH-1).
#   --after: default HEAD.
#   --out: the record folder (default fixtures/plugin-host/ph2); the script writes result.json.
# For each commit: `git archive` of the commit into a scratch folder of $TMPDIR (the repository is not changed), then
# `cargo build --release --locked -p zygo` there with a target folder of its own, on the toolchain of that tree's
# rust-toolchain.toml. The record holds the size of each binary as built, and of a copy after `strip` (when strip is on
# PATH), the commits, the toolchain, the engine (the wasmtime line of Cargo.lock) and the load average at the start and
# at the end of each build. The script removes the scratch folder on exit 0 and keeps it otherwise.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
BEFORE=292480d3
AFTER=HEAD
OUT=$ROOT/fixtures/plugin-host/ph2
while [ $# -gt 0 ]; do
  case $1 in
    --before) BEFORE=$2; shift 2 ;;
    --after) AFTER=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    *) echo "run-PH2: usage: run-PH2.sh [--before <commit>] [--after <commit>] [--out <folder>]" >&2; exit 2 ;;
  esac
done
S=$(mktemp -d "${TMPDIR:-/tmp}/run-PH2.XXXXXX")
trap 'rc=$?; if [ $rc -eq 0 ]; then rm -rf "$S"; else echo "run-PH2: kept $S (exit $rc)" >&2; fi' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

load() { uptime | sed 's/.*load average[s]*: *//'; }

# build <name> <commit>: writes $S/<name>.facts (one "key<TAB>value" line each).
build() {
  c=$(git -C "$ROOT" rev-parse --verify "$2^{commit}")
  d=$S/$1
  mkdir -p "$d/src"
  git -C "$ROOT" archive "$c" | tar -x -C "$d/src"
  l0=$(load)
  t0=$(date +%s)
  (cd "$d/src" && CARGO_TARGET_DIR="$d/target" cargo build --quiet --release --locked -p zygo) ||
    { echo "run-PH2: the build at $c failed" >&2; exit 1; }
  t1=$(date +%s)
  l1=$(load)
  bin=$d/target/release/zygo
  [ -x "$bin" ] || { echo "run-PH2: the build at $c wrote no zygo" >&2; exit 1; }
  size=$(wc -c <"$bin" | tr -d ' ')
  stripped=""
  if command -v strip >/dev/null 2>&1; then
    cp "$bin" "$d/zygo.stripped" && strip "$d/zygo.stripped" && stripped=$(wc -c <"$d/zygo.stripped" | tr -d ' ')
  fi
  engine=$(awk '/^name = "wasmtime"$/ { getline; gsub(/"/, "", $3); print $3; exit }' "$d/src/Cargo.lock")
  toolchain=$(cd "$d/src" && rustc --version)
  {
    printf 'commit\t%s\n' "$c"
    printf 'subject\t%s\n' "$(git -C "$ROOT" log -1 --format=%s "$c")"
    printf 'bytes\t%s\n' "$size"
    printf 'stripped_bytes\t%s\n' "$stripped"
    printf 'wasmtime\t%s\n' "${engine:-none}"
    printf 'toolchain\t%s\n' "$toolchain"
    printf 'build_seconds\t%s\n' "$((t1 - t0))"
    printf 'load_start\t%s\n' "$l0"
    printf 'load_end\t%s\n' "$l1"
  } >"$S/$1.facts"
  echo "run-PH2: $1 $c: $size bytes (stripped ${stripped:-?}), $((t1 - t0)) s, load $l0 -> $l1" >&2
}

build before "$BEFORE"
build after "$AFTER"

python3 -I - "$S/before.facts" "$S/after.facts" "$OUT" <<'PY'
import datetime, json, os, platform, subprocess, sys

def facts(p):
    d = dict(line.rstrip("\n").split("\t", 1) for line in open(p) if "\t" in line)
    for k in ("bytes", "stripped_bytes", "build_seconds"):
        d[k] = int(d[k]) if d.get(k) else None
    for k in ("load_start", "load_end"):
        d[k] = [float(x) for x in d[k].replace(",", " ").split()[:3]]
    return d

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

b, a, out = facts(sys.argv[1]), facts(sys.argv[2]), sys.argv[3]
mib = lambda n: round(n / (1 << 20), 2) if n is not None else None
diff = lambda x, y: (y - x) if x is not None and y is not None else None
osn = platform.system().lower()
rec = {
    "premise": "PH2",
    "result": "recorded",
    "spec": "plugin host design PH§8 PP2",
    "date": datetime.date.today().isoformat(),
    "platform": osn,
    "target": f"{platform.machine()}-{osn} (host target; the other targets of release.yml were not built)",
    "bound": "none: the operator reads the two sizes",
    "before": {**b, "mib": mib(b["bytes"]), "stripped_mib": mib(b["stripped_bytes"])},
    "after": {**a, "mib": mib(a["bytes"]), "stripped_mib": mib(a["stripped_bytes"])},
    "added_bytes": diff(b["bytes"], a["bytes"]),
    "added_mib": mib(diff(b["bytes"], a["bytes"])),
    "added_stripped_bytes": diff(b["stripped_bytes"], a["stripped_bytes"]),
    "added_stripped_mib": mib(diff(b["stripped_bytes"], a["stripped_bytes"])),
    "machine": {"os": osn, "arch": platform.machine(), "cpu": cpu(), "cpus": os.cpu_count()},
    "method": "scripts/premises/run-PH2.sh: git archive of each commit, cargo build --release --locked -p zygo; bytes as built, and after strip",
}
os.makedirs(out, exist_ok=True)
with open(os.path.join(out, "result.json"), "w") as f:
    json.dump(rec, f, indent=2, ensure_ascii=False)
    f.write("\n")
print(f"run-PH2: recorded: before {b['bytes']} bytes ({mib(b['bytes'])} MiB), after {a['bytes']} bytes ({mib(a['bytes'])} MiB), "
      f"added {rec['added_bytes']} bytes; stripped {b['stripped_bytes']} -> {a['stripped_bytes']}")
PY
