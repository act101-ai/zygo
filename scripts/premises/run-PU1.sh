#!/bin/sh
# PU1 (Claude Code; client-model K§6.5.4 "Fact" and "Release source", K§9 P4-11, K-D40; node UP-5): under a zygo
# launch, the pinned Claude Code requests its own release source at a TUI start, as it does with no zygo, and does not
# with its own update check off (DISABLE_AUTOUPDATER=1). Also reads the release source of K§6.5.4 once.
# Usage: sh scripts/premises/run-PU1.sh
#        sh scripts/premises/run-PU1.sh --verdict <folder> <client version> <zygo version line>
#   Five TUI runs, in this order: zygo-1, zygo-2 (`zygo claude`, Claude Code's defaults), control-1, control-2
#   (`zygo claude` with DISABLE_AUTOUPDATER=1 in the caller's environment; it passes the zygo env filter), alone-1
#   (`claude` directly on the mock, no zygo). Each run types one prompt (`tracer-pu1 go`), waits for its main-loop
#   request at the mock (60 s), then 45 s more for the start-up checks.
#   Observers: the mock is HTTPS_PROXY (each CONNECT refused and recorded in connect.txt), and a DNS listener on
#   127.0.0.1:53 (each query refused and recorded). A host of a run is a CONNECT host or a DNS name.
#   Verdict (pu1_verdict). Two kinds of host are left out first: a host in every run (every zygo run, every control
#   run and the run with no zygo: the traffic of every start, such as the model API host), and a host in a control
#   run but not in the run with no zygo (the traffic of the zygo launch). For each other host of a zygo run or of the
#   run with no zygo:
#   - in every zygo run, in the run with no zygo, in no control run: a release request -> `PU1 verified`;
#   - in the run with no zygo only (no zygo run, no control run): the zygo launch hides it -> `PU1 failed`;
#   - in a control run (the control did not suppress it), in some but not all zygo runs, in every zygo run but not in
#     the run with no zygo, or a verified host and a failed host together: a mixed result ->
#     `PU1 not run: mixed result: ...`, which names each such host and its case;
#   - no such host, but a host in every run: the run cannot tell a release request in every run from the traffic of
#     every start -> `PU1 not run: mixed result: <host> is also in control-1 control-2 (the control did not suppress
#     it)` for each host in every run;
#   - no host in any run -> `PU1 not run: no release request in any arm, also with no zygo` (D32).
#   Writes fixtures/claude-code/update/ (summary.txt and the capture files) only for verified or failed; a not-run
#   verdict keeps the fixtures of an earlier run (D9).
#   --verdict (no agent, no network; lib_test.sh): the summary and the verdict of <folder> on stdout; <folder> holds
#   <arm>-connect.txt and <arm>-dns.txt of each arm, and npm.rc (and npm.json) of the GET.
#   --record <folder> <client version> <zygo version line> <fixture folder> (no agent, no network;
#   test-check-premises.sh): the record step of a run on the captures of <folder> (also <arm>-run and <arm>-screen.txt).
#   Exit status: 0, verified or failed; 4, not run (one `PU1 not run: <reason>` line; an earlier fixture stays); 1, a harness error;
#   2, a usage error.
# Linux only (unprivileged user namespaces, unshare with --map-user). Needs claude (at or above the pin; a folder with
# one link named claude first on PATH), tmux, python3, curl, ip, and ZYGO_BIN (default target/release/zygo;
# cargo build -p zygo --release --locked).
#
# What this run does to the machine:
# - A preflight makes the namespace of the run once (below) and ends it, before the GET. A machine that cannot make
#   it (user namespaces blocked, no --map-user, a resolv.conf that cannot be replaced) is `not run` with the reason.
# - The script itself makes exactly one GET: https://registry.npmjs.org/@anthropic-ai/claude-code/latest, under
#   `env -i` with `curl -q` (no ~/.curlrc), with no header, no credential, no cookie and no user data. The body goes
#   to a private folder (mktemp -d under TMPDIR), which is removed on every exit; only `name` and `version` are kept.
# - Then it starts itself again in a namespace of its own (unshare -rnm, then unshare -U back to the caller's uid
#   and gid): a network with the loopback device only; empty tmpfs folders over /run/systemd/resolve and /run/nscd;
#   /dev/null over the avahi and D-Bus system sockets; /etc/resolv.conf holds `nameserver 127.0.0.1` (a file bound
#   over it; when it is a link, over its target; a missing target only when it is below /run/systemd/resolve/ or
#   /run/nscd/, as a new file in the empty tmpfs of the script; else not run, and nothing is written). The second start
#   reads a token from the private folder; it refuses to run with another token, or when it finds a route, a network
#   device other than lo, one of those sockets, or another resolv.conf. No program of the run can reach a host
#   outside the machine.
# - Claude Code, zygo and the tmux server of each run start under env -i with a temporary HOME, TMPDIR,
#   CLAUDE_CONFIG_DIR and XDG folders in the scratch folder, the dummy key and the mock upstream of lib.sh: no login
#   is read, nothing under the real HOME is written. Every process whose working folder is in the run folder is
#   ended on every exit.
set -u
REPO_DIR=$(cd "$(dirname "$0")/../.." && pwd)
: "${ZYGO_BIN:=$REPO_DIR/target/release/zygo}"
PU1_SOCKS="/run/systemd/resolve/io.systemd.Resolve /run/nscd/socket /run/avahi-daemon/socket /run/dbus/system_bus_socket"
NPM_URL=https://registry.npmjs.org/@anthropic-ai/claude-code/latest
ARMS="zygo-1 zygo-2 control-1 control-2 alone-1"
not_run() { echo "PU1 not run: $1"; exit 4; }

