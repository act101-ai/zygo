#!/bin/sh
# PU2 (OpenCode 2.x; client-model K§6.5.4 "Fact" and "Release source", K§9 P4-11, K-D40; node UP-6): under a zygo
# launch, the pinned OpenCode requests its own release source at a TUI start, as it does with no zygo, and does not
# with its own update check off (`{"autoupdate": false}` in its user config). Also reads the release source of K§6.5.4
# once.
# Usage: sh scripts/premises/run-PU2.sh
#        sh scripts/premises/run-PU2.sh --verdict <folder> <client version> <zygo version line>
#   Five TUI runs, in this order: zygo-1, zygo-2 (`zygo opencode`, OpenCode's defaults), control-1, control-2
#   (`zygo opencode` with `{"autoupdate": false}` in $XDG_CONFIG_HOME/opencode/opencode.json of the temporary HOME, a
#   layer that OpenCode reads under zygo), alone-1 (`opencode --standalone` directly on the mock, no zygo, with a mock
#   provider in OPENCODE_CONFIG_CONTENT). Each run has OPENCODE_DISABLE_MODELS_FETCH=1 (the same in every run; the update
#   check does not read it). Each run waits for the TUI (`ctrl+p` on the screen, 30 s), types one prompt
#   (`tracer-pu2 go`), waits for its request at the mock (60 s), then for OpenCode's own log line of the update check
#   (`update check` or `Could not check for OpenCode updates`) plus 5 s, at most 45 s.
#   Observers: the mock is HTTPS_PROXY, HTTP_PROXY and ALL_PROXY (each CONNECT refused and recorded in connect.txt), and
#   a DNS listener on 127.0.0.1:53 (each query refused and recorded). A host of a run is a CONNECT host or a DNS name.
#   A third observer, OpenCode's own log (the lines of its update check, under the run HOME), goes to the summary as
#   update_log_<arm> lines; it does not change the verdict.
#   Verdict (pu2_verdict; the rules of run-PU1.sh). Two kinds of host are left out first: a host in every run (every
#   zygo run, every control run and the run with no zygo: the traffic of every start, such as the model API host), and
#   a host in a control run but not in the run with no zygo (the traffic of the zygo launch). For each other host of a
#   zygo run or of the run with no zygo:
#   - in every zygo run, in the run with no zygo, in no control run: a release request -> `PU2 verified`;
#   - in the run with no zygo only (no zygo run, no control run): the zygo launch hides it -> `PU2 failed`;
#   - in a control run (the control did not suppress it), in some but not all zygo runs, in every zygo run but not in
#     the run with no zygo, or a verified host and a failed host together: a mixed result ->
#     `PU2 not run: mixed result: ...`, which names each such host and its case;
#   - no such host, but a host in every run: `PU2 not run: mixed result: <host> is also in control-1 control-2 (the
#     control did not suppress it)` for each host in every run;
#   - no host in any run -> `PU2 not run: no release request in any arm, also with no zygo` (D11).
#   Writes fixtures/opencode/update/ (summary.txt and the capture files) only for verified or failed.
#   --verdict (no agent, no network; lib_test.sh): the summary and the verdict of <folder> on stdout; <folder> holds
#   <arm>-connect.txt and <arm>-dns.txt of each arm, optional <arm>-log.txt, and npm.rc (and npm.json) of the GET.
#   Exit status: 0, verified or failed; 4, not run (one `PU2 not run: <reason>` line, no fixture); 1, a harness error;
#   2, a usage error.
# Linux only (unprivileged user namespaces, unshare with --map-user). Needs opencode (OpenCode 2.x at or above the pin
# of docs/premises.md, first on PATH), tmux, python3, curl, ip, and ZYGO_BIN (default target/release/zygo;
# cargo build -p zygo --release --locked).
#
# What this run does to the machine:
# - A preflight makes the namespace of the run once (below) and ends it, before the GET. A machine that cannot make
#   it (user namespaces blocked, no --map-user, a resolv.conf that cannot be replaced, an OpenCode install folder that
#   cannot be made read-only) is `not run` with the reason. A system OpenCode config (/etc/opencode) is `not run` too.
# - The script itself makes exactly one GET: https://registry.npmjs.org/opencode-ai/latest, under `env -i` with
#   `curl -q` (no ~/.curlrc), with no header, no credential, no cookie and no user data. The body goes to a private
#   folder (mktemp -d under TMPDIR), which is removed on every exit; only `name` and `version` are kept.
# - Then it starts itself again in a namespace of its own (unshare -rnm, then unshare -U back to the caller's uid
#   and gid): a network with the loopback device only; empty tmpfs folders over /run/systemd/resolve and /run/nscd;
#   /dev/null over the avahi and D-Bus system sockets; /etc/resolv.conf holds `nameserver 127.0.0.1` (as run-PU1.sh);
#   the folder of the installed OpenCode is bound read-only over itself. The second start reads a token from the
#   private folder; it refuses to run with another token, or when it finds a route, a network device other than lo,
#   one of those sockets, or another resolv.conf. No program of the run can reach a host outside the machine.
# - The installed OpenCode is never started: each run starts a copy in the run folder (first on the PATH of the
#   run). The sha256 of the installed binary is read before the GET and compared after the run (a change: exit 1).
# - OpenCode, zygo and the tmux server of each run start under env -i with a temporary HOME, TMPDIR and XDG folders
#   in the scratch folder, the dummy key and the mock upstream of lib.sh: no login is read, nothing under the real
#   HOME is written. Every process whose working folder is in the run folder is ended on every exit.
set -u
REPO_DIR=$(cd "$(dirname "$0")/../.." && pwd)
: "${ZYGO_BIN:=$REPO_DIR/target/release/zygo}"
PU2_SOCKS="/run/systemd/resolve/io.systemd.Resolve /run/nscd/socket /run/avahi-daemon/socket /run/dbus/system_bus_socket"
NPM_URL=https://registry.npmjs.org/opencode-ai/latest
ARMS="zygo-1 zygo-2 control-1 control-2 alone-1"
not_run() { echo "PU2 not run: $1"; exit 4; }

