# Functions of live-mail.sh --en1 that the offline test (live-mail_test.sh) also runs: en1_open, run_procs, en1_cause.
# Sourced by live-mail.sh and the test; definitions only. EN1_PROC is the /proc root (default /proc; the test sets
# a made-up tree). en1_cause reads HK, RUN and EN1_TOOL.
EN1_PROC=${EN1_PROC:-/proc}
# EN1_SOCKS: the local sockets that can make a name lookup or reach a service outside the namespace: the
# systemd-resolved socket, the nscd socket, the avahi socket, the D-Bus system bus. The second start hides each
# (a tmpfs over the folders of the first two, /dev/null bound over the other two, when present).
EN1_SOCKS="/run/systemd/resolve/io.systemd.Resolve /run/nscd/socket /run/avahi-daemon/socket /run/dbus/system_bus_socket"
# en1_open: 0 when a route, a network device other than lo or a socket of EN1_SOCKS is seen (or a table of the
# network is unreadable)
en1_open() {
  [ -r "$EN1_PROC/net/route" ] && [ -r "$EN1_PROC/net/dev" ] || return 0
  [ "$(sed 1d "$EN1_PROC/net/route" | grep -c .)" -eq 0 ] || return 0
  [ ! -r "$EN1_PROC/net/ipv6_route" ] || ! awk '$10 != "lo"' "$EN1_PROC/net/ipv6_route" | grep -q . || return 0
  [ "$(sed 1,2d "$EN1_PROC/net/dev" | sed 's/:.*//; s/^ *//' | grep -vxc lo)" -eq 0 ] || return 0
  for _s in $EN1_SOCKS; do [ ! -S "$_s" ] || return 0; done
  return 1
}
# run_procs <folder> [<argv words>]: the ids of the processes (not this shell) whose working folder is <folder> or
# a folder under it (a path boundary: <folder>-x is not under <folder>); the arguments of a process alone never
# select it. With <argv words>, only those whose program is named zygo and whose arguments after the program are
# these words (Linux /proc; read only).
run_procs() {
  python3 -I - "$EN1_PROC" "$$" "$@" <<'PY'
import os, sys
root, me, top, want = sys.argv[1], sys.argv[2], os.path.realpath(sys.argv[3]), sys.argv[4:]
for p in os.listdir(root):
    if not p.isdigit() or p == me or p == str(os.getpid()):
        continue
    try:
        argv = open(os.path.join(root, p, "cmdline"), "rb").read().split(b"\0")[:-1]
        argv = [a.decode("utf-8", "replace") for a in argv]
        cwd = os.path.realpath(os.readlink(os.path.join(root, p, "cwd")))
    except OSError:
        continue
    if not (cwd == top or cwd.startswith(top + "/")):
        continue
    if not want or (argv and os.path.basename(argv[0]) == "zygo" and argv[1:] == want):
        print(p)
PY
}
EN1_TOOL=toolu_en1_00_bash   # the tool-use id of the watch call (steps.py: toolu_<prefix>_<step>_<tool>)
# en1_cause <hook inputs at the mark> <main-loop requests at the mark>: JSON {hook, req, last}, each yes or no: a
# UserPromptSubmit input of the main loop saved after the mark, the first main-loop request after the mark (any
# message), and that request's last message hold Claude Code's task notification of the watch call: the words
# <task-notification>, <tool-use-id>EN1_TOOL</tool-use-id> and <status>completed</status>.
en1_cause() {
  python3 -I - "$HK" "$RUN/rec" "$1" "$2" "$EN1_TOOL" <<'PY'
import glob, json, os, re, sys
hk, rec, hmark, mmark, tool = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5]
words = ["<task-notification>", "<tool-use-id>%s</tool-use-id>" % tool, "<status>completed</status>"]
holds = lambda s: all(w in s for w in words)
out = {"hook": "no", "req": "no", "last": "no"}
for f in sorted(os.listdir(hk)):
    m = re.match(r"^([0-9]+)-UserPromptSubmit-main\.json$", f)
    if not m or int(m.group(1)) <= hmark:
        continue
    try:
        p = json.load(open(os.path.join(hk, f))).get("prompt")
    except (OSError, ValueError, AttributeError):
        continue
    if isinstance(p, str) and holds(p):
        out["hook"] = "yes"
k = 0
for f in sorted(glob.glob(os.path.join(rec, "[0-9]*.json"))):
    try:
        r = json.load(open(f))
    except (OSError, ValueError):
        continue
    b, h = r.get("body"), r.get("headers") or {}
    if not (isinstance(b, dict) and b.get("tools") and "x-claude-code-agent-id" not in h and "x-claude-code-compaction" not in h):
        continue
    k += 1
    if k > mmark:
        msgs = b.get("messages") or [None]
        # the JSON escapes of quotes and new lines undone, so the words match the text of a message
        texts = json.dumps(msgs, ensure_ascii=False).replace("\\\"", "\"").replace("\\n", "\n")
        out["req"] = "yes" if holds(texts) else "no"
        last = json.dumps(msgs[-1], ensure_ascii=False).replace("\\\"", "\"").replace("\\n", "\n")
        out["last"] = "yes" if holds(last) else "no"
        break
print(json.dumps(out))
PY
}
