#!/bin/sh
# Premise PA9 (auth providers design A§5.4, A§7; node LM-1): a `zygo claude` session leaves the operator's default
# model as it was. Claude Code's `/model <role>` saves "model": "<role>" in the user settings file of its config
# folder; the launcher gives `model` back to the value it had at the start when the agent ends. The session starts on
# the main role `lead`, so `/model lead` first (recorded as `model_during_lead`), then `/model code`. Pass, in each of
# two halves: `/model code` writes `code` into the file during the session, and after `/exit` the file holds the
# start value of `model` and every other key as before.
# Usage: sh scripts/premises/live-model-default.sh --zygo <path>   (<path>: cargo build -p zygo)
# Writes fixtures/claude-code/live/pa9/result.json (premise, claude_code_version, date, the halves `key` and
# `login`, each with the `model` values before, during and after, `other_keys_same` and `restored`, and `result`).
# It writes the record only when both halves ran; a half that cannot run is `facts recorded` with the reason.
#
# Method: key mode: a temporary HOME and the mock upstream (the dummy key, no model request is made), the user
# settings file holds "model": "fable" and other keys. Login mode: the real HOME and the stored login, a role set
# that routes to `claude` (`@claude` pins), no model request is made; the real ~/.claude/settings.json is saved
# before, and set back from the saved bytes at the end when the session did not.
#
# What this run does to the operator's machine:
# - The login half runs with no CLAUDE_CONFIG_DIR (the login of ~/.claude). Claude Code reads the operator's login (~/.claude, or the macOS Keychain item) and may refresh it and call
#   api.anthropic.com at start, as it normally does. The script never runs a login command.
# - `/model code` writes "model": "code" into ~/.claude/settings.json (login half); the zygo launcher sets it back.
# - zygo state of the login half (its approvals, plugin store, sessions) goes under the run folder (XDG_*_HOME); the
#   plugin approval questions of the launch are answered yes there. The operator's zygo state does not change.
# - Claude Code writes a transcript folder under ~/.claude/projects/ and a "projects" entry in ~/.claude.json for the
#   temporary repository of the login half (it answers the folder trust question yes for that one path). On every
#   exit after the first Claude Code start the script deletes the transcript folder whose name is that path's name
#   and the "projects" entry of exactly that path (the real path and the path as written), and changes no other
#   folder, key or entry; it writes ~/.claude.json by a rename in the same folder and leaves it as it is when it
#   does not parse. It leaves nothing of its own behind.
# - The sessions run in a private tmux server (tmux -L zygo-pa9-<pid>); the traps end it.
N2_AGENTS=claude
[ "${1:-}" = --zygo ] && [ -n "${2:-}" ] && [ $# -eq 2 ] || { echo "usage: sh scripts/premises/live-model-default.sh --zygo <path>"; exit 1; }
[ -f "$2" ] && [ -x "$2" ] || { echo "live: $2 is not an executable file"; exit 1; }
for t in tmux python3 jq git; do command -v "$t" >/dev/null || { echo "live: $t is not on PATH"; exit 1; }; done
ZYGO_ARG=$(python3 -I -c 'import os, sys; print(os.path.realpath(sys.argv[1]))' "$2")
unset TMUX TMUX_PANE
. "$(dirname "$0")/lib.sh"
. "$PREMISES_DIR/live.sh"
live_traps
ZYGO_BIN=$ZYGO_ARG
TERM=xterm-256color
FX="$REPO_DIR/fixtures/claude-code/live/pa9"

SOCK="zygo-pa9-$$"
tmux() { command tmux -u -L "$SOCK" -f /dev/null "$@"; }
USER_SETTINGS="$HOME/.claude/settings.json"
SAVED=""
SAVED_STATE=""
LOGIN_REPO=""
CC_STARTED=""
pa9_clean_cc() {
  [ -n "$CC_STARTED" ] && [ -n "$LOGIN_REPO" ] || return 0
  CC_STARTED=""
  python3 -I - "$HOME/.claude/projects" "$HOME/.claude.json" "$LOGIN_REPO" <<'PY' || echo "live: could not clean up the run's Claude Code files (a transcript folder, an entry in ~/.claude.json)" >&2
import json, os, re, shutil, sys
projects, cj = sys.argv[1:3]
paths = {f(r) for r in sys.argv[3:] for f in (os.path.realpath, os.path.abspath)}
names = {re.sub(r"[^A-Za-z0-9]", "-", p) for p in paths}
for name in sorted(names):
    d = os.path.join(projects, name)
    if os.path.isdir(d) and not os.path.islink(d):
        shutil.rmtree(d)
        print("live: removed the transcript folder " + name)
for attempt in range(5):
    try:
        raw = open(cj, "rb").read()
        data = json.loads(raw)
    except (OSError, ValueError):
        break
    entries = data.get("projects") if isinstance(data, dict) else None
    hit = [p for p in paths if isinstance(entries, dict) and p in entries]
    if not hit:
        break
    for p in hit:
        del entries[p]
    tmp = "%s.live-%d" % (cj, os.getpid())
    with open(tmp, "w") as f:
        json.dump(data, f, indent=2, ensure_ascii=False)
        f.write("\n")
    os.chmod(tmp, os.stat(cj).st_mode & 0o7777)
    try:
        again = open(cj, "rb").read()
    except OSError:
        again = None
    if again == raw:
        os.replace(tmp, cj)
        print("live: removed the projects entry of " + ", ".join(sorted(hit)))
        break
    os.unlink(tmp)
else:
    sys.exit(1)
PY
}
# The real settings file is set back from its saved bytes when the session left it different (a launcher that
# failed to restore, or an exit before the end of the login half).
pa9_put_back() {
  [ -n "$SAVED" ] || return 0
  if [ "$SAVED_STATE" = absent ]; then
    [ ! -e "$USER_SETTINGS" ] || echo "live: $USER_SETTINGS did not exist before the run and exists now; left as it is" >&2
  elif ! cmp -s "$SAVED" "$USER_SETTINGS"; then
    cp -p "$SAVED" "$USER_SETTINGS.pa9-tmp" && mv "$USER_SETTINGS.pa9-tmp" "$USER_SETTINGS" && echo "live: set back $USER_SETTINGS from its saved bytes"
  fi
}
pa9_end() {
  trap - EXIT INT TERM HUP PIPE
  command tmux -L "$SOCK" kill-server 2>/dev/null || true
  rm -f "${TMUX_TMPDIR:-/tmp}/tmux-$(id -u)/$SOCK" 2>/dev/null || true
  pa9_put_back
  pa9_clean_cc
  live_end "$1"
}
trap 'pa9_end $?' EXIT
trap 'pa9_end 129' HUP
trap 'pa9_end 130' INT
trap 'pa9_end 141' PIPE
trap 'pa9_end 143' TERM

v=$("$CLAUDE_BIN" --version 2>/dev/null || true)
LIVE_VER=$(agent_ver "$v")
agent_ok "$LIVE_VER" "$PIN_CC" || {
  echo "live: claude is $(agent_show "$v"); the minimum is $PIN_CC (docs/premises.md); put a version at or above it first on PATH"; exit 1; }
case "$HOME$TOOL_PATH$N2_SCRATCH$ZYGO_BIN" in
  *[[:space:]\']*) echo "live: a path (HOME, PATH, the scratch dir or the zygo path) holds a blank or a quote"; exit 1 ;;
esac

live_run pa9
Q=$RUN
PTR=$(printf '\342\235\257')   # U+276F, the pointer of a Claude Code menu
TRUST_YES="Yes, I trust"
pane() { tmux capture-pane -p -t "=$1:" 2>/dev/null || true; }
# trust <session>: one key step on the folder trust question.
trust() {
  l=$(pane "$1" | grep -F "$TRUST_YES" | tail -n 1)
  case $l in
    "") ;;
    *"$PTR"*) tmux send-keys -t "=$1:" Enter || true; sleep 1 ;;
    *) tmux send-keys -t "=$1:" Up || true; sleep 1 ;;
  esac
}
# up <session>: the banner shows within 90 s, the trust question answered on the way; 1 otherwise.
up() {
  i=0
  until pane "$1" | grep -qF "Claude Code v"; do
    case "$(pane "$1")" in
      *"$TRUST_YES"*) trust "$1" ;;
      # The plugin approval question of the launch (the run's own zygo data folder, so no approval of the operator's).
      *) case "$(pane "$1" | grep -v '^[[:space:]]*$' | tail -n 1)" in *"[y/N]") tmux send-keys -t "=$1:" y Enter || true; sleep 1 ;; esac ;;
    esac
    i=$((i + 1)); [ "$i" -lt 180 ] || return 1
    sleep 0.5
  done
  sleep 5   # the prompt is ready a moment after the banner
}
# model_of <file>: the `model` value as JSON text, `absent` (no key) or `nofile`.
model_of() {
  [ -e "$1" ] || { echo nofile; return; }
  jq -c 'if type == "object" then (if has("model") then .model else "absent-key" end) else "not-object" end' "$1" 2>/dev/null | sed 's/^"absent-key"$/absent/'
}
# others_of <file>: every key but `model`, as sorted compact JSON.
others_of() { jq -cS 'if type == "object" then del(.model) else . end' "$1" 2>/dev/null || echo unreadable; }
# half <name> <session> <settings file> <start command>: runs one session and writes $Q/<name>.json.
half() {
  n=$1 s=$2 f=$3; shift 3
  before=$(model_of "$f"); ob=$(others_of "$f")
  echo "cd '$HALF_DIR' && $*; sleep 2" >"$Q/tmux-$s.sh"
  tmux new-session -d -s "$s" -x 200 -y 50 -c "$HALF_DIR" "/bin/sh $Q/tmux-$s.sh"
  during=none during_lead=none
  if up "$s"; then
    pane "$s" >"$Q/$n-start.txt"
    tmux send-keys -t "=$s:" -l "/model lead"; sleep 1; tmux send-keys -t "=$s:" Enter; sleep 5
    during_lead=$(model_of "$f")
    tmux send-keys -t "=$s:" -l "/model code"; sleep 1; tmux send-keys -t "=$s:" Enter
    j=0
    until [ "$(model_of "$f")" = '"code"' ]; do j=$((j + 1)); [ $j -lt 40 ] || break; sleep 0.5; done
    during=$(model_of "$f")
    pane "$s" >"$Q/$n-model.txt"
    tmux send-keys -t "=$s:" -l "/exit"; sleep 1; tmux send-keys -t "=$s:" Enter
    j=0
    while tmux has-session -t "=$s" 2>/dev/null; do j=$((j + 1)); [ $j -lt 80 ] || break; sleep 0.5; done
  else
    pane "$s" >"$Q/$n-nobanner.txt"
  fi
  tmux kill-session -t "=$s" 2>/dev/null || true
  after=$(model_of "$f"); oa=$(others_of "$f")
  python3 -I - "$Q/$n.json" "$before" "$during_lead" "$during" "$after" "$([ "$ob" = "$oa" ] && echo true || echo false)" <<'PY'
import json, sys
out, before, during_lead, during, after, same = sys.argv[1:7]
json.dump({"model_before": before, "model_during_lead": during_lead, "model_during": during, "model_after": after,
           "other_keys_same": same == "true", "restored": before == after and during == '"code"'},
          open(out, "w"), indent=2)
open(out, "a").write("\n")
PY
}