# pu2_verdict <folder> <npm folder> <client version> <zygo version line> <pin>: the summary on stdout (rules above).
pu2_verdict() {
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
    if npm_name != "opencode-ai":
        raise ValueError("the package name is not opencode-ai")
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
# OpenCode's own log lines of the update check: the message, and its reason and action when the line has them.
MSGS = ("update check skipped", "update check done", "update check failed", "Could not check for OpenCode updates",
        "update check")
def log_of(a):
    out = []
    try:
        lines = open(os.path.join(base, a + "-log.txt"), errors="replace").read().splitlines()
    except OSError:
        lines = []
    for line in lines:
        m = next((x for x in MSGS if x in line), None)
        if m is None:
            continue
        e = m
        for k in ("reason", "action"):
            v = re.search(r'\b%s["\']?\s*[=:]\s*["\']?([A-Za-z0-9_.-]+)' % k, line)
            if v:
                e += " %s=%s" % (k, v.group(1))
        if e not in out:
            out.append(e)
    return "; ".join(out) or "none"
def j(s):
    return " ".join(sorted(s)) or "none"
print("pu2: %s" % verdict)
print("client: OpenCode %s" % ver)
print("zygo: %s" % zv)
print("platform: Linux")
print("arms: %s" % " ".join(arms))
for a in arms:
    print("hosts_%s: %s" % (a, j(hs[a])))
print("release_request_hosts: %s" % j(good))
print("alone_release_request_hosts: %s" % j(alone - c_any))
for a in arms:
    print("update_log_%s: %s" % (a, log_of(a)))
print("observer: HTTPS_PROXY CONNECT log, loopback DNS log and OpenCode's own log, loopback-only network namespace")
print("announces_own_updates: %s" % {"verified": "true", "failed": "false"}.get(verdict, "-"))
print("npm_result: %s" % npm_result)
print("npm_name: %s" % npm_name)
print("npm_version: %s" % npm_version)
print("release_source: %s" % source)
PY
}