# pu1_verdict <folder> <npm folder> <client version> <zygo version line> <pin>: the summary on stdout (rules above).
pu1_verdict() {
  python3 -I - "$1" "$ARMS" "$2" "$3" "$4" "$5" "$NPM_URL" <<'PY'
import json, os, re, sys
base, arms, priv, ver, zv, pin, url = sys.argv[1:8]
arms = arms.split()
def hosts(a):
    s = set()
    for line in open(os.path.join(base, a + "-connect.txt")):
        w = line.split()
        if w:
            s.add(w[0].rsplit(":", 1)[0].lower())
    for line in open(os.path.join(base, a + "-dns.txt")):
        w = line.strip().rstrip(".").lower()
        if w:
            s.add(w)
    return s
hs = {a: hosts(a) for a in arms}
zy = [a for a in arms if a.startswith("zygo")]
co = [a for a in arms if a.startswith("control")]
al = [a for a in arms if a.startswith("alone")]
z_any = set().union(*(hs[a] for a in zy))
c_any = set().union(*(hs[a] for a in co))
alone = set().union(*(hs[a] for a in al))
every = set.intersection(*(hs[a] for a in arms))   # in every run: the traffic of every start
launch = c_any - alone                              # in a control run, not with no zygo: zygo launch traffic
def unsuppressed(h):
    return "%s is also in %s (the control did not suppress it)" % (h, " ".join(a for a in co if h in hs[a]))
good, hidden, mixed = set(), set(), []
for h in sorted((z_any | alone) - every - launch):
    inz = [a for a in zy if h in hs[a]]
    inc = [a for a in co if h in hs[a]]
    if inc:
        mixed.append(unsuppressed(h))
    elif inz and len(inz) < len(zy):
        mixed.append("%s is in some but not all zygo runs (%s)" % (h, " ".join(inz)))
    elif inz and h not in alone:
        mixed.append("%s is in each zygo run but not in the run with no zygo" % h)
    elif inz:
        good.add(h)
    else:
        hidden.add(h)
if not mixed and good and hidden:
    mixed.append("%s in each zygo run, and %s only in the run with no zygo" % (" ".join(sorted(good)), " ".join(sorted(hidden))))
if mixed:
    verdict = "not run: mixed result: " + "; ".join(mixed)
elif good:
    verdict = "verified"
elif hidden:
    verdict = "failed"
elif every:
    verdict = "not run: mixed result: " + "; ".join(unsuppressed(h) for h in sorted(every))
else:
    verdict = "not run: no release request in any arm, also with no zygo"
def vnum(v):
    return [int(x) for x in v.split(".")]
npm_result, npm_name, npm_version, source = "ok", "-", "-", "none"
try:
    rc = open(os.path.join(priv, "npm.rc")).read().strip()
    if rc != "0":
        raise ValueError("the GET failed (curl exit %s)" % rc)
    d = json.load(open(os.path.join(priv, "npm.json")))
    if not isinstance(d, dict):
        raise ValueError("the document is not a JSON object")
    npm_name = d.get("name") if isinstance(d.get("name"), str) else "-"
    npm_version = d.get("version") if isinstance(d.get("version"), str) else "-"
    if npm_name != "@anthropic-ai/claude-code":
        raise ValueError("the package name is not @anthropic-ai/claude-code")
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?(\+[0-9A-Za-z.-]+)?", npm_version):
        raise ValueError("the version is not semver")
    core = re.match(r"[0-9]+\.[0-9]+\.[0-9]+", npm_version).group(0)
    if vnum(core) < vnum(pin) or (vnum(core) == vnum(pin) and "-" in npm_version.split("+")[0]):
        raise ValueError("the version is below the pin %s" % pin)
    source = "%s version" % url
except (OSError, ValueError) as e:
    npm_result = str(e) if isinstance(e, ValueError) and not isinstance(e, json.JSONDecodeError) else "no valid document"
    npm_name = re.sub(r"[^ -~]", "", npm_name)[:80] or "-"
    npm_version = re.sub(r"[^ -~]", "", npm_version)[:80] or "-"
def j(s):
    return " ".join(sorted(s)) or "none"
print("pu1: %s" % verdict)
print("client: Claude Code %s" % ver)
print("zygo: %s" % zv)
print("platform: Linux")
print("arms: %s" % " ".join(arms))
for a in arms:
    print("hosts_%s: %s" % (a, j(hs[a])))
print("release_request_hosts: %s" % j(good))
print("alone_release_request_hosts: %s" % j(alone - c_any))
print("observer: HTTPS_PROXY CONNECT log and loopback DNS log, loopback-only network namespace")
print("announces_own_updates: %s" % {"verified": "true", "failed": "false"}.get(verdict, "-"))
print("npm_result: %s" % npm_result)
print("npm_name: %s" % npm_name)
print("npm_version: %s" % npm_version)
print("release_source: %s" % source)
PY
}

