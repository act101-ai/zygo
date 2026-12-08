#!/bin/sh
# Tests of ver_ge (scripts/premises/ver.sh), the agent version rule of pinned_agents
# (scripts/premises/live.sh) and the agent row rule of scripts/check-premises.sh (node PRB-2:
# a pinned agent version is a minimum; act-lite stays exact), and its SP rows and `git:` header
# (node MS-25), and its ST rows and failed-ST-row note rule (node SX-10), and its failed P, Q, ST and PW
# row note text and date shape (node FX-32).
# Usage: sh scripts/premises/ver_test.sh   ->  "ver tests: ok (<n>)", exit 0
# No agent, no network; not run by CI. Stub claude and opencode programs print fixed text.
set -u
unset N2_SCRATCH N2_SCRATCH_OWN
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
SH=$(command -v dash || command -v sh)
T=$(mktemp -d)
trap 'chmod -R u+rwx "$T"; rm -rf "$T"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
n=0 bad=0
ok() { n=$((n + 1)); printf 'ok: %s\n' "$1"; }
no() { n=$((n + 1)); bad=$((bad + 1)); printf 'FAIL: %s (%s)\n' "$1" "$2"; }
NL='
'

# --- V: ver_ge exit status --------------------------------------------------------------------
# vcase <case> <want 0|1> <have> <min>
vcase() {
  name="$1 ver_ge '$(printf '%s' "$3" | tr '\n' '|')' '$4' -> $2"
  if [ ! -f "$HERE/ver.sh" ]; then no "$name" "ver.sh missing"; return; fi
  ( . "$HERE/ver.sh"; ver_ge "$3" "$4" )
  rc=$?
  if [ "$rc" -eq "$2" ]; then ok "$name"; else no "$name" "exit $rc"; fi
}
vcase V1 0 2.1.330 2.1.328
vcase V2 0 2.1.328 2.1.328
vcase V3 0 2.2 2.1.328
vcase V4 0 2.1.0 2.1
vcase V5 0 2.1 2.1.0
vcase V6 0 2.1.1000 2.1.328
vcase V7 0 10.0.0 9.9.9
vcase V8 0 1.18.16 1.18.16
vcase V9 0 2.01 2.1
vcase V10 0 2.1 2.01
vcase V11 0 9007199254740993 9007199254740992
vcase V12 1 2.1.327 2.1.328
vcase V13 1 1.15.7 1.18.16
vcase V14 1 1.9.0 1.18.16
vcase V15 1 "" 2.1.328
vcase V16 1 "2.1.330 (Claude Code)" 2.1.328
vcase V17 1 v2.1.330 2.1.328
vcase V18 1 2..1 2.1
vcase V19 1 2.1.330 ""
vcase V20 1 "2.1.330${NL}2.1.331" 2.1.328
vcase V21 1 2.1.99999999999999999 2.1.100000000000000000
vcase V22 1 9007199254740992 9007199254740993
vcase V23 1 .1 1
vcase V24 1 1. 1
vcase V25 1 1..2 1
# V26-V28 (round 2): a 32-digit field compares; a longer field fails closed, and at once.
D32=12345678901234567890123456789012
vcase V26 0 "$D32" "$D32"
vcase V27 1 "1${D32}" 1
BIG=$(printf '%20000s' '' | tr ' ' 1)
name="V28 ver_ge <20000-digit field> <same> -> 1 within 2 s"
if [ ! -f "$HERE/ver.sh" ]; then no "$name" "ver.sh missing"
else
  rm -f "$T/v26.rc"
  ( ( . "$HERE/ver.sh"; ver_ge "$BIG" "$BIG" ); echo $? >"$T/v26.rc" ) &
  bp=$!
  i=0
  while [ ! -s "$T/v26.rc" ] && [ "$i" -lt 20 ]; do i=$((i + 1)); sleep 0.1; done
  if [ ! -s "$T/v26.rc" ]; then
    pkill -KILL -P "$bp" 2>/dev/null; kill -s KILL "$bp" 2>/dev/null; wait "$bp" 2>/dev/null
    no "$name" "not done in 2 s"
  elif [ "$(cat "$T/v26.rc")" = 1 ]; then ok "$name"
  else no "$name" "exit $(cat "$T/v26.rc")"; fi
fi

# --- X: ver_ge changes no variable of the caller; sourcing ver.sh needs nothing on PATH ----------
if [ ! -f "$HERE/ver.sh" ]; then
  no "X1 ver_ge keeps the caller's short variables" "ver.sh missing"
  no "X2 ver.sh sources with an empty PATH" "ver.sh missing"
else
  out=$( . "$HERE/ver.sh"; a=keep b=keep c=keep d=keep i=keep m=keep n=keep p=keep q=keep v=keep x=keep
    ver_ge 2.1.330 2.1.328; ver_ge 2.01.9 2.1.10 || true
    echo "$a $b $c $d $i $m $n $p $q $v $x" )
  want="keep keep keep keep keep keep keep keep keep keep keep"
  if [ "$out" = "$want" ]; then ok "X1 ver_ge keeps the caller's short variables"
  else no "X1 ver_ge keeps the caller's short variables" "got: $out"; fi
  out=$(env PATH= "$SH" -c ". '$HERE/ver.sh'; command -v ver_ge >/dev/null && echo ok" 2>&1)
  rc=$?
  if [ "$rc" -eq 0 ] && [ "$out" = ok ]; then ok "X2 ver.sh sources with an empty PATH"
  else no "X2 ver.sh sources with an empty PATH" "exit $rc, output: $out"; fi
