#!/bin/sh
# Premise PH4 (plugin host design PH§8 PP4, PH§6.10, D26; node PH-25): two release builds of one plugin give the same
# digest. PP4 asks for two machines. One run of this script is one machine: it builds the plugin in two clean
# checkouts on this machine and compares the two sha256 digests of zygo/plugin.wasm. The second machine runs the
# --expect form with the digest of the record.
#
# Usage: sh scripts/premises/run-PH4.sh [--commit <commit>] [--plugin <name>] [--out <folder>]
#        sh scripts/premises/run-PH4.sh --expect <sha256> [--commit <commit>] [--plugin <name>]
#   --commit: default HEAD. --plugin: default zygo-work.
#   --out: the record folder (default fixtures/plugin-host/ph4); the script writes result.json.
#   --expect: the second-machine form: one clean checkout, one build, and a compare with <sha256> (the digest of the
#     record). It prints `run-PH4: second machine: same|differs ...` and writes no record (the operator copies the
#     line into the record and the row). Exit 0: same; 1: differs or the build failed.
# Method: each checkout is `git worktree add --detach` of the commit into a scratch folder of $TMPDIR, with the other
# checkout at a different path; each build is `sh scripts/build-plugins.sh <plugin>` of that checkout, so each has its
# own target/ folder (no shared build state). The repository's own target/ is not changed. Needs: git, python3, cargo
# with the wasm32-wasip2 target of rust-toolchain.toml. On exit the script removes the worktrees (`git worktree
# remove --force`); it removes the scratch folder on exit 0 and keeps it otherwise.
# Exit 0: the record is written (pass or fail), or (--expect) the digest is the same; 1: a build failed, or (--expect)
# the digest differs; 2: usage.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
COMMIT=HEAD
PLUGIN=zygo-work
OUT=$ROOT/fixtures/plugin-host/ph4
EXPECT=""
usage() { echo "run-PH4: usage: run-PH4.sh [--commit <commit>] [--plugin <name>] [--out <folder>] [--expect <sha256>]" >&2; exit 2; }
while [ $# -gt 0 ]; do
  case $1 in
    --commit | --plugin | --out | --expect) [ $# -ge 2 ] || usage ;;
  esac
  case $1 in
    --commit) COMMIT=$2; shift 2 ;;
    --plugin) PLUGIN=$2; shift 2 ;;
    --out) OUT=$2; shift 2 ;;
    --expect) EXPECT=$2; shift 2 ;;
    *) usage ;;
  esac