# --- --verdict: the verdict of a folder of host lists (no agent, no network) -----------------------------------
if [ "${1:-}" = --verdict ]; then
  [ "$#" -eq 4 ] && [ -d "$2" ] || { echo "usage: run-PU2.sh --verdict <folder> <client version> <zygo version line>"; exit 2; }
  _pin=$(sed -n 's/^OpenCode: *//p' "$REPO_DIR/docs/premises.md" | head -n 1)
  _out=$(pu2_verdict "$2" "$2" "$3" "$4" "$_pin") || { echo "PU2: the verdict script failed"; exit 1; }
  printf '%s\n' "$_out"
  case "$_out" in "pu2: not run: "*) not_run "$(printf '%s\n' "$_out" | sed -n 's/^pu2: not run: //p')" ;; esac
  exit 0
fi
[ "$#" -eq 0 ] || { echo "usage: run-PU2.sh | run-PU2.sh --verdict <folder> <client version> <zygo version line>"; exit 2; }

# PU2_SETUP: the namespace of the run, made by the root of a new user namespace (unshare -rnm); $1 is the private
# folder (its file ocdir names the folder of the installed OpenCode). A step that fails names itself on stderr and
# exits 1.
PU2_SETUP='fail() { echo "$1" >&2; exit 1; }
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
[ "$(cat /etc/resolv.conf 2>/dev/null)" = "nameserver 127.0.0.1" ] || fail "/etc/resolv.conf does not hold nameserver 127.0.0.1 after the setup"
_d=$(cat "$1/ocdir") && [ -d "$_d" ] || fail "cannot make the OpenCode install folder read-only in the namespace"
mount --bind "$_d" "$_d" && mount -o remount,bind,ro "$_d" || fail "cannot make the OpenCode install folder read-only in the namespace"
# The options of the last mount on the folder (mountinfo field 6) start with ro.
_o=$(awk -v d="$_d" "\$5 == d { o = \$6 } END { print o }" /proc/self/mountinfo)
case "$_o," in ro,*) ;; *) fail "cannot make the OpenCode install folder read-only in the namespace" ;; esac'