# ---- key mode: temporary HOME, the mock upstream ----
start_mock
mock_config "$Q/zygo.toml"
H_SET="$H/.claude/settings.json"
printf '%s\n' '{' '  "theme": "dark",' '  "model": "fable",' '  "n": 1' '}' >"$H_SET"
chmod 640 "$H_SET"
tmux_own pa9k
HALF_DIR=$R
half key pa9k "$H_SET" "env -i PATH='$TOOL_PATH' TERM='$TERM' HOME='$H' CLAUDE_CONFIG_DIR='$H/.claude' XDG_CONFIG_HOME='$H/.config' XDG_DATA_HOME='$H/.local/share' XDG_CACHE_HOME='$H/.cache' XDG_STATE_HOME='$H/.local/state' DISABLE_AUTOUPDATER=1 ZYGO_NO_UPDATE_CHECK=1 ZYGO_CONFIG='$Q/zygo.toml' ZYGO_LIVE_MOCK_KEY='$DUMMY_KEY' '$ZYGO_BIN' claude"
stop_mock

# ---- login mode: the real HOME and the stored login ----
LOGIN_REPO="$Q/login-repo"
mkdir -p "$LOGIN_REPO"
GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -C "$LOGIN_REPO" init -q
GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git -C "$LOGIN_REPO" -c user.name=t -c user.email=t@t commit -q --allow-empty -m init
cat >"$Q/login.toml" <<'TOML'
[role.lead]
model = "claude-opus-5-5@claude"
[role.design]
model = "claude-fable-5-2@claude"
[role.plan]
model = "claude-opus-5-5@claude"
[role.triage]
model = "claude-opus-5-5@claude"
[role.review]
model = "claude-opus-5-5@claude"
[role.code]
model = "claude-sonnet-5-5@claude"
[role.read]
model = "claude-haiku-5-5@claude"
TOML
SAVED="$Q/user-settings.saved"
if [ -e "$USER_SETTINGS" ]; then cp -p "$USER_SETTINGS" "$SAVED"; SAVED_STATE=present; else : >"$SAVED"; SAVED_STATE=absent; fi
tmux_own pa9l
HALF_DIR=$LOGIN_REPO
CC_STARTED=1
mkdir -p "$Q/xdg/config" "$Q/xdg/data" "$Q/xdg/cache" "$Q/xdg/state"
half login pa9l "$USER_SETTINGS" "env -i HOME='$HOME' XDG_CONFIG_HOME='$Q/xdg/config' XDG_DATA_HOME='$Q/xdg/data' XDG_CACHE_HOME='$Q/xdg/cache' XDG_STATE_HOME='$Q/xdg/state' PATH='$TOOL_PATH' TERM='$TERM' LANG=C.UTF-8 DISABLE_AUTOUPDATER=1 ZYGO_NO_UPDATE_CHECK=1 ZYGO_CONFIG='$Q/login.toml' '$ZYGO_BIN' claude"

# ---- the record ----
mkdir -p "$Q/out"
python3 -I - "$Q/key.json" "$Q/login.json" "$Q/out/result.json" "$LIVE_VER" "$(date +%Y-%m-%d)" <<'PY'
import json, sys
key, login, out, ver, date = sys.argv[1:6]
rec = {"premise": "PA9", "claude_code_version": ver, "date": date,
       "key": json.load(open(key)), "login": json.load(open(login))}
ok = all(rec[h]["restored"] and rec[h]["other_keys_same"] for h in ("key", "login"))
rec["result"] = "pass" if ok else "fail"
json.dump(rec, open(out, "w"), indent=2)
open(out, "a").write("\n")
PY
cat "$Q/out/result.json"
mkdir -p "$FX"
cp "$Q/out/result.json" "$FX/"
result PA9 "$(jq -r .result "$FX/result.json")" "model: key $(jq -c '[.key.model_before,.key.model_during,.key.model_after]' "$FX/result.json"), login $(jq -c '[.login.model_before,.login.model_during,.login.model_after]' "$FX/result.json")"
live_done "$FX"
