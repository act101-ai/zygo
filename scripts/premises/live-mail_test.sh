#!/bin/sh
# Offline test of the --en1 safety and verdict functions of scripts/premises/live-mail.sh (node G1): en1_open,
# run_procs and en1_cause, sourced from live-mail_lib.sh and run on made-up trees (EN1_PROC, a /proc root of the
# test, and fixture files). No agent, no tmux server, no network, no login. Not run by CI (as live-hud-probe_test.sh).
# Usage: sh scripts/premises/live-mail_test.sh   ->  "live-mail tests: ok (<n>)", exit 0
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
n=0 bad=0
ok() { n=$((n + 1)); printf 'ok: %s\n' "$1"; }
no() { n=$((n + 1)); bad=$((bad + 1)); printf 'FAIL: %s (%s)\n' "$1" "$2"; }
# expect <name> <want> <got>
expect() { if [ "$2" = "$3" ]; then ok "$1"; else no "$1" "want [$2], got [$3]"; fi; }

. "$HERE/live-mail_lib.sh" || { echo "live-mail tests: the library does not load"; exit 1; }
EN1_SOCKS="$T/none-1 $T/none-2"   # made-up paths: the real sockets of the machine never count here

# --- en1_open: a loopback-only tree gives 1; each opening gives 0 ---
ROUTE_HEAD='Iface	Destination	Gateway	Flags	RefCnt	Use	Metric	Mask	MTU	Window	IRTT'
DEV_HEAD='Inter-|   Receive                                                |  Transmit
 face |bytes    packets errs drop fifo frame compressed multicast|bytes    packets errs drop fifo colls carrier compressed'
LO_LINE='    lo: 100 1 0 0 0 0 0 0 100 1 0 0 0 0 0 0'
V6_LO='00000000000000000000000000000001 80 00000000000000000000000000000000 00 00000000000000000000000000000000 00000000 00000001 00000000 00000001 lo'
V6_ETH='fe800000000000000000000000000000 40 00000000000000000000000000000000 00 00000000000000000000000000000000 00000100 00000001 00000000 00000001 eth0'
# mk_net <dir>: a loopback-only tree
mk_net() {
  rm -rf "$1"; mkdir -p "$1/net"
  printf '%s\n' "$ROUTE_HEAD" >"$1/net/route"
  printf '%s\n%s\n' "$DEV_HEAD" "$LO_LINE" >"$1/net/dev"
  printf '%s\n' "$V6_LO" >"$1/net/ipv6_route"
}
open_rc() { EN1_PROC=$1; en1_open; echo $?; }
P="$T/proc-net"
mk_net "$P";                                                         expect "en1_open: loopback-only tree" 1 "$(open_rc "$P")"
mk_net "$P"; printf 'eth0\t00000000\t0102A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\n' >>"$P/net/route"
expect "en1_open: a route line" 0 "$(open_rc "$P")"
mk_net "$P"; printf '%s\n' "$V6_ETH" >>"$P/net/ipv6_route"
expect "en1_open: an IPv6 route not on lo" 0 "$(open_rc "$P")"
mk_net "$P"; printf '%s\n' '  eth0: 1 1 0 0 0 0 0 0 1 1 0 0 0 0 0 0' >>"$P/net/dev"
expect "en1_open: a device other than lo" 0 "$(open_rc "$P")"
mk_net "$P"; python3 -I -c 'import socket,sys; s=socket.socket(socket.AF_UNIX); s.bind(sys.argv[1])' "$T/none-2"
expect "en1_open: a socket of EN1_SOCKS" 0 "$(open_rc "$P")"
rm -f "$T/none-2"
mk_net "$P"; rm "$P/net/route"
expect "en1_open: route table unreadable" 0 "$(open_rc "$P")"
mk_net "$P"; rm "$P/net/dev"
expect "en1_open: device table unreadable" 0 "$(open_rc "$P")"
mk_net "$P"; : >"$T/plain-file"; EN1_SOCKS="$T/plain-file"
expect "en1_open: a plain file of EN1_SOCKS is no socket" 1 "$(open_rc "$P")"
EN1_SOCKS="$T/none-1 $T/none-2"
mk_net "$P"; rm "$P/net/ipv6_route"
expect "en1_open: no IPv6 table is no opening" 1 "$(open_rc "$P")"

# --- run_procs: a made-up /proc ---
F="$T/run"; mkdir -p "$F/sub" "$T/run-x" "$T/other"
PR="$T/proc"; mkdir -p "$PR/self"
# mk_proc <pid> <cwd> <argv word>...
mk_proc() {
  _p=$1; _c=$2; shift 2
  mkdir -p "$PR/$_p"; ln -s "$_c" "$PR/$_p/cwd"
  : >"$PR/$_p/cmdline"; for _a in "$@"; do printf '%s\0' "$_a" >>"$PR/$_p/cmdline"; done
}
mk_proc 101 "$F" sleep 5
mk_proc 102 "$F/sub" sh -c x
mk_proc 103 "$T/run-x" sleep 5
mk_proc 104 "$F" /usr/bin/zygo mail watch --timeout 12h
mk_proc 105 "$F" zygo mail watch --timeout 1h
mk_proc 106 "$F/sub" zygo mail watch --timeout 12h extra
mk_proc 107 "$T/other" zygo mail watch --timeout 12h "$F"
mk_proc 108 "$F" zygozz mail watch --timeout 12h
mk_proc 109 "$F" zygo
mk_proc $$ "$F" sleep 5
mkdir -p "$PR/110"; ln -s "$T/gone" "$PR/110/cwd"   # a dangling cwd: skipped
mkdir -p "$PR/111"; ln -s "$F" "$PR/111/cwd"         # no cmdline file: skipped
EN1_PROC=$PR
sorted() { tr '\n' ' ' | sed 's/ $//'; }
expect "run_procs: the folder and a folder under it, not <folder>-x, not this shell" "101 102 104 105 106 108 109" "$(run_procs "$F" | sort | sorted)"
expect "run_procs: zygo argument filter" "104" "$(run_procs "$F" mail watch --timeout 12h | sort | sorted)"
expect "run_procs: filter applies under the folder too" "106" "$(run_procs "$F" mail watch --timeout 12h extra | sort | sorted)"
expect "run_procs: an argument that names the folder selects nothing" "" "$(run_procs "$T/none-3" | sorted)"
expect "run_procs: a trailing slash on the folder" "101 102 104 105 106 108 109" "$(run_procs "$F/" | sort | sorted)"