# --- stage 0: outside the namespace (gates, preflight, the one GET) ---------------------------------------------
if [ -z "${PU2_NS:-}" ]; then
  [ -z "${PU2_PRIV:-}" ] || { echo "PU2: PU2_PRIV comes from the environment; unset it"; exit 1; }
  { [ "$(uname -s)" = Linux ] && command -v unshare >/dev/null && command -v ip >/dev/null; } ||
    not_run "no Linux with unshare on the machine of the run"
  command -v opencode >/dev/null || not_run "opencode is not on PATH"
  [ ! -e /etc/opencode ] || not_run "a system OpenCode config /etc/opencode exists"
  case "$ZYGO_BIN" in /*) ;; *) not_run "no zygo release build (ZYGO_BIN)" ;; esac
  { [ -f "$ZYGO_BIN" ] && [ -x "$ZYGO_BIN" ]; } || not_run "no zygo release build (ZYGO_BIN)"
  command -v tmux >/dev/null || { echo "PU2: tmux is not on PATH"; exit 1; }
  for _t in python3 curl sha256sum; do command -v "$_t" >/dev/null || { echo "PU2: $_t is not on PATH"; exit 1; }; done
  OC_REAL=$(readlink -f "$(command -v opencode)") && [ -f "$OC_REAL" ] || { echo "PU2: cannot resolve the installed opencode"; exit 1; }
  case "$OC_REAL" in *"'"* | *" "*) echo "PU2: the path of the installed opencode holds a quote or a space"; exit 1 ;; esac
  OC_SUM0=$(sha256sum "$OC_REAL") || { echo "PU2: cannot read the sha256 of $OC_REAL"; exit 1; }
  _self="$(cd "$(dirname "$0")" && pwd)/run-PU2.sh"
  # The private folder (the token, the resolv.conf file, the GET body) is removed on every exit of stage 0.
  PRIV=""
  trap '[ -z "$PRIV" ] || rm -rf "$PRIV"' EXIT
  trap 'exit 129' HUP; trap 'exit 130' INT; trap 'exit 143' TERM
  PRIV=$(mktemp -d "${TMPDIR:-/tmp}/pu2.XXXXXX") || exit 1
  case "$PRIV" in *"'"* | *" "*) echo "PU2: TMPDIR holds a quote or a space"; exit 1 ;; esac
  printf 'nameserver 127.0.0.1\n' >"$PRIV/resolv.conf"
  dirname "$OC_REAL" >"$PRIV/ocdir"
  TOKEN=$(od -An -N16 -tx1 /dev/urandom | tr -d ' \n')
  [ ${#TOKEN} -eq 32 ] || { echo "PU2: no token from /dev/urandom"; exit 1; }
  (umask 077 && printf '%s\n' "$TOKEN" >"$PRIV/token")
  # Preflight: the namespace of the run once, before the GET.
  unshare -rn true 2>/dev/null || not_run "unprivileged user namespaces are blocked on the machine of the run"
  unshare --help 2>&1 | grep -q -- '--map-user' || not_run "unshare has no --map-user (util-linux 2.36 or later)"
  _pf=$(unshare -rnm sh -c "$PU2_SETUP"'
exec unshare -U --map-user="$2" --map-group="$3" true' pu2 "$PRIV" "$(id -u)" "$(id -g)" 2>&1) || {
    case "$_pf" in *"OpenCode install folder read-only"*) not_run "cannot make the OpenCode install folder read-only in the namespace" ;; esac
    not_run "the machine cannot make the namespace of the run: $(printf '%s\n' "$_pf" | head -n 1 | LC_ALL=C tr -cd ' -~')"
  }
  # The one GET: no proxy variable, no token, no ~/.curlrc (-q), no header, no credential.
  _rc=0
  env -i PATH=/usr/bin:/bin curl -q -sS --fail --max-time 10 --proto '=https' --max-filesize 1048576 \
    -o "$PRIV/npm.json" "$NPM_URL" 2>"$PRIV/npm.err" || _rc=$?
  echo "$_rc" >"$PRIV/npm.rc"
  _rc=0
  unshare -rnm sh -c "$PU2_SETUP"'
exec unshare -U --map-user="$2" --map-group="$3" env PU2_NS="$4" PU2_PRIV="$1" sh "$5"' \
    pu2 "$PRIV" "$(id -u)" "$(id -g)" "$TOKEN" "$_self" || _rc=$?
  [ "$(sha256sum "$OC_REAL" 2>/dev/null)" = "$OC_SUM0" ] || { echo "PU2: the installed OpenCode changed"; exit 1; }
  exit "$_rc"
fi

# --- stage 1: inside the namespace -------------------------------------------------------------------------
# The private folder and its token come from stage 0 only: a PU2_NS or PU2_PRIV of a caller does not match.
PRIV=${PU2_PRIV:-}
if [ -z "$PRIV" ] || [ ! -d "$PRIV" ] || [ -L "$PRIV" ] || [ "$(stat -c %u "$PRIV" 2>/dev/null)" != "$(id -u)" ] ||
  [ "$(cat "$PRIV/token" 2>/dev/null)" != "$PU2_NS" ]; then
  echo "PU2: PU2_NS or PU2_PRIV does not come from the first start of this script; start it with neither set"
  exit 1
fi
# pu2_open: 0 when a route, a network device other than lo, a socket of PU2_SOCKS or another resolv.conf is seen
pu2_open() {
  [ -r /proc/net/route ] && [ -r /proc/net/dev ] || return 0
  [ "$(sed 1d /proc/net/route | grep -c .)" -eq 0 ] || return 0
  [ ! -r /proc/net/ipv6_route ] || ! awk '$10 != "lo"' /proc/net/ipv6_route | grep -q . || return 0
  [ "$(sed 1,2d /proc/net/dev | sed 's/:.*//; s/^ *//' | grep -vxc lo)" -eq 0 ] || return 0
  for _s in $PU2_SOCKS; do [ ! -S "$_s" ] || return 0; done
  [ "$(cat /etc/resolv.conf 2>/dev/null)" = "nameserver 127.0.0.1" ] || return 0
  return 1
}
if pu2_open; then
  rm -rf "$PRIV"
  echo "PU2: found an outside network, a network device other than lo, a socket of $PU2_SOCKS or another resolv.conf; it runs only in its own namespace"
  exit 1
fi
N2_AGENTS=opencode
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
pu2_end() {
  trap - EXIT INT TERM HUP PIPE
  [ -z "$SOCK" ] || tm kill-server 2>/dev/null
  sweep "$BASE"
  [ -z "$DNS_PID" ] || kill "$DNS_PID" 2>/dev/null
  rm -rf "$PRIV"
  live_end "$1"
}
trap 'pu2_end $?' EXIT; trap 'pu2_end 129' HUP; trap 'pu2_end 130' INT; trap 'pu2_end 141' PIPE; trap 'pu2_end 143' TERM