done
case $PLUGIN in '' | */* | .*) echo "run-PH4: bad plugin name: $PLUGIN" >&2; exit 2 ;; esac
if [ -n "$EXPECT" ]; then
  case $EXPECT in *[!0-9a-f]*) echo "run-PH4: --expect is not a lower-case sha256 digest" >&2; exit 2 ;; esac
  [ "${#EXPECT}" -eq 64 ] || { echo "run-PH4: --expect is not a lower-case sha256 digest" >&2; exit 2; }
fi
C=$(git -C "$ROOT" rev-parse --verify "$COMMIT^{commit}") || { echo "run-PH4: no commit $COMMIT" >&2; exit 2; }
git -C "$ROOT" cat-file -e "$C:plugins/$PLUGIN/zygo/plugin.toml" 2>/dev/null ||
  { echo "run-PH4: no plugin $PLUGIN at $C" >&2; exit 2; }
S=$(mktemp -d "${TMPDIR:-/tmp}/run-PH4.XXXXXX")
cleanup() {
  for w in "$S/a" "$S/b"; do
    [ -d "$w" ] && git -C "$ROOT" worktree remove --force "$w" >/dev/null 2>&1
  done
  return 0
}
trap 'rc=$?; cleanup; if [ $rc -eq 0 ]; then rm -rf "$S"; else echo "run-PH4: kept $S (exit $rc)" >&2; fi' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fact() { awk -F'\t' -v k="$2" '$1 == k { print $2; exit }' "$1"; }
sha() { python3 -I -c 'import hashlib, sys; print(hashlib.sha256(open(sys.argv[1], "rb").read()).hexdigest())' "$1"; }

# build <name>: a clean checkout $S/<name> of $C, one build of $PLUGIN there; writes $S/<name>.facts.
build() {
  w=$S/$1
  git -C "$ROOT" worktree add --quiet --detach "$w" "$C" || { echo "run-PH4: git worktree add $w failed" >&2; exit 1; }
  t0=$(date +%s)
  sh "$w/scripts/build-plugins.sh" "$PLUGIN" || { echo "run-PH4: the build of $PLUGIN in $w failed" >&2; exit 1; }
  t1=$(date +%s)
  f=$w/target/plugins/$PLUGIN/zygo/plugin.wasm
  [ -f "$f" ] || { echo "run-PH4: the build wrote no $f" >&2; exit 1; }
  {
    printf 'checkout\t%s\n' "$1"
    printf 'sha256\t%s\n' "$(sha "$f")"
    printf 'bytes\t%s\n' "$(wc -c <"$f" | tr -d ' ')"
    printf 'build_seconds\t%s\n' "$((t1 - t0))"
  } >"$S/$1.facts"
  echo "run-PH4: checkout $1: $(fact "$S/$1.facts" sha256)" >&2
}

if [ -n "$EXPECT" ]; then
  build a
  got=$(fact "$S/a.facts" sha256)
  if [ "$got" = "$EXPECT" ]; then
    echo "run-PH4: second machine: same $got ($PLUGIN at $C, $(uname -s) $(uname -m), $(cd "$S/a" && rustc --version))"
    exit 0
  fi
  echo "run-PH4: second machine: differs: got $got, expected $EXPECT ($PLUGIN at $C, $(uname -s) $(uname -m), $(cd "$S/a" && rustc --version))"
  exit 1
fi

build a
build b
toolchain=$(cd "$S/a" && rustc --version)

python3 -I - "$S/a.facts" "$S/b.facts" "$OUT" "$C" "$(git -C "$ROOT" log -1 --format=%s "$C")" "$toolchain" "$PLUGIN" <<'PY'
import datetime, json, os, platform, sys

def facts(p):
    d = dict(line.rstrip("\n").split("\t", 1) for line in open(p) if "\t" in line)
    for k in ("bytes", "build_seconds"):
        d[k] = int(d[k])
    return d

a, b = facts(sys.argv[1]), facts(sys.argv[2])
out, commit, subject, toolchain, plugin = sys.argv[3:8]
same = a["sha256"] == b["sha256"]
osn = platform.system().lower()
rec = {
    "premise": "PH4",
    "result": "pass" if same else "fail",
    "spec": "plugin host design PH§8 PP4, PH§6.10",
    "date": datetime.date.today().isoformat(),
    "platform": osn,
    "machine": {"os": osn, "arch": platform.machine(), "cpus": os.cpu_count()},
    "commit": commit,
    "subject": subject,
    "toolchain": toolchain,
    "target": "wasm32-wasip2",
    "plugin": plugin,
    "digests": {"first_checkout": a["sha256"], "second_checkout": b["sha256"]},
    "builds": [a, b],
    "same": same,
    "second_machine": {
        "result": "not run",
        "reason": "the executor has one machine and cannot start CI",
        "command": f"sh scripts/premises/run-PH4.sh --commit {commit} --plugin {plugin} --expect {a['sha256']}",
        "where": "a checkout that holds scripts/premises/run-PH4.sh, on a second machine",
    },
    "method": "scripts/premises/run-PH4.sh: two git worktree checkouts of the commit at two paths, "
              f"sh scripts/build-plugins.sh {plugin} in each (release, wasm32-wasip2, own target/), sha256 of zygo/plugin.wasm",
}
os.makedirs(out, exist_ok=True)
with open(os.path.join(out, "result.json"), "w") as f:
    json.dump(rec, f, indent=2, ensure_ascii=False)
    f.write("\n")
print(f"run-PH4: {plugin} at {commit}: first {a['sha256']}, second {b['sha256']}: {rec['result']} (second machine: not run)")
PY