# --- en1_cause: fixture files ---
HK="$T/hk"; RUN="$T/runrec"; EN1_TOOL=toolu_en1_00_bash
WORDS="<task-notification>
<tool-use-id>$EN1_TOOL</tool-use-id>
<status>completed</status>
</task-notification>"
# mk_cause <hook prompt of file 2> <text of the last message of rec 2> <text of the first message of rec 2>
mk_cause() {
  rm -rf "$HK" "$RUN"; mkdir -p "$HK" "$RUN/rec"
  python3 -I - "$HK" "$RUN/rec" "$1" "$2" "$3" <<'PY'
import json, os, sys
hk, rec, hp, last, first = sys.argv[1:6]
w = lambda p, o: json.dump(o, open(p, "w"))
w(os.path.join(hk, "1-UserPromptSubmit-main.json"), {"prompt": hp})   # at the mark: never counts
w(os.path.join(hk, "2-UserPromptSubmit-sub.json"), {"prompt": hp})    # not the main loop: never counts
w(os.path.join(hk, "3-Stop-main.json"), {"prompt": hp})               # not a prompt input: never counts
w(os.path.join(rec, "1.json"), {"body": {"tools": [1], "messages": [{"role": "user", "content": hp}]}, "headers": {}})
w(os.path.join(rec, "2.json"), {"body": {"tools": [1], "messages": [{"role": "user", "content": first}, {"role": "user", "content": last}]},
                                "headers": {"x-claude-code-agent-id": "a"}})   # a subagent request: skipped
w(os.path.join(rec, "3.json"), {"body": {"tools": [1], "messages": [{"role": "user", "content": first}, {"role": "user", "content": last}]}, "headers": {}})
PY
}
# cause_key <json> <key>
cause_key() { printf '%s' "$1" | python3 -I -c 'import json,sys; print(json.load(sys.stdin)[sys.argv[1]])' "$2"; }
# in the first run all files hold the words, but only the files after the mark count: hook 4 is added below
mk_cause "$WORDS" "$WORDS" "x"
printf '%s' "{\"prompt\": $(python3 -I -c 'import json,sys; print(json.dumps(sys.argv[1]))' "$WORDS")}" >"$HK/4-UserPromptSubmit-main.json"
R=$(en1_cause 1 1)
expect "en1_cause: hook yes (a main prompt after the mark)" yes "$(cause_key "$R" hook)"
expect "en1_cause: req yes" yes "$(cause_key "$R" req)"
expect "en1_cause: last yes" yes "$(cause_key "$R" last)"
mk_cause "$WORDS" "$WORDS" "x"
R=$(en1_cause 1 1)
expect "en1_cause: hook no (the main prompt is at the mark, the others are not prompts of the main loop)" no "$(cause_key "$R" hook)"
R=$(en1_cause 0 1)
expect "en1_cause: hook yes at a lower mark" yes "$(cause_key "$R" hook)"
mk_cause "nothing" "nothing" "nothing"
R=$(en1_cause 0 0)
expect "en1_cause: hook no" no "$(cause_key "$R" hook)"
expect "en1_cause: req no" no "$(cause_key "$R" req)"
expect "en1_cause: last no" no "$(cause_key "$R" last)"
mk_cause "nothing" "tail" "$WORDS"
R=$(en1_cause 0 1)
expect "en1_cause: req yes, last no (the words in an earlier message)" "yes no" "$(cause_key "$R" req) $(cause_key "$R" last)"
mk_cause "nothing" "<task-notification><tool-use-id>$EN1_TOOL</tool-use-id>" "x"
R=$(en1_cause 0 1)
expect "en1_cause: a missing word gives no" "no no" "$(cause_key "$R" req) $(cause_key "$R" last)"
mk_cause "nothing" "$WORDS" "x"
R=$(en1_cause 0 3)
expect "en1_cause: no request after the mark gives no" "no" "$(cause_key "$R" req)"
mk_cause "nothing" "$WORDS" "x"; printf 'not json' >"$HK/9-UserPromptSubmit-main.json"; printf 'not json' >"$RUN/rec/2.json"
R=$(en1_cause 0 1)
expect "en1_cause: malformed files are skipped" "no yes yes" "$(cause_key "$R" hook) $(cause_key "$R" req) $(cause_key "$R" last)"

if [ "$bad" -eq 0 ]; then echo "live-mail tests: ok ($n)"; exit 0; fi
echo "live-mail tests: $bad of $n failed"
exit 1