case "$N2_SCRATCH$OPENCODE_BIN$TOOL_PATH$ZYGO_BIN" in
  *"'"* | *" "*) echo "PU2: a path holds a single quote or a space; this script cannot use it"; exit 1 ;;
esac
BASE="$N2_SCRATCH/PU2"
rm -rf "$BASE"; mkdir -p "$BASE"
DNS="$BASE/dns-all.txt"; : >"$DNS"

# The executable: a copy in the run folder, first on the PATH of each run (as run-opencode.sh). The installed binary
# is never started; its folder is read-only in this namespace.
mkdir -p "$BASE/ocbin" && cp "$OPENCODE_BIN" "$BASE/ocbin/opencode" && chmod 555 "$BASE/ocbin/opencode" ||
  { echo "PU2: cannot copy $OPENCODE_BIN into the run folder"; exit 1; }
OPENCODE_BIN="$BASE/ocbin/opencode"
TOOL_PATH="$BASE/ocbin:${TOOL_PATH#*:}"
[ "$(PATH=$TOOL_PATH command -v opencode)" = "$OPENCODE_BIN" ] || { echo "PU2: the copy of opencode is not first on the PATH of the run"; exit 1; }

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
  kill -0 "$DNS_PID" 2>/dev/null || { echo "PU2: the DNS recorder did not start: $(cat "$BASE/dns.log")"; exit 1; }
  i=$((i + 1)); [ $i -lt 100 ] || { echo "PU2: the DNS recorder did not start in 10 s"; exit 1; }; sleep 0.1
done

# Self-test of the two recorders (no agent): one name lookup and one CONNECT through the mock.
new_run PU2/selftest
start_mock
getent hosts pu2-probe.invalid >/dev/null 2>&1
env -i PATH=/usr/bin:/bin curl -q -sS --max-time 5 --proxy "$MOCK_URL" https://pu2-probe.invalid/ >/dev/null 2>&1
stop_mock
if ! grep -qx 'pu2-probe.invalid' "$DNS" || ! grep -q '^pu2-probe\.invalid:443 ' "$RUN/rec/connect.txt" 2>/dev/null; then
  echo "PU2: the local recorders saw no probe in the namespace (a harness error)"; exit 1
fi

# The client version, in the namespace with a temporary HOME (never outside it), its update check off for this call.
new_run PU2/version
_v=$(cd "$R" && env -i PATH="$TOOL_PATH" HOME="$H" TMPDIR="$H" XDG_CONFIG_HOME="$H/.config" XDG_DATA_HOME="$H/.local/share" \
  XDG_CACHE_HOME="$H/.cache" XDG_STATE_HOME="$H/.local/state" OPENCODE_DISABLE_AUTOUPDATE=1 "$OPENCODE_BIN" --version 2>/dev/null)
# OpenCode 2.x prints `opencode v<version>`: the program name and the v go first.
VER=$(agent_ver "$(printf '%s\n' "$_v" | sed 's/^[[:blank:]]*opencode[[:blank:]][[:blank:]]*//; s/^[[:blank:]]*v//')")
{ [ -n "$VER" ] && agent_ok "$VER" 2.0.0; } || not_run "no OpenCode 2.x binary ($(agent_show "$_v"))"
agent_ok "$VER" "$PIN_OC" || not_run "OpenCode $VER is below the pin $PIN_OC"
ZV=$(env -i PATH=/usr/bin:/bin HOME="$H" "$ZYGO_BIN" --version 2>/dev/null | head -n 1 | LC_ALL=C tr -cd ' -~')
echo "PU2: OpenCode $VER, ${ZV:-zygo ?}, $("$TMUX_BIN" -V)"