# pu1_record <folder> <private folder> <client version> <zygo version line> <pin> <fixture folder>: the verdict and the
# summary (pu1_verdict), then the fixtures. A not-run verdict keeps the fixture folder as it is (D9: a run that could
# not observe does not invalidate the record of an earlier run for its own version) and exits 4. A verified or failed
# verdict writes a new folder next to the fixture folder and replaces the fixture folder with it only when every
# file is written, so a failed step leaves the earlier fixtures. <folder> holds <arm>-run (the run folder of an arm),
# <arm>-connect.txt, <arm>-dns.txt and <arm>-screen.txt of each arm.
pu1_record() {
  pu1_verdict "$1" "$2" "$3" "$4" "$5" >"$1/summary.txt" || { echo "PU1: the verdict script failed"; exit 1; }
  _v=$(sed -n 's/^pu1: //p' "$1/summary.txt")
  case "$_v" in
    verified | failed) ;;
    "not run: "*) cat "$1/summary.txt"; not_run "${_v#not run: }" ;;
    *) echo "PU1: no verdict line in the summary"; exit 1 ;;
  esac
  _new="$6.new"
  rm -rf "$_new"
  mkdir -p "$_new" || { echo "PU1: cannot make $_new"; exit 1; }
  # Each capture scrubbed with the run folder of its arm (scrub.py maps <run>/home and <run>/repo).
  RUN="$1"; scrub "$1/summary.txt" >"$_new/summary.txt" || { rm -rf "$_new"; echo "PU1: scrub failed"; exit 1; }
  for a in $ARMS; do
    RUN=$(cat "$1/$a-run")
    for k in connect dns; do scrub "$1/$a-$k.txt" >"$_new/$a-$k.txt" || { rm -rf "$_new"; echo "PU1: scrub failed"; exit 1; }; done
    case "$a" in zygo-1 | control-1) scrub "$1/$a-screen.txt" >"$_new/$a-screen.txt" || { rm -rf "$_new"; echo "PU1: scrub failed"; exit 1; } ;; esac
  done
  # Move the old folder aside, move the new one in, restore the old one if that fails; delete the old one last.
  _old="$6.old"
  rm -rf "$_old"
  if [ -e "$6" ]; then mv "$6" "$_old" || { rm -rf "$_new"; echo "PU1: cannot move $6 aside"; exit 1; }; fi
  if ! mv "$_new" "$6"; then
    if [ -e "$_old" ]; then mv "$_old" "$6" || echo "PU1: cannot restore $6 from $_old"; fi
    rm -rf "$_new"; echo "PU1: cannot replace $6"; exit 1
  fi
  rm -rf "$_old"
  cat "$6/summary.txt"
  echo "PU1 $_v (Claude Code $3): announces_own_updates $(sed -n 's/^announces_own_updates: //p' "$6/summary.txt"); release_source $(sed -n 's/^release_source: //p' "$6/summary.txt")"
  exit 0
}