fi

# --- P: pinned_agents --------------------------------------------------------------------------
PREMISES_DIR=$HERE REPO_DIR=$REPO N2_SCRATCH=$T/s
CLAUDE_BIN=$T/claude OPENCODE_BIN=$T/opencode
mkdir -p "$N2_SCRATCH"
printf '#!/bin/sh\ncat '"'"'%s/cc.txt'"'"'\n' "$T" >"$CLAUDE_BIN"
printf '#!/bin/sh\ncat '"'"'%s/oc.txt'"'"'\n' "$T" >"$OPENCODE_BIN"
chmod +x "$CLAUDE_BIN" "$OPENCODE_BIN"
pdefaults() { printf '%s\n' '2.1.334 (Claude Code)' >"$T/cc.txt"; printf '%s\n' '2.4.3' >"$T/oc.txt"; }
# prun: run pinned_agents with cc.txt and oc.txt as they are; sets rc, output in $T/p.out.
prun() {
  ( . "$HERE/live.sh"; pinned_agents; echo "$LIVE_VER $LIVE_CC_VER $LIVE_OC_VER"
    sh -c 'echo "$LIVE_CC_VER $LIVE_OC_VER"' ) >"$T/p.out" 2>&1
  rc=$?
}
# pcheck <name> <want rc> <fixed text the output must hold | =first line exactly>
pcheck() {
  if [ "$rc" -ne "$2" ]; then no "$1" "exit $rc: $(head -n 3 "$T/p.out" | tr '\n' '|')"; return 1; fi
  case "$3" in
    =*) l=$(head -n 1 "$T/p.out")
      [ "$l" = "${3#=}" ] || { no "$1" "first line: $l"; return 1; } ;;
    *) grep -qF -- "$3" "$T/p.out" || { no "$1" "output lacks: $3; has: $(head -n 3 "$T/p.out" | tr '\n' '|')"; return 1; } ;;
  esac
  return 0
}
pdefaults; prun
if pcheck "P1 at or above both pins, versions exported" 0 "=2.1.334 2.1.334 2.4.3"; then
  if [ "$(cat "$T/p.out")" = "2.1.334 2.1.334 2.4.3${NL}2.1.334 2.4.3" ]; then ok "P1 at or above both pins, versions exported"
  else no "P1 at or above both pins, versions exported" "output: $(tr '\n' '|' <"$T/p.out")"; fi
fi

pdefaults; printf '%s\n' '2.1.332 (Claude Code)' >"$T/cc.txt"; printf '%s\n' '2.4.5 (OpenCode)' >"$T/oc.txt"; prun
pcheck "P2 the pin and a later opencode with a suffix word" 0 "=2.1.332 2.1.332 2.4.5" && ok "P2 the pin and a later opencode with a suffix word"

pdefaults; printf '%s\n' '2.1.331 (Claude Code)' >"$T/cc.txt"; prun
pcheck "P3 claude below the pin" 1 "live: claude is 2.1.331 (Claude Code); the minimum is 2.1.332" && ok "P3 claude below the pin"

pdefaults; printf '%s\n' '2.4.2' >"$T/oc.txt"; prun
pcheck "P4 opencode below the pin" 1 "live: opencode is 2.4.2; the minimum is 2.4.3" && ok "P4 opencode below the pin"

pdefaults; : >"$T/cc.txt"; prun
pcheck "P5 empty claude output" 1 "the minimum is 2.1.332" && ok "P5 empty claude output"

pdefaults; printf '%s\n' '2.1.332 (Claude Code)' 'extra' >"$T/cc.txt"; prun
if pcheck "P6 two-line claude output" 1 "live: claude is 2.1.332 (Claude Code); the minimum is 2.1.332"; then
  if grep -qF extra "$T/p.out"; then no "P6 two-line claude output" "output shows the second line"
  else ok "P6 two-line claude output"; fi
fi

pdefaults; printf '%s\n' 'unknown' >"$T/oc.txt"; prun
pcheck "P7 non-numeric opencode output" 1 "the minimum is 2.4.3" && ok "P7 non-numeric opencode output"

pdefaults; printf '\t 2.1.334 (Claude Code) \r\n' >"$T/cc.txt"; printf '2.4.3\r\n' >"$T/oc.txt"; prun
pcheck "P8 leading blanks, trailing blank and CR removed" 0 "=2.1.334 2.1.334 2.4.3" && ok "P8 leading blanks, trailing blank and CR removed"

pdefaults; printf '%s\n' '2.5.0-beta' >"$T/oc.txt"; prun
pcheck "P9 prerelease above the pin" 0 "=2.1.334 2.1.334 2.5.0-beta" && ok "P9 prerelease above the pin"

pdefaults; printf '%s\n' '2.4.3-beta' >"$T/oc.txt"; prun
pcheck "P10 prerelease of the pin" 1 "live: opencode is 2.4.3-beta; the minimum is 2.4.3" && ok "P10 prerelease of the pin"