# pu2_words <arm>: the NAME=value words of the pane of one run (no value holds a space or a quote: checked above).
pu2_words() {
  echo HOME="$H" TMPDIR="$H/tmp" XDG_CONFIG_HOME="$H/.config" XDG_DATA_HOME="$H/.local/share" XDG_CACHE_HOME="$H/.cache" \
    XDG_STATE_HOME="$H/.local/state" TERM=xterm-256color LANG=C.UTF-8 USER=user LOGNAME=user HTTPS_PROXY="$MOCK_URL" \
    HTTP_PROXY="$MOCK_URL" ALL_PROXY="$MOCK_URL" NO_PROXY=127.0.0.1,localhost OPENCODE_DISABLE_MODELS_FETCH=1
  case "$1" in
    alone*) echo PATH="$TOOL_PATH" ;;
    *) echo PATH="$RUN/zbin:$TOOL_PATH" ZYGO_NO_UPDATE_CHECK=1 ZYGO_CONFIG="$RUN/zygo.toml" ZYGO_LIVE_MOCK_KEY="$DUMMY_KEY" ;;
  esac
}
# has_req: 0 when a recorded request holds the prompt of the run
has_req() { grep -qs tracer-pu2 "$RUN"/rec/[0-9]*.json; }
# oc_log: OpenCode's own log lines of the update check in the run HOME (printable ASCII, at most 400 characters each)
oc_log() {
  {
    [ ! -d "$H/.local/share/opencode/log" ] || grep -rhas -e 'update check' -e 'Could not check for OpenCode updates' "$H/.local/share/opencode/log"
    for _d in "$H/.local/state/opencode" "$H/.cache/opencode"; do
      [ ! -d "$_d" ] || grep -rhas --include='*.log' -e 'update check' -e 'Could not check for OpenCode updates' "$_d"
    done
  } | LC_ALL=C tr -cd ' -~\n' | cut -c1-400
}

for a in $ARMS; do
  echo "PU2: run $a"
  new_run "PU2/$a"
  mkdir -p "$H/tmp" "$H/.local/state"
  start_mock
  mock_config "$RUN/zygo.toml"
  mkdir -p "$RUN/zbin" && ln -s "$ZYGO_BIN" "$RUN/zbin/zygo"
  case "$a" in
    control*) mkdir -p "$H/.config/opencode" && printf '{"autoupdate": false}\n' >"$H/.config/opencode/opencode.json" ;;
  esac
  _w=""; for _x in $(pu2_words "$a"); do _w="$_w '$_x'"; done
  case "$a" in
    alone*)
      # A mock provider in the OpenCode 2.x config shape (as zygo writes it), with the dummy key.
      python3 -I - "$RUN/alone.json" "$MOCK_URL" "$DUMMY_KEY" <<'PY'
import json, sys
p, url, key = sys.argv[1:4]
lim = {"limit": {"context": 200000, "output": 4000}, "name": "live-mock"}
json.dump({"$schema": "https://opencode.ai/config.json", "model": "mock/live-mock",
           "providers": {"mock": {"package": "aisdk:@ai-sdk/anthropic", "name": "mock",
                                  "settings": {"baseURL": url + "/v1", "apiKey": key},
                                  "models": {"live-mock": lim}}}}, open(p, "w"))
