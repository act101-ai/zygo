#!/bin/sh
# Premise PH3 (plugin host design PH§8 PP3, D19, D26; node PH-25): the size of each first-party plugin after a release
# build. Pass: for each plugin, zygo/plugin.wasm is at most 16 MiB, the plugin folder is at most 20 MiB and each other
# file is at most 1 MiB (D19, PH§6.7).
#
# Usage: sh scripts/premises/run-PH3.sh [--commit <commit>] [--out <folder>]
#   --commit: default HEAD.
#   --out: the record folder (default fixtures/plugin-host/ph3); the script writes result.json.
# Method: `git archive` of the commit into a scratch folder of $TMPDIR (the repository and its target/ are not
# changed), then `sh scripts/build-plugins.sh` there (release mode, wasm32-wasip2, every plugin of plugins/). The size
# of a plugin folder is the sum of the bytes of the regular files under target/plugins/<name>/ (the marketplace plugin
# folder that build-plugins.sh writes). Needs: git, python3, cargo with the wasm32-wasip2 target of rust-toolchain.toml.
# The script removes the scratch folder on exit 0 and keeps it otherwise. Exit 0: the record is written (pass or
# fail); 1: the build or the measure failed; 2: usage.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
COMMIT=HEAD
OUT=$ROOT/fixtures/plugin-host/ph3
while [ $# -gt 0 ]; do
  case $1 in
    --commit) [ $# -ge 2 ] || { echo "run-PH3: --commit needs a value" >&2; exit 2; }; COMMIT=$2; shift 2 ;;
    --out) [ $# -ge 2 ] || { echo "run-PH3: --out needs a value" >&2; exit 2; }; OUT=$2; shift 2 ;;
    *) echo "run-PH3: usage: run-PH3.sh [--commit <commit>] [--out <folder>]" >&2; exit 2 ;;
  esac
done
C=$(git -C "$ROOT" rev-parse --verify "$COMMIT^{commit}") || { echo "run-PH3: no commit $COMMIT" >&2; exit 2; }
S=$(mktemp -d "${TMPDIR:-/tmp}/run-PH3.XXXXXX")
trap 'rc=$?; if [ $rc -eq 0 ]; then rm -rf "$S"; else echo "run-PH3: kept $S (exit $rc)" >&2; fi' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

mkdir -p "$S/src"
git -C "$ROOT" archive "$C" | tar -x -C "$S/src"
t0=$(date +%s)
sh "$S/src/scripts/build-plugins.sh" || { echo "run-PH3: the plugin build at $C failed" >&2; exit 1; }
t1=$(date +%s)
toolchain=$(cd "$S/src" && rustc --version)

python3 -I - "$S/src" "$OUT" "$C" "$(git -C "$ROOT" log -1 --format=%s "$C")" "$toolchain" "$((t1 - t0))" <<'PY'
import datetime, json, os, platform, sys

src, out, commit, subject, toolchain, secs = sys.argv[1:7]
MIB = 1 << 20
WASM_MAX, TOTAL_MAX, OTHER_MAX = 16 * MIB, 20 * MIB, 1 * MIB
plugins_dir = os.path.join(src, "plugins")
built = os.path.join(src, "target", "plugins")
names = sorted(n for n in os.listdir(plugins_dir) if os.path.isfile(os.path.join(plugins_dir, n, "zygo", "plugin.toml")))
if not names:
    sys.exit("run-PH3: no plugin in plugins/")
sizes, ok = {}, True
for n in names:
    root = os.path.join(built, n)
    wasm = os.path.join(root, "zygo", "plugin.wasm")
    if not os.path.isfile(wasm) or os.path.islink(wasm):
        sys.exit(f"run-PH3: {n}: no {wasm}")
    total, other_max, other_file = 0, 0, ""
    for d, _, files in os.walk(root):
        for f in files:
            p = os.path.join(d, f)
            if os.path.islink(p) or not os.path.isfile(p):
                sys.exit(f"run-PH3: {n}: {p} is not a regular file")
            b = os.path.getsize(p)
            total += b
            rel = os.path.relpath(p, root)
            if rel != os.path.join("zygo", "plugin.wasm") and b > other_max:
                other_max, other_file = b, rel
    wb = os.path.getsize(wasm)
    fits = wb <= WASM_MAX and total <= TOTAL_MAX and other_max <= OTHER_MAX
    ok = ok and fits
    sizes[n] = {
        "wasm_bytes": wb,
        "wasm_mib": round(wb / MIB, 3),
        "folder_bytes": total,
        "folder_mib": round(total / MIB, 3),
        "largest_other_file": other_file,
        "largest_other_bytes": other_max,
        "fits": fits,
    }
osn = platform.system().lower()
rec = {
    "premise": "PH3",
    "result": "pass" if ok else "fail",
    "spec": "plugin host design PH§8 PP3; D19",
    "date": datetime.date.today().isoformat(),
    "platform": osn,
    "machine": {"os": osn, "arch": platform.machine(), "cpus": os.cpu_count()},
    "commit": commit,
    "subject": subject,
    "toolchain": toolchain,
    "target": "wasm32-wasip2",
    "build_seconds": int(secs),
    "bound": {"wasm_bytes": WASM_MAX, "folder_bytes": TOTAL_MAX, "other_file_bytes": OTHER_MAX},
    "sizes": sizes,
    "method": "scripts/premises/run-PH3.sh: git archive of the commit, sh scripts/build-plugins.sh (release, wasm32-wasip2); "
              "folder bytes are the sum of the regular files of target/plugins/<name>/",
}
os.makedirs(out, exist_ok=True)
with open(os.path.join(out, "result.json"), "w") as f:
    json.dump(rec, f, indent=2, ensure_ascii=False)
    f.write("\n")
for n, s in sizes.items():
    print(f"run-PH3: {n}: wasm {s['wasm_bytes']} bytes ({s['wasm_mib']} MiB), folder {s['folder_bytes']} bytes "
          f"({s['folder_mib']} MiB), largest other file {s['largest_other_bytes']} bytes; {'fits' if s['fits'] else 'DOES NOT FIT'}")
print(f"run-PH3: {rec['result']}")
PY