pdefaults; printf '2.1.334\r\nextra\n' >"$T/cc.txt"; prun
pcheck "P11 CR line then a second line" 1 "live: claude is 2.1.334; the minimum is 2.1.332" && ok "P11 CR line then a second line"

pdefaults; printf '%s\n' '2.1.332+build.5 (Claude Code)' >"$T/cc.txt"; prun
pcheck "P12 build suffix ignored" 0 "=2.1.332 2.1.332 2.4.3" && ok "P12 build suffix ignored"

pdefaults; printf '2.1.0\033[31mX\r\n' >"$T/cc.txt"; prun
if pcheck "P13 control characters removed from the message" 1 "live: claude is 2.1.0[31mX; the minimum is 2.1.332"; then
  if [ "$(tr -d '\033\r' <"$T/p.out" | wc -c)" = "$(wc -c <"$T/p.out")" ]; then ok "P13 control characters removed from the message"
  else no "P13 control characters removed from the message" "output holds ESC or CR"; fi
fi

# P14 (round 2): a C1 control (U+009B, CSI, UTF-8 C2 9B) and DEL are removed from the message.
pdefaults; printf '2.1.0\302\233X\177Y\n' >"$T/cc.txt"; prun
if pcheck "P14 C1 controls and DEL removed from the message" 1 "live: claude is 2.1.0XY; the minimum is 2.1.332"; then
  if [ "$(LC_ALL=C tr -d '\177-\377' <"$T/p.out" | wc -c)" = "$(wc -c <"$T/p.out")" ]; then ok "P14 C1 controls and DEL removed from the message"
  else no "P14 C1 controls and DEL removed from the message" "output holds a byte 0x7F-0xFF"; fi
fi

# P15 (round 2): an empty prerelease is not SemVer and fails.
pdefaults; printf '%s\n' '2.5.0-' >"$T/oc.txt"; prun
pcheck "P15 empty prerelease" 1 "live: opencode is 2.5.0-; the minimum is 2.4.3" && ok "P15 empty prerelease"

# --- A: agent_ver (ver.sh) reads the first version word (node H7) -----------------------------
# acase <case> <want> <--version output>
acase() {
  name="$1 agent_ver '$(printf '%s' "$3" | tr '\n' '|')' -> '$2'"
  got=$( . "$HERE/ver.sh"; agent_ver "$3" 2>&1 )
  if [ "$got" = "$2" ]; then ok "$name"; else no "$name" "got '$got'"; fi
}
acase A1 2.1.332 "2.1.332 (Claude Code)"
acase A2 2.4.3 "opencode v2.4.3"
acase A3 2.4.3 "v2.4.3"
acase A4 2.4.3-beta "2.4.3-beta"
acase A5 "" "2.1.332${NL}2.1.333"
acase A6 "" "opencode"
acase A7 2.4.3 "opencode v2.4.3+build.5"
acase A8 "" "version vX"