# --- --verdict: the verdict of a folder of host lists (no agent, no network) -----------------------------------
if [ "${1:-}" = --verdict ]; then
  [ "$#" -eq 4 ] && [ -d "$2" ] || { echo "usage: run-PU1.sh --verdict <folder> <client version> <zygo version line>"; exit 2; }
  _pin=$(sed -n 's/^Claude Code: *//p' "$REPO_DIR/docs/premises.md" | head -n 1)
  _out=$(pu1_verdict "$2" "$2" "$3" "$4" "$_pin") || { echo "PU1: the verdict script failed"; exit 1; }
  printf '%s\n' "$_out"
  case "$_out" in "pu1: not run: "*) not_run "$(printf '%s\n' "$_out" | sed -n 's/^pu1: not run: //p')" ;; esac
  exit 0
fi
# --- --record: the record step of a folder of captures (no agent, no network; test-check-premises.sh) ------------
if [ "${1:-}" = --record ]; then
  [ "$#" -eq 5 ] && [ -d "$2" ] || { echo "usage: run-PU1.sh --record <folder> <client version> <zygo version line> <fixture folder>"; exit 2; }
  _pin=$(sed -n 's/^Claude Code: *//p' "$REPO_DIR/docs/premises.md" | head -n 1)
  # Not lib.sh's scrub: sourcing lib.sh is not offline and has side effects (it needs claude on PATH, makes a
  # scratch folder and sets traps). So this scrub differs from the live one: it sets no SCRUB_IDMAP, the id map that
  # lib.sh's scrub shares across the files of a run (Codex item ids and ULIDs).
  scrub() { python3 -I "$REPO_DIR/scripts/premises/scrub.py" "$RUN" "$1"; }
  pu1_record "$2" "$2" "$3" "$4" "$_pin" "$5"
fi
[ "$#" -eq 0 ] || { echo "usage: run-PU1.sh | run-PU1.sh --verdict <folder> <client version> <zygo version line> | run-PU1.sh --record <folder> <client version> <zygo version line> <fixture folder>"; exit 2; }

# PU1_SETUP: the namespace of the run, made by the root of a new user namespace (unshare -rnm); $1 is the private
# folder. A step that fails names itself on stderr and exits 1.
PU1_SETUP='fail() { echo "$1" >&2; exit 1; }
ip link set lo up || fail "cannot set the loopback device up"
[ ! -d /run/systemd/resolve ] || mount -t tmpfs none /run/systemd/resolve || fail "cannot hide /run/systemd/resolve"
[ ! -d /run/nscd ] || mount -t tmpfs none /run/nscd || fail "cannot hide /run/nscd"
for _s in /run/avahi-daemon/socket /run/dbus/system_bus_socket; do
  [ ! -e "$_s" ] || mount --bind /dev/null "$_s" || fail "cannot hide $_s"
done
echo 53 >/proc/sys/net/ipv4/ip_unprivileged_port_start || fail "cannot open port 53 to the user (ip_unprivileged_port_start)"
if [ -L /etc/resolv.conf ]; then
  _t=$(readlink -f /etc/resolv.conf) && [ -d "$(dirname "$_t")" ] || fail "/etc/resolv.conf is a link into a missing folder"
  if [ -e "$_t" ]; then
    mount --bind "$1/resolv.conf" "$_t" || fail "cannot bind over $_t (the target of /etc/resolv.conf)"
  else
    # Only into a tmpfs that this setup mounted; never a write to a path of the machine.
    case "$_t" in
      /run/systemd/resolve/?* | /run/nscd/?*) cp "$1/resolv.conf" "$_t" || fail "cannot write $_t (the target of /etc/resolv.conf)" ;;
      *) fail "the target $_t of /etc/resolv.conf does not exist and is not below /run/systemd/resolve/ or /run/nscd/" ;;
    esac
  fi