PY
      echo "cd '$R' && exec env -i$_w OPENCODE_CONFIG_CONTENT=\"\$(cat '$RUN/alone.json')\" '$OPENCODE_BIN' --standalone" >"$RUN/pane.sh" ;;
    *) echo "cd '$R' && exec env -i$_w zygo opencode" >"$RUN/pane.sh" ;;
  esac
  d0=$(wc -l <"$DNS" | tr -d ' ')
  SOCK="$RUN/tmux.sock"
  [ ${#SOCK} -le 100 ] || { echo "PU2: the socket path is longer than 100 characters; set N2_SCRATCH to a short folder"; exit 1; }
  env -i $(pu2_words "$a") "$TMUX_BIN" -S "$SOCK" -f /dev/null new-session -d -s pu2 -x 200 -y 50 -c "$R" -- /bin/sh "$RUN/pane.sh" ||
    { echo "PU2: tmux did not start the pane of $a"; exit 1; }
  # The TUI is ready when its screen shows ctrl+p (0.2 s polls, at most 30 s).
  i=0; while ! tm capture-pane -p -t "=pu2:" 2>/dev/null | grep -q 'ctrl+p'; do
    i=$((i + 1)); [ $i -lt 150 ] || break; sleep 0.2
  done
  if tm capture-pane -p -t "=pu2:" 2>/dev/null | grep -q 'is not supported'; then
    tm capture-pane -p -t "=pu2:" >"$RUN/screen.txt" 2>/dev/null
    not_run "zygo refuses OpenCode $VER"
  fi
  # Type the prompt; once more when no request with it came in 60 s. Each try first lets the TUI settle (2 s) and,
  # while no request has come in, closes a dialog that may have opened (Escape): in run 2 of 2026-12-02 the prompt of
  # zygo-2 went into OpenCode's "Connect an integration" dialog.
  ok=1
  for try in 1 2; do
    sleep 2; has_req || { tm send-keys -t "=pu2:" Escape 2>/dev/null; sleep 0.5; }
    tm send-keys -t "=pu2:" -l "tracer-pu2 go" 2>/dev/null; sleep 0.5; tm send-keys -t "=pu2:" Enter 2>/dev/null
    i=0; while ! has_req && [ $i -lt 60 ]; do sleep 1; i=$((i + 1)); done
    has_req && { ok=0; break; }
  done
  # Idle: until OpenCode's own log has a line of its update check, then 5 s more; at most 45 s.
  if [ "$ok" -eq 0 ]; then
    i=0; while [ -z "$(oc_log)" ] && [ $i -lt 90 ]; do sleep 0.5; i=$((i + 1)); done
    if [ -n "$(oc_log)" ]; then sleep 5; fi
  fi
  tm capture-pane -p -t "=pu2:" >"$RUN/screen.txt" 2>/dev/null
  tm kill-server 2>/dev/null; SOCK=""
  sweep "$RUN"
  stop_mock
  sed -n "$((d0 + 1)),\$p" "$DNS" >"$BASE/$a-dns.txt"
  cp "$RUN/rec/connect.txt" "$BASE/$a-connect.txt" 2>/dev/null || : >"$BASE/$a-connect.txt"
  oc_log >"$BASE/$a-log.txt"
  cp "$RUN/screen.txt" "$BASE/$a-screen.txt"
  echo "$RUN" >"$BASE/$a-run"
  if [ "$ok" -ne 0 ] || [ ! -s "$RUN/screen.txt" ]; then
    echo "PU2: run $a made no request with tracer-pu2 or left no screen (a harness error); captures in $RUN"
    exit 1
  fi
done

# The verdict and the summary (pu2_verdict). A not-run verdict removes an earlier fixture: the record is then D11's.
pu2_verdict "$BASE" "$PRIV" "$VER" "${ZV:-zygo ?}" "$PIN_OC" >"$BASE/summary.txt" || { echo "PU2: the verdict script failed"; exit 1; }
V=$(sed -n 's/^pu2: //p' "$BASE/summary.txt")
OUT="$REPO_DIR/fixtures/opencode/update"
rm -rf "$OUT"
case "$V" in
  verified | failed) ;;
  "not run: "*) cat "$BASE/summary.txt"; not_run "${V#not run: }" ;;
  *) echo "PU2: no verdict line in the summary"; exit 1 ;;
esac
mkdir -p "$OUT"
# unshort: the TUI shows the run folder shortened (`/…/zygo-te…/pu2/PU2/zygo-1/repo`), which scrub.py cannot map and
# which can hold a cut-off part of the scratch path (a user name). A word with `…` that ends in `/repo` becomes `/repo`;
# any other word with `…/` becomes `<short-path>`.
unshort() { LC_ALL=C sed 's#[^ ]*…[^ ]*/repo#/repo#g; s#[^ ]*…/[^ ]*#<short-path>#g'; }
# Each capture scrubbed with the run folder of its arm (scrub.py maps <run>/home and <run>/repo).
RUN="$BASE"; scrub "$BASE/summary.txt" >"$OUT/summary.txt"
for a in $ARMS; do
  RUN=$(cat "$BASE/$a-run")
  for k in connect dns log; do scrub "$BASE/$a-$k.txt" >"$OUT/$a-$k.txt"; done
  case "$a" in zygo-1 | control-1) scrub "$BASE/$a-screen.txt" | unshort >"$OUT/$a-screen.txt" ;; esac
done
cat "$OUT/summary.txt"
echo "PU2 $V (OpenCode $VER): announces_own_updates $(sed -n 's/^announces_own_updates: //p' "$OUT/summary.txt"); release_source $(sed -n 's/^release_source: //p' "$OUT/summary.txt")"
exit 0