# --- K: check-premises.sh agent rows at or above the header; act-lite exact ---------------------
K=$T/k
kmiss=""
# kcopy <premises file> <source root> <dest>: copy from <source root> into <dest> every path that a
# table line of the file cites, by check-premises.sh's evidence rule (the TROWS table-line rule, the
# Results loop's evidence path checks and nontrivial()): a table line has zero to three blanks before
# "|"; a path is `(fixtures|docs|scripts)/...` with no '..' component, its directory resolves to the
# same path under the source root's real path (no component is a symlink), and it is a regular file,
# not a symlink. Any other path is skipped; check-premises reports it. A failed mkdir or cp prints
# the path on stderr and returns 1. The '..' case mirrors check-premises; the directory check also
# refuses every '..' path (one before the last component never equals the resolved path; a last '..'
# names a directory), so K13 cannot isolate it.
kcopy() {
  kroot=$(cd -P "$2" && pwd -P) || { printf 'kcopy: no source root %s\n' "$2" >&2; return 1; }
  grep -E '^ ? ? ?\|' "$1" | grep -oE '`(fixtures|docs|scripts)/[^` ]+`' | tr -d '`' >"$T/kcopy.txt"
  while IFS= read -r p; do
    case "$p" in .. | ../* | */.. | */../*) continue ;; esac
    kd=$(dirname "$p")
    [ "$(cd -P "$kroot/$kd" 2>/dev/null && pwd -P)" = "$kroot/$kd" ] || continue
    [ -f "$kroot/$p" ] && [ ! -L "$kroot/$p" ] || continue
    { mkdir -p "$3/$kd" && cp "$kroot/$p" "$3/$p"; } 2>/dev/null ||
      { printf 'kcopy: cannot copy %s\n' "$p" >&2; return 1; }
  done <"$T/kcopy.txt"
  return 0
}
# ksetup <source root> <dest>: kcopy the paths that <source root>/docs/premises.md cites; a failed
# copy sets kmiss to kcopy's message, so K1-K6 fail with it (K14 tests this).
ksetup() { kcopy "$1/docs/premises.md" "$1" "$2" 2>"$T/kcopy.err" || kmiss="K setup: $(cat "$T/kcopy.err")"; }
MS=docs/specs/2026-11-24-mail-sync-design.md
TS=docs/specs/2026-11-24-session-text-design.md   # node SX-10: the ST arm reads failed-row notes from it
WS=docs/specs/2026-11-20-workspaces-design.md   # node FX-32 (review F5): the PW arm reads failed-row notes from it
for f in scripts/check-premises.sh scripts/premises/ver.sh docs/specs/2026-11-18-zygo-design.md docs/conformance.md \
  "$MS" "$TS" "$WS"; do
  [ -f "$REPO/$f" ] || { kmiss="$f missing"; break; }
done
[ -n "$kmiss" ] || [ -d "$REPO/fixtures" ] || kmiss="fixtures missing"
if [ -z "$kmiss" ]; then
  mkdir -p "$K/scripts/premises" "$K/docs/specs"
  cp "$REPO/scripts/check-premises.sh" "$K/scripts/"
  cp "$REPO/scripts/premises/ver.sh" "$K/scripts/premises/"
  cp "$REPO/docs/specs/2026-11-18-zygo-design.md" "$REPO/$MS" "$REPO/$TS" "$REPO/$WS" "$K/docs/specs/"
  cp "$REPO/docs/conformance.md" "$K/docs/"
  cp -R "$REPO/fixtures" "$K/"
  ksetup "$REPO" "$K"
fi
# kcase <case> <id> <agent> <old regex> <V> <want rc> <fixed text>
kcase() {
  name="$1 $2 $3 version $5 -> exit $6"
  if [ -n "$kmiss" ]; then no "$name" "$kmiss"; return; fi
  sed "s/^\(| $2 | [^|]* | $3 | \)$4 |/\1$5 |/" "$REPO/docs/premises.md" >"$K/docs/premises.md"
  c=$(grep -c "^| $2 | .* | $3 | $5 |" "$K/docs/premises.md")
  [ "$c" -eq 1 ] || { no "$name" "planted row count $c"; return; }
  sh "$K/scripts/check-premises.sh" >"$T/k.out" 2>&1
  rc=$?
  if [ "$rc" -ne "$6" ]; then no "$name" "exit $rc: $(head -n 3 "$T/k.out" | tr '\n' '|')"; return; fi
  grep -qF -- "$7" "$T/k.out" || { no "$name" "output lacks: $7; has: $(head -n 3 "$T/k.out" | tr '\n' '|')"; return; }
  ok "$name"
}
kcase K1 P1 'Claude Code' '2\.1\.332' 2.1.334 0 "check-premises: ok"
kcase K2 P1 'Claude Code' '2\.1\.332' 2.1.331 1 "P1: version '2.1.331' is below the header's '2.1.332' for Claude Code"
kcase K3 P1 'Claude Code' '2\.1\.332' 2.1.33a 1 "P1: version '2.1.33a' is below the header's '2.1.332'"
kcase K4 P4 OpenCode '2\.4\.3' 2.4.5 0 "check-premises: ok"
kcase K5 P6b act-lite '1\.2\.3' 1.2.4 1 "P6b: version '1.2.4' differs from the header's '1.2.3' for act-lite"
# kfresh <case>: an empty folder $T/<case> for a kcopy case; prints its path. A K case reads only it.
kfresh() { rm -rf "$T/$1"; mkdir -p "$T/$1" && printf '%s\n' "$T/$1"; }
k6() {
  name="K6 kcopy copies the paths that table lines cite, and nothing outside the K tree"
  if [ -n "$kmiss" ]; then no "$name" "$kmiss"; return; fi
  KD=$(kfresh K6)
  {
    printf '%s\n' '| X1 | i | Claude Code | 2.1.328 | 2026-11-25 | verified | `scripts/premises/sse.py` |'
    printf '%s\n' "| X2 | i | Claude Code | 2.1.328 | 2026-11-25 | verified | \`scripts/../../${REPO##*/}/scripts/premises/sse.py\` |"
    printf '%s\n' 'Method text `scripts/premises/scrub.py`'
  } >"$T/K6.md"
  kcopy "$T/K6.md" "$REPO" "$KD" || { no "$name" "kcopy failed"; return; }
  cmp -s "$REPO/scripts/premises/sse.py" "$KD/scripts/premises/sse.py" || { no "$name" "sse.py not copied"; return; }
  [ ! -e "$T/${REPO##*/}" ] || { no "$name" "a .. path was copied outside the K tree"; return; }
  [ ! -e "$KD/scripts/premises/scrub.py" ] || { no "$name" "a path outside a table line was copied"; return; }
  ok "$name"
}
k6

# K7-K12 (round 2): kcopy's guards, on a scratch source tree S (kcopy reads no repo file here) and an
# empty destination per case. S holds a regular file, a symlink to it, a directory, and a symlinked
# directory whose target is outside S.
S=$T/ksrc
mkdir -p "$S/scripts/premises/dir" "$T/kout"
printf 'ev\n' >"$S/scripts/premises/ev.sh"
printf 'out\n' >"$T/kout/ev.sh"
ln -s ev.sh "$S/scripts/premises/link.sh"
ln -s "$T/kout" "$S/scripts/premises/ext"
# kfiles <folder>: the files and symlinks under the folder, one line, sorted.
kfiles() { (cd "$1" && find . ! -type d | sort | tr '\n' ' '); }
# kguard <case> <title> <cited path>: a premises file whose one table row cites the path; kcopy must
# return 0 and leave the case's folder empty.
kguard() {
  name="$1 kcopy does not copy $2"
  KD=$(kfresh "$1")
  printf '| X1 | i | Claude Code | 2.1.328 | 2026-11-25 | verified | `%s` |\n' "$3" >"$T/$1.md"
  kcopy "$T/$1.md" "$S" "$KD" 2>"$T/$1.err" || { no "$name" "kcopy failed: $(cat "$T/$1.err")"; return; }
  [ -z "$(kfiles "$KD")" ] || { no "$name" "copied: $(kfiles "$KD")"; return; }
  ok "$name"
}
kguard K7 "a cited symlink file" scripts/premises/link.sh
kguard K8 "a cited directory" scripts/premises/dir
kguard K9 "a cited missing path" scripts/premises/none.sh
kguard K10 "a cited file under a symlinked directory" scripts/premises/ext/ev.sh
# K11: a table line has zero to three blanks before "|" (check-premises.sh, TROWS); a line with four
# blanks or a tab before it is code, not a table line.
name="K11 kcopy reads only lines with zero to three blanks before |"
KD=$(kfresh K11)
{
  printf '   | X1 | i | Claude Code | 2.1.328 | 2026-11-25 | verified | `scripts/premises/ev.sh` |\n'
  printf '    | X2 | i | Claude Code | 2.1.328 | 2026-11-25 | verified | `scripts/premises/dir/four.sh` |\n'
  printf '\t| X3 | i | Claude Code | 2.1.328 | 2026-11-25 | verified | `scripts/premises/dir/tab.sh` |\n'
} >"$T/K11.md"
printf 'four\n' >"$S/scripts/premises/dir/four.sh"
printf 'tab\n' >"$S/scripts/premises/dir/tab.sh"
if ! kcopy "$T/K11.md" "$S" "$KD"; then no "$name" "kcopy failed"
elif [ "$(kfiles "$KD")" != "./scripts/premises/ev.sh " ]; then no "$name" "copied: $(kfiles "$KD")"
else ok "$name"; fi
rm -f "$S/scripts/premises/dir/four.sh" "$S/scripts/premises/dir/tab.sh"
# kskip <name> (round 3): root writes into a read-only folder, so a case that needs a failed copy
# prints a skip line and counts as passed.
kskip() { printf 'skip: running as root: %s\n' "$1"; ok "$1 (skipped)"; }
# K12: a failed copy fails kcopy with a message that names the path.
name="K12 a failed copy fails kcopy and names the path"
if [ "$(id -u)" -eq 0 ]; then kskip "$name"
else
  KD=$(kfresh K12)
  printf '| X1 | i | Claude Code | 2.1.328 | 2026-11-25 | verified | `scripts/premises/ev.sh` |\n' >"$T/K12.md"
  chmod a-w "$KD"
  kcopy "$T/K12.md" "$S" "$KD" 2>"$T/K12.err"
  rc=$?
  chmod u+w "$KD"
  if [ "$rc" -eq 0 ]; then no "$name" "kcopy exit 0"
  elif ! grep -qF 'kcopy: cannot copy scripts/premises/ev.sh' "$T/K12.err"; then no "$name" "stderr: $(cat "$T/K12.err")"
  else ok "$name"; fi
fi
# K13 (round 3): a cited path with a '..' component whose directory resolves inside S is not copied.
kguard K13 "a cited path with a .. component inside the tree" scripts/premises/../premises/ev.sh
# K14 (round 3): a failed setup copy (ksetup into a read-only folder) fails K1 with kcopy's message.
name="K14 a failed setup copy fails K1 with kcopy's message"
if [ "$(id -u)" -eq 0 ]; then kskip "$name"
else
  KD=$(kfresh K14)
  chmod a-w "$KD"
  out=$(kmiss=""; ksetup "$REPO" "$KD"; kcase K1 P1 'Claude Code' '2\.1\.332' 2.1.334 0 "check-premises: ok")
  chmod u+w "$KD"
  case "$out" in
    "FAIL: K1 "*"(K setup: kcopy: cannot copy "*) ok "$name" ;;
    *) no "$name" "K1 printed: $(printf '%s' "$out" | tr '\n' '|')" ;;
  esac
fi

# Node MS-25 (mail-sync S§18): git rows at or above the `git:` header, the pinned version, a minimum.
kcase K15 SP2 git '2\.50\.1' 2.50.0 1 "SP2: version '2.50.0' is below the header's '2.50.1' for git"
kcase K16 SP3 git '2\.50\.1' 2.60.0 0 "check-premises: ok"

# --- K (node MS-25): the git header, SP rows, S§20 items, the failed-SP-row rule ------------------
# kplant_in <spec> <case> <premises.md sed, or ''> <spec sed, or ''> <want rc> <fixed text>: plants in
# docs/premises.md and in <spec> (a path under the repository) of the K tree, runs the script, restores <spec>.
kplant_in() {
  s=$1; shift
  name="$1 -> exit $4"
  if [ -n "$kmiss" ]; then no "$name" "$kmiss"; return; fi
  cp "$REPO/docs/premises.md" "$K/docs/premises.md"
  if [ -n "$2" ]; then
    sed "$2" "$REPO/docs/premises.md" >"$K/docs/premises.md"
    if cmp -s "$K/docs/premises.md" "$REPO/docs/premises.md"; then no "$name" "the premises plant changed nothing"; return; fi
  fi
  cp "$REPO/$s" "$K/$s"
  if [ -n "$3" ]; then
    sed "$3" "$REPO/$s" >"$K/$s"
    if cmp -s "$K/$s" "$REPO/$s"; then no "$name" "the spec plant changed nothing"; return; fi
  fi
  sh "$K/scripts/check-premises.sh" >"$T/k.out" 2>&1
  rc=$?
  cp "$REPO/$s" "$K/$s"
  if [ "$rc" -ne "$4" ]; then no "$name" "exit $rc: $(head -n 3 "$T/k.out" | tr '\n' '|')"; return; fi
  grep -qF -- "$5" "$T/k.out" || { no "$name" "output lacks: $5; has: $(head -n 3 "$T/k.out" | tr '\n' '|')"; return; }
  ok "$name"
}
# kplant <case> <premises.md sed> <mail-sync spec sed, or ''> <want rc> <fixed text>
kplant() { kplant_in "$MS" "$@"; }
# ksplant <case> <premises.md sed, or ''> <session-text spec sed, or ''> <want rc> <fixed text> (node SX-10)
ksplant() { kplant_in "$TS" "$@"; }
# sp6failed <evidence text>: a sed that makes the SP6 row failed, with one evidence path and the text.
sp6failed() { printf 's/^| SP6 | .*$/| SP6 | planted | git | 2.50.1 | 2026-11-27 | failed | `fixtures\\/mail-sync\\/sp1.txt`: %s |/' "$1"; }
NOANS="check-premises: SP6: failed, but the evidence names no work node"
kplant "K17 git header missing" '/^git: /d' '' 1 \
  "check-premises: SP1: agent 'git' has no header line 'git: <version>' before the first '## ' of docs/premises.md"
kplant "K18 SP1 row missing" '/^| SP1 |/d' '' 1 "check-premises: SP1: expected exactly one row, found 0"
kplant "K19 SP4 result pending" 's/^\(| SP4 | .*| 2026-11-27 | \)verified |/\1pending |/' '' 1 \
  "check-premises: SP4: result 'pending' is not verified or failed"
kplant "K20 SP3 without its S§20 item" 's/^\(| SP3 | .*\) |$/\1 Planted. |/' 's/^- \*\*SP3\*\* /- SP3 /' 1 \
  "check-premises: SP3: the mail-sync spec S§20 has no item **SP3**"
kplant "K21 failed SP6 names a real work node" "$(sp6failed 'answered by node MS-13.')" '' 0 "check-premises: ok"
kplant "K22 failed SP6 names node ids only as substrings" "$(sp6failed 'see XMS-13, MS-130 and MS-13x.')" '' 1 "$NOANS"
kplant "K23 failed SP6 names no node and no spec change" "$(sp6failed 'no answer yet.')" '' 1 "$NOANS"
kplant "K24 failed SP6 names a spec change whose change-log line names SP6" "$(sp6failed 'answered by S§18.')" '' 0 \
  "check-premises: ok"
kplant "K25 failed SP6 names a spec section whose change-log lines do not name SP6" \
  "$(sp6failed 'see S§8.3 and S§1.')" '' 1 "$NOANS"
# CR line ends (a file saved with CRLF) never give a header value: the file is refused (phase-4 rule). The sed
# script is POSIX (no GNU `\|` or `\r`): one command per header name, and the CR byte is made with printf.
KCR=$(printf '\r')
K26SED=""
for h in 'Claude Code' OpenCode act-lite tmux git; do
  K26SED="${K26SED:+$K26SED;}s/^\\($h: .*\\)\$/\\1$KCR/"
done
kplant "K26 header lines with CRLF ends" "$K26SED" '' 1 \
  "check-premises: docs/premises.md has CRLF line endings"

# --- K (node SX-10): ST rows and the ST arm (session text design T§12.1 item 4, T§17 check 13) -----------
kcase K27 ST1 'Claude Code' '2\.1\.332' 2.1.327 1 "ST1: version '2.1.327' is below the header's '2.1.332' for Claude Code"
kcase K28 ST3 OpenCode '2\.4\.3' 2.4.5 0 "check-premises: ok"
ksplant "K29 the ST rows as recorded" '' '' 0 "SP6 ST1 ST2 ST3 ST4 "
ksplant "K30 ST2 row missing" '/^| ST2 |/d' '' 1 "check-premises: ST2: expected exactly one row, found 0"
ksplant "K31 ST3 result pending" 's/^\(| ST3 | .*| 2026-11-30 | \)verified |/\1pending |/' '' 1 \
  "check-premises: ST3: result 'pending' is not verified or failed"
ST4F='s/^\(| ST4 | .*| 2026-11-30 | \)verified |/\1failed |/'
# stnote <note>: a sed that puts <note> at the end of the T§12.1 line "Checked by hand (T§12.2), one result per id:".
stnote() { printf 's/^\\(Checked by hand (T.*one result per id:\\)$/\\1 %s/' "$1"; }
NONOTE="check-premises: ST4: failed, but the session-text spec has no dated note *(Note YYYY-MM-DD, P3-15, ST4: …)*"
ksplant "K32 failed ST4 with no note" "$ST4F" '' 1 "$NONOTE"
ksplant "K33 failed ST4 with its P3-15 note in T§12.1" "$ST4F" "$(stnote '*(Note 2026-11-25, P3-15, ST4: failed)*')" 0 \
  "check-premises: ok"
ksplant "K34 failed ST4 with a note for ST3 only" "$ST4F" "$(stnote '*(Note 2026-11-25, P3-15, ST3: failed)*')" 1 "$NONOTE"
ksplant "K35 failed ST4 with an N2 note" "$ST4F" "$(stnote '*(Note 2026-11-25, N2, ST4: failed)*')" 1 "$NONOTE"
# SX-10 review F5: the note counts only in T§12.1 (T§12.1 item 3), with a real date; its text may hold ")".
ksplant "K36 failed ST4 with its note only in the change log" "$ST4F" \
  '/^## Change log$/a *(Note 2026-11-25, P3-15, ST4: failed)*' 1 "$NONOTE"
ksplant "K37 failed ST4 with its note only in a T§12.2 code block" "$ST4F" \
  '/^### 12\.2 /,/^```sh$/{/^```sh$/a # *(Note 2026-11-25, P3-15, ST4: failed)*
}' 1 "$NONOTE"
ksplant "K38 failed ST4 with a note dated 0000-99-99" "$ST4F" "$(stnote '*(Note 0000-99-99, P3-15, ST4: failed)*')" 1 "$NONOTE"
ksplant "K39 failed ST4 with a T§12.1 note whose text holds )" "$ST4F" \
  "$(stnote '*(Note 2026-11-25, P3-15, ST4: failed (see SX-9))*')" 0 "check-premises: ok"

# --- K (node FX-32): a failed P or Q row's dated N2 note may hold ")" (spec §19, §19a; P6a also §10.5) -------
ZS=docs/specs/2026-11-18-zygo-design.md
# kzplant <case> <premises.md sed, or ''> <zygo spec sed, or ''> <want rc> <fixed text>
kzplant() { kplant_in "$ZS" "$@"; }
P2F='s/^\(| P2 | .*| 2026-11-30 | \)verified |/\1failed |/'
Q3F='s/^\(| Q3 | .*| 2026-11-30 | \)verified |/\1failed |/'
P2Q3F="$P2F;$Q3F"
# znotes <P2 note> <Q3 note>: a sed that puts the P2 note on a line of its own in §19 (after the line that
# names PW1-PW17) and the Q3 note on a line of its own in §19a (after the Q1 note).
znotes() { printf '/^The workspace premises PW1-PW17/a %s\n/^\\*(Note 2026-11-18, N2, Q1:/a %s\n' "$1" "$2"; }
kzplant "K40 failed P2 and Q3 with §19 and §19a notes whose text holds )" "$P2Q3F" \
  "$(znotes '*(Note 2026-11-28, N2, P2: failed (see FX-32))*' '*(Note 2026-11-28, N2, Q3: failed (see FX-32))*')" 0 \
  "check-premises: ok"
kzplant "K41 failed P6a with §19 and §10.5 notes whose text holds )" '' 's/(Note 2026-11-18, N2, P6a: /&(see P6) /' 0 \
  "check-premises: ok"
kzplant "K42 failed P6a with only its §10.5 note holding )" '' \
  '/^- \*\*Source file\*\*/s/(Note 2026-11-18, N2, P6a: /&(see P6) /' 0 "check-premises: ok"
kzplant "K43 failed P2 with a note that holds ) but has no closing )*" "$P2Q3F" \
  "$(znotes '*(Note 2026-11-28, N2, P2: failed (see FX-32)' '*(Note 2026-11-28, N2, Q3: failed (see FX-32))*')" 1 \
  "check-premises: P2: failed, but spec §19 has no dated note *(Note YYYY-MM-DD, N2, P2: …)*"
kzplant "K44 failed Q3 with a note that holds ) but has no closing )*" "$P2Q3F" \
  "$(znotes '*(Note 2026-11-28, N2, P2: failed (see FX-32))*' '*(Note 2026-11-28, N2, Q3: failed (see FX-32)')" 1 \
  "check-premises: Q3: failed, but spec §19a has no dated note *(Note YYYY-MM-DD, N2, Q3: …)*"
kzplant "K45 failed Q3 alone with a §19a note whose text holds )" "$Q3F" \
  '/^\*(Note 2026-11-18, N2, Q1:/a *(Note 2026-11-28, N2, Q3: failed (see FX-32))*' 0 "check-premises: ok"
# FX-32 review F1/F2: the text runs to its own ")*"; outside a code span it holds no "*" (no start of another note,
# no italic span) and no ")*". An unclosed note is not closed by a later ")*" on its line.
P2MSG="check-premises: P2: failed, but spec §19 has no dated note *(Note YYYY-MM-DD, N2, P2: …)*"
Q3MSG="check-premises: Q3: failed, but spec §19a has no dated note *(Note YYYY-MM-DD, N2, Q3: …)*"
P2OK='*(Note 2026-11-28, N2, P2: failed (see FX-32))*'
Q3OK='*(Note 2026-11-28, N2, Q3: failed (see FX-32))*'
kzplant "K46 failed P2 with an unclosed note, then a closed P1 note on its line" "$P2Q3F" \
  "$(znotes '*(Note 2026-11-28, N2, P2: fallback not written (see FX-32); *(Note 2026-11-18, N2, P1: x)*' "$Q3OK")" 1 \
  "$P2MSG"
kzplant "K47 failed Q3 with an unclosed note, then a closed Q1 note on its line" "$P2Q3F" \
  "$(znotes "$P2OK" '*(Note 2026-11-28, N2, Q3: fallback not written (see FX-32); *(Note 2026-11-18, N2, Q1: x)*')" 1 \
  "$Q3MSG"
ksplant "K48 failed ST4 with an unclosed T§12.1 note, then a closed ST3 note on its line" "$ST4F" \
  "$(stnote '*(Note 2026-11-25, P3-15, ST4: failed (see SX-9); *(Note 2026-11-25, P3-15, ST3: x)*')" 1 "$NONOTE"
kzplant "K49 failed P2 with an unclosed note whose line ends in *§7.6)*" "$P2Q3F" \
  "$(znotes '*(Note 2026-11-28, N2, P2: fallback not written, see *§7.6)*' "$Q3OK")" 1 "$P2MSG"
# FX-32 review F3: a real date shape, as in the ST arm (spec §19 and §19a: Note YYYY-MM-DD).
kzplant "K50 failed P2 with a note dated 0000-99-99" "$P2Q3F" \
  "$(znotes '*(Note 0000-99-99, N2, P2: failed)*' "$Q3OK")" 1 "$P2MSG"
kzplant "K51 failed Q3 with a note dated 0000-99-99" "$P2Q3F" \
  "$(znotes "$P2OK" '*(Note 0000-99-99, N2, Q3: failed)*')" 1 "$Q3MSG"
# FX-32 review F5: the PW arm (workspaces spec W§17 notes) has the same note text rule.
kwplant() { kplant_in "$WS" "$@"; }
PW6MSG="check-premises: PW6: failed, but the workspaces spec has no dated note *(Note 2026-11-22, <node>, PW6: …)*"
kwplant "K52 failed PW6 with a W§17 note whose text holds )" '' \
  's/^\(\*(Note 2026-11-22, P1, PW6: failed on tmux 3\.2a\):/\1 (see W§17):/' 0 "check-premises: ok"
kwplant "K53 failed PW6 with an unclosed note, then a closed PW15 note on its line" '' \
  's/^\(\*(Note 2026-11-22, P1, PW6: .*\)\.)\*$/\1 (see W§17); *(Note 2026-11-22, P1, PW15: x)*/' 1 "$PW6MSG"

# --- L (node PRB-1): a LIVE line names the agent version that pinned_agents found, never the pin ----
# The fallback of each LIVE_VER site in the live scripts is LIVE_CC_VER or LIVE_OC_VER (both set by
# pinned_agents), not PIN_CC or PIN_OC (a minimum, operator 2026-11-21).
lhits=""
for f in "$HERE"/live.sh "$HERE"/live-*.sh; do   # round 2: live.sh's own default too
  if grep -qE ':-\$PIN_(CC|OC)\}|LIVE_VER=\$PIN_(CC|OC)([^A-Za-z0-9_]|$)' "$f"; then lhits="$lhits ${f##*/}"; fi
done
if [ -z "$lhits" ]; then ok "L1 no LIVE_VER site falls back to PIN_CC or PIN_OC"
else no "L1 no LIVE_VER site falls back to PIN_CC or PIN_OC" "in:$lhits"; fi
# L2 (round 2): N14-S runs the claude-curl.sh stand-in, which reports LIVE_PIN_CC as its version; the
# N14-S line names that version (the variable passed as LIVE_PIN_CC), not the installed claude's.
sv=$(sed -n 's/.*LIVE_VARS="LIVE_PIN_CC=\$\([A-Za-z_]*\) .*/\1/p' "$HERE/live-strict.sh")
pre=$(awk '/^result N14-S /{print prev; exit} {prev=$0}' "$HERE/live-strict.sh")
if [ -n "$sv" ] && [ "$pre" = "LIVE_VER=\$$sv" ]; then ok "L2 the N14-S line names the stand-in's version"
else no "L2 the N14-S line names the stand-in's version" "stand-in gets \$$sv; line before result N14-S: $pre"; fi
# L3 (round 2): a result before pinned_agents names no version, never the pin.
out=$( (unset LIVE_VER; . "$HERE/live.sh"; result X1 pass one) 2>&1)
pin=$(sed -n 's/^Claude Code: *//p' "$REPO/docs/premises.md" | head -n 1)
if [ "$out" = "LIVE X1 pass (agent ?): one" ]; then ok "L3 a result before pinned_agents names no version"
else no "L3 a result before pinned_agents names no version" "$out (pin $pin)"; fi
if [ "$bad" -eq 0 ]; then echo "ver tests: ok ($n)"; exit 0; fi
echo "ver tests: $bad failed"
exit 1