else
  mount --bind "$1/resolv.conf" /etc/resolv.conf || fail "cannot bind over /etc/resolv.conf"
fi
[ "$(cat /etc/resolv.conf 2>/dev/null)" = "nameserver 127.0.0.1" ] || fail "/etc/resolv.conf does not hold nameserver 127.0.0.1 after the setup"'

# --- stage 0: outside the namespace (gates, preflight, the one GET) ---------------------------------------------
if [ -z "${PU1_NS:-}" ]; then
  [ -z "${PU1_PRIV:-}" ] || { echo "PU1: PU1_PRIV comes from the environment; unset it"; exit 1; }
  { [ "$(uname -s)" = Linux ] && command -v unshare >/dev/null && command -v ip >/dev/null; } ||
    not_run "no Linux with unshare on the machine of the run"
  command -v claude >/dev/null || not_run "claude is not on PATH"
  case "$ZYGO_BIN" in /*) ;; *) not_run "no zygo release build (ZYGO_BIN)" ;; esac
  { [ -f "$ZYGO_BIN" ] && [ -x "$ZYGO_BIN" ]; } || not_run "no zygo release build (ZYGO_BIN)"
  command -v tmux >/dev/null || { echo "PU1: tmux is not on PATH"; exit 1; }
  for _t in python3 curl; do command -v "$_t" >/dev/null || { echo "PU1: $_t is not on PATH"; exit 1; }; done
  _self="$(cd "$(dirname "$0")" && pwd)/run-PU1.sh"
  # The private folder (the token, the resolv.conf file, the GET body) is removed on every exit of stage 0.
  PRIV=""
  trap '[ -z "$PRIV" ] || rm -rf "$PRIV"' EXIT
  trap 'exit 129' HUP; trap 'exit 130' INT; trap 'exit 143' TERM
  PRIV=$(mktemp -d "${TMPDIR:-/tmp}/pu1.XXXXXX") || exit 1
  case "$PRIV" in *"'"* | *" "*) echo "PU1: TMPDIR holds a quote or a space"; exit 1 ;; esac
  printf 'nameserver 127.0.0.1\n' >"$PRIV/resolv.conf"
  TOKEN=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
  [ ${#TOKEN} -eq 32 ] || { echo "PU1: no token from /dev/urandom"; exit 1; }
  (umask 077 && printf '%s\n' "$TOKEN" >"$PRIV/token")
  # Preflight: the namespace of the run once, before the GET.
  unshare -rn true 2>/dev/null || not_run "unprivileged user namespaces are blocked on the machine of the run"
  unshare --help 2>&1 | grep -q -- '--map-user' || not_run "unshare has no --map-user (util-linux 2.36 or later)"
  _pf=$(unshare -rnm sh -c "$PU1_SETUP"'
exec unshare -U --map-user="$2" --map-group="$3" true' pu1 "$PRIV" "$(id -u)" "$(id -g)" 2>&1) ||
    not_run "the machine cannot make the namespace of the run: $(printf '%s\n' "$_pf" | head -n 1 | LC_ALL=C tr -cd ' -~')"
  # The one GET: no proxy variable, no token, no ~/.curlrc (-q), no header, no credential.
  _rc=0
  env -i PATH=/usr/bin:/bin curl -q -sS --fail --max-time 10 --proto '=https' --max-filesize 1048576 \
    -o "$PRIV/npm.json" "$NPM_URL" 2>"$PRIV/npm.err" || _rc=$?
  echo "$_rc" >"$PRIV/npm.rc"
  _rc=0
  unshare -rnm sh -c "$PU1_SETUP"'
exec unshare -U --map-user="$2" --map-group="$3" env PU1_NS="$4" PU1_PRIV="$1" sh "$5"' \
    pu1 "$PRIV" "$(id -u)" "$(id -g)" "$TOKEN" "$_self" || _rc=$?
  exit "$_rc"
fi

# --- stage 1: inside the namespace -------------------------------------------------------------------------
# The private folder and its token come from stage 0 only: a PU1_NS or PU1_PRIV of a caller does not match.
PRIV=${PU1_PRIV:-}
if [ -z "$PRIV" ] || [ ! -d "$PRIV" ] || [ -L "$PRIV" ] || [ "$(stat -c %u "$PRIV" 2>/dev/null)" != "$(id -u)" ] ||
  [ "$(cat "$PRIV/token" 2>/dev/null)" != "$PU1_NS" ]; then
  echo "PU1: PU1_NS or PU1_PRIV does not come from the first start of this script; start it with neither set"
  exit 1
fi
# pu1_open: 0 when a route, a network device other than lo, a socket of PU1_SOCKS or another resolv.conf is seen
pu1_open() {
  [ -r /proc/net/route ] && [ -r /proc/net/dev ] || return 0
  [ "$(sed 1d /proc/net/route | grep -c .)" -eq 0 ] || return 0
  [ ! -r /proc/net/ipv6_route ] || ! awk '$10 != "lo"' /proc/net/ipv6_route | grep -q . || return 0
  [ "$(sed 1,2d /proc/net/dev | sed 's/:.*//; s/^ *//' | grep -vxc lo)" -eq 0 ] || return 0
  for _s in $PU1_SOCKS; do [ ! -S "$_s" ] || return 0; done
  [ "$(cat /etc/resolv.conf 2>/dev/null)" = "nameserver 127.0.0.1" ] || return 0
  return 1
}
if pu1_open; then
  rm -rf "$PRIV"
  echo "PU1: found an outside network, a network device other than lo, a socket of $PU1_SOCKS or another resolv.conf; it runs only in its own namespace"
  exit 1
