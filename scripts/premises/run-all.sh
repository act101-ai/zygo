#!/bin/sh
# Runs every N2 experiment in order and rewrites the fixtures. Needs: claude, opencode and codex on
# PATH (at or above the pinned versions in docs/premises.md), python3, jq, tmux, curl, openssl.
# N2_SCRATCH: scratch directory for isolated HOMEs and raw captures. Set it to keep the captures;
# unset, lib.sh first checks that claude, opencode and codex are on PATH (a failed check makes no dir),
# then makes one, prints its path, removes it after exit 0 and keeps it otherwise.
# A TERM or HUP to this script alone takes effect after the current run-<id>.sh ends (a trap runs
# between commands); Ctrl-C, or kill -TERM -<process group id>, stops both at once.
# PU1 and PU2 (the last two) also need Linux with unshare, tmux, and ZYGO_BIN (default target/release/zygo); each
# makes one anonymous npm GET before it enters its own namespace. A status 4 (not run) of either is kept, the other
# still runs, and run-all.sh ends with status 4 after every other fixture is written.
# The OpenCode step (run-opencode.sh) needs OpenCode 2.x; OC2_PARTS=all (the default here) makes it write all of
# fixtures/opencode/.
set -eu
D=$(cd "$(dirname "$0")" && pwd)
N2_AGENTS="claude opencode codex"
. "$D/lib.sh"
export N2_SCRATCH
OC2_PARTS=${OC2_PARTS:-all}
export OC2_PARTS
nr=0
for s in smoke P1 P1-interactive P2 P3 Q1 Q4 Q6 Q7-claude Q5 opencode P6 codex PU1 PU2; do
  echo "== run-$s.sh"
  rc=0
  sh "$D/run-$s.sh" || rc=$?
  case "$s:$rc" in
    *:0) ;;
    PU1:4 | PU2:4) nr=4 ;;
    *) exit "$rc" ;;
  esac
done
exit "$nr"