fi
N2_AGENTS=claude
. "$REPO_DIR/scripts/premises/lib.sh"
. "$PREMISES_DIR/live.sh"
set +e   # each step handles its own status
TMUX_BIN=$(command -v tmux)
SOCK="" BASE="" DNS_PID=""
tm() { LC_ALL=C "$TMUX_BIN" -S "$SOCK" -f /dev/null "$@"; }
# run_procs <folder>: the ids of the processes (not this shell) whose working folder is <folder> or under it
run_procs() {
  python3 -I - "$$" "$1" <<'PY'
import os, sys
me, top = sys.argv[1], os.path.realpath(sys.argv[2])
for p in os.listdir("/proc"):
    if not p.isdigit() or p in (me, str(os.getpid()), str(os.getppid())):
        continue
    try:
        cwd = os.path.realpath(os.readlink("/proc/%s/cwd" % p))
    except OSError:
        continue
    if cwd == top or cwd.startswith(top + "/"):
        print(p)
PY
}
sweep() {
  [ -n "$1" ] && [ -d "$1" ] || return 0
  _ps=$(run_procs "$1"); [ -n "$_ps" ] || return 0
  kill $_ps 2>/dev/null; sleep 2
  _ps=$(run_procs "$1"); [ -z "$_ps" ] || kill -KILL $_ps 2>/dev/null
}
pu1_end() {
  trap - EXIT INT TERM HUP PIPE
  [ -z "$SOCK" ] || tm kill-server 2>/dev/null
  sweep "$BASE"
  [ -z "$DNS_PID" ] || kill "$DNS_PID" 2>/dev/null
  rm -rf "$PRIV"
  live_end "$1"
}
trap 'pu1_end $?' EXIT; trap 'pu1_end 129' HUP; trap 'pu1_end 130' INT; trap 'pu1_end 141' PIPE; trap 'pu1_end 143' TERM

case "$N2_SCRATCH$CLAUDE_BIN$TOOL_PATH$ZYGO_BIN" in
  *"'"* | *" "*) echo "PU1: a path holds a single quote or a space; this script cannot use it"; exit 1 ;;
esac
BASE="$N2_SCRATCH/PU1"
rm -rf "$BASE"; mkdir -p "$BASE"
DNS="$BASE/dns-all.txt"; : >"$DNS"

# The DNS recorder: each query name (lower case, no final dot) as one line of $DNS; the answer is REFUSED.
python3 -I - "$DNS" "$BASE/dns.ready" <<'PY' >"$BASE/dns.log" 2>&1 &
import socket, sys
out, ready = sys.argv[1:3]
s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
s.bind(("127.0.0.1", 53))
open(ready, "w").close()
while True:
    try:
        data, addr = s.recvfrom(4096)
    except OSError:
        continue
    if len(data) < 12:
        continue
    i, labels = 12, []
    while i < len(data) and data[i] != 0 and data[i] < 64 and len(labels) < 64:
        n = data[i]
        labels.append(data[i + 1:i + 1 + n].decode("ascii", "replace"))
        i += 1 + n
    name = ".".join(labels).lower()
    q_end = i + 5   # the zero byte, QTYPE, QCLASS
    with open(out, "a") as f:
        f.write((name or "?") + "\n")
    flags = 0x8000 | (data[2] & 0x79) << 8 | 5   # QR, the opcode and RD of the query; RCODE 5 (REFUSED)
    qd = 1 if q_end <= len(data) and data[4:6] == b"\x00\x01" else 0
    reply = data[0:2] + flags.to_bytes(2, "big") + qd.to_bytes(2, "big") + b"\x00\x00" * 3 + (data[12:q_end] if qd else b"")
    try:
        s.sendto(reply, addr)
    except OSError:
        pass
PY
DNS_PID=$!
LIVE_PIDS="$LIVE_PIDS $DNS_PID"
i=0; while [ ! -e "$BASE/dns.ready" ]; do
  kill -0 "$DNS_PID" 2>/dev/null || { echo "PU1: the DNS recorder did not start: $(cat "$BASE/dns.log")"; exit 1; }
  i=$((i + 1)); [ $i -lt 100 ] || { echo "PU1: the DNS recorder did not start in 10 s"; exit 1; }; sleep 0.1
done

# Self-test of the two recorders (no agent): one name lookup and one CONNECT through the mock.
new_run PU1/selftest
start_mock
getent hosts pu1-probe.invalid >/dev/null 2>&1
env -i PATH=/usr/bin:/bin curl -q -sS --max-time 5 --proxy "$MOCK_URL" https://pu1-probe.invalid/ >/dev/null 2>&1
stop_mock
if ! grep -qx 'pu1-probe.invalid' "$DNS" || ! grep -q '^pu1-probe\.invalid:443 ' "$RUN/rec/connect.txt" 2>/dev/null; then
  echo "PU1: the local recorders saw no probe in the namespace (a harness error)"; exit 1
fi

# The client version, in the namespace with a temporary HOME (never outside it).
new_run PU1/version
_v=$(cd "$R" && env -i PATH="$TOOL_PATH" HOME="$H" TMPDIR="$H" CLAUDE_CONFIG_DIR="$H/.claude" XDG_CONFIG_HOME="$H/.config" \
  XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" DISABLE_AUTOUPDATER=1 "$CLAUDE_BIN" --version 2>/dev/null)
VER=$(agent_ver "$_v")
agent_ok "$VER" "$PIN_CC" || { echo "PU1: claude is $(agent_show "$_v"); the minimum is $PIN_CC (docs/premises.md)"; exit 1; }
ZV=$(env -i PATH=/usr/bin:/bin HOME="$H" "$ZYGO_BIN" --version 2>/dev/null | head -n 1 | LC_ALL=C tr -cd ' -~')
echo "PU1: Claude Code $VER, ${ZV:-zygo ?}, $("$TMUX_BIN" -V)"

# pu1_words <arm>: the NAME=value words of the pane of one run (no value holds a space or a quote: checked above).
pu1_words() {
  echo HOME="$H" TMPDIR="$H/tmp" CLAUDE_CONFIG_DIR="$H/.claude" XDG_CONFIG_HOME="$H/.config" \
    XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" TERM=xterm-256color \
    LANG=C.UTF-8 USER=user LOGNAME=user HTTPS_PROXY="$MOCK_URL" NO_PROXY=127.0.0.1,localhost \
    CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1
  case "$1" in
    alone*) echo PATH="$TOOL_PATH" ANTHROPIC_BASE_URL="$MOCK_URL" ANTHROPIC_API_KEY="$DUMMY_KEY" ;;
    *) echo PATH="$RUN/zbin:$TOOL_PATH" ZYGO_NO_UPDATE_CHECK=1 ZYGO_CONFIG="$RUN/zygo.toml" ZYGO_LIVE_MOCK_KEY="$DUMMY_KEY" ;;
  esac
  case "$1" in control*) echo DISABLE_AUTOUPDATER=1 ;; esac
}
# main_reqs: the count of recorded main-loop requests (a tools list, no subagent id, no compaction)
main_reqs() {
  python3 -I - "$RUN/rec" <<'PY'
import glob, json, os, sys
n = 0
for f in glob.glob(os.path.join(sys.argv[1], "[0-9]*.json")):
    try:
        r = json.load(open(f))
    except (OSError, ValueError):
        continue
    b, h = r.get("body"), r.get("headers") or {}
    if isinstance(b, dict) and b.get("tools") and "x-claude-code-agent-id" not in h and "x-claude-code-compaction" not in h:
        n += 1
print(n)
PY
}

for a in $ARMS; do
  echo "PU1: run $a"
  new_run "PU1/$a"
  mkdir -p "$H/tmp" "$H/.local/state"
  start_mock
  mock_config "$RUN/zygo.toml"
  mkdir -p "$RUN/zbin" && ln -s "$ZYGO_BIN" "$RUN/zbin/zygo"
  RR=$(cd "$R" && pwd -P)
  # The state Claude Code writes after onboarding, with the folder trust answer and the official marketplace
  # auto-install marked policy_blocked (as live-mail.sh --en1).
  python3 -I - "$H/.claude/.claude.json" "$DUMMY_KEY" "$R" "$RR" <<'PY'
import json, sys
p, key = sys.argv[1:3]
proj = {"hasTrustDialogAccepted": True, "hasCompletedProjectOnboarding": True}
json.dump({"hasCompletedOnboarding": True, "numStartups": 5, "theme": "dark",
           "customApiKeyResponses": {"approved": [key[-20:]], "rejected": []},
           "projects": {d: proj for d in sys.argv[3:]},
           "officialMarketplaceAutoInstallAttempted": True, "officialMarketplaceAutoInstalled": False,
           "officialMarketplaceAutoInstallFailReason": "policy_blocked"}, open(p, "w"))
PY
  _w=""; for _x in $(pu1_words "$a"); do _w="$_w '$_x'"; done
  case "$a" in alone*) _prog="'$CLAUDE_BIN'" ;; *) _prog="zygo claude" ;; esac
  echo "cd '$R' && exec env -i$_w $_prog" >"$RUN/pane.sh"
  d0=$(wc -l <"$DNS" | tr -d ' ')
  SOCK="$RUN/tmux.sock"
  [ ${#SOCK} -le 100 ] || { echo "PU1: the socket path is longer than 100 characters; set N2_SCRATCH to a short folder"; exit 1; }
  env -i $(pu1_words "$a") "$TMUX_BIN" -S "$SOCK" -f /dev/null new-session -d -s pu1 -x 200 -y 50 -c "$R" -- /bin/sh "$RUN/pane.sh" ||
    { echo "PU1: tmux did not start the pane of $a"; exit 1; }
  # Type the prompt after the TUI had time to start; once more when no main-loop request came.
  ok=1
  for try in 1 2; do
    sleep 15
    tm send-keys -t "=pu1:" -l "tracer-pu1 go" 2>/dev/null; sleep 0.5; tm send-keys -t "=pu1:" Enter 2>/dev/null
    i=0; while [ "$(main_reqs)" -eq 0 ] && [ $i -lt 60 ]; do sleep 1; i=$((i + 1)); done
    [ "$(main_reqs)" -eq 0 ] || { ok=0; break; }
  done
  [ "$ok" -eq 0 ] && sleep 45
  tm capture-pane -p -t "=pu1:" >"$RUN/screen.txt" 2>/dev/null
  tm kill-server 2>/dev/null; SOCK=""
  sweep "$RUN"
  stop_mock
  sed -n "$((d0 + 1)),\$p" "$DNS" >"$BASE/$a-dns.txt"
  cp "$RUN/rec/connect.txt" "$BASE/$a-connect.txt" 2>/dev/null || : >"$BASE/$a-connect.txt"
  cp "$RUN/screen.txt" "$BASE/$a-screen.txt"
  echo "$RUN" >"$BASE/$a-run"
  if [ "$ok" -ne 0 ] || [ ! -s "$RUN/screen.txt" ]; then
    echo "PU1: run $a made no main-loop request or left no screen (a harness error); captures in $RUN"
    exit 1
  fi
done

pu1_record "$BASE" "$PRIV" "$VER" "${ZV:-zygo ?}" "$PIN_CC" "$REPO_DIR/fixtures/claude-code/update"
