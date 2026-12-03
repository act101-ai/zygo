#!/bin/sh
# PP1 (Claude Code, plugin sources design PS§11): a plugin style in a `--plugin-dir` folder loads under
# `<plugin>:<style>`, and `outputStyle` of a `--settings` file puts the style body in the system prompt.
# Usage: PP1_CLAUDE=<path to a claude program of the pinned minimum> sh scripts/premises/run-PP1.sh
#   PP1_CLAUDE is required: a program whose `--version` starts with the pinned minimum (`min_version`
#   of crates/zygo-core/src/client/claude_code.rs). The `claude` first on PATH is run too when its
#   version differs (the "later version" branch of the node contract).
#   One plugin folder `plugins/pp1-plugin/` with one style file `output-styles/pp1-style.md`, whose body
#   is the tracer text `PP1-STYLE-TRACER`; `--plugin-dir` names the folder `plugins` (as the zygo session
#   does). Three arms for each program, each one print-mode turn on the mock upstream:
#   `named` (`outputStyle` = `pp1-plugin:pp1-style`), `bare` (`outputStyle` = `pp1-style`), `control`
#   (no key). The tracer is looked for in the system prompt of the raw request, before the scrub:
#   `body.system` and each message of role `system` (Claude Code 2.1.332 puts the output style there).
#   Writes fixtures/claude-code/pp1/summary.txt (version, arm, tracer_in_system, style names in the
#   request) and fixtures/claude-code/pp1/<version>-<arm>.json (the scrubbed request). Not in
#   run-all.sh: run it by hand.
# What this run does to the machine: the script starts itself again in an unprivileged user and network
# namespace with only the loopback interface up (`unshare -rn`), so no request can leave the machine.
# A temporary HOME and config folder in the scratch folder, the dummy key and the mock upstream of
# lib.sh on 127.0.0.1 inside that namespace: no login is read, nothing under the real HOME is written,
# no tmux is used (print mode). A machine that cannot make the namespace gives `not run: <reason>`
# (exit 2) and runs nothing.
#   `sh scripts/premises/run-PP1.sh --reduce <in.json> <out.json>` runs only the fixture reduction below
#   on one scrubbed request (no agent, no mock).
# The fixture keeps no prompt text: each text block of the request is `[omitted]`, except the
# `# Output Style:` section of a block that holds the tracer; the tools keep their names only.
# Claude Code reads each CLAUDE.md of the parent folders of its working folder: the scratch folder
# (N2_SCRATCH when set, else TMPDIR) must not be the real HOME or under it, so the script refuses it.
set -eu
_pp1_self=$(cd "$(dirname "$0")" && pwd)/run-PP1.sh
# pp1_reduce <in> <out>: the fixture form of one scrubbed request (see above).
pp1_reduce() {
  python3 -I - "$1" >"$2" <<'PY'
import json, re, sys
d = json.load(open(sys.argv[1]))
b = d.get("body")
def text(t):
    m = re.search(r"# Output Style:[^\n]*\n(?:[^\n]*PP1-STYLE-TRACER[^\n]*\n?)", t)
    return m.group(0) if m else "[omitted]"
if isinstance(b, dict):
    for m in b.get("messages") or []:
        c = m.get("content")
        if isinstance(c, str):
            m["content"] = text(c)
        elif isinstance(c, list):
            for blk in c:
                if isinstance(blk, dict) and isinstance(blk.get("text"), str):
                    blk["text"] = text(blk["text"])
    if isinstance(b.get("system"), list):
        for blk in b["system"]:
            if isinstance(blk, dict) and isinstance(blk.get("text"), str):
                blk["text"] = text(blk["text"])
    elif isinstance(b.get("system"), str):
        b["system"] = text(b["system"])
    if isinstance(b.get("tools"), list):
        b["tools"] = [t.get("name") for t in b["tools"] if isinstance(t, dict)]
json.dump(d, sys.stdout, indent=1)
print()
PY
}
if [ "${1:-}" = "--reduce" ]; then
  pp1_reduce "$2" "$3"
  exit 0
fi
if [ "${1:-}" != "--inner" ]; then
  # The scratch folder that lib.sh uses: N2_SCRATCH when set, else a new folder in TMPDIR. Both it and HOME
  # are compared as physical paths (symbolic links resolved), and HOME also as written, with no trailing `/`.
  pp1_phys() {
    if [ -d "$1" ]; then (cd -P "$1" && pwd -P); else realpath -m "$1" 2>/dev/null || printf '%s\n' "$1"; fi
  }
  _pp1_scratch=$(pp1_phys "${N2_SCRATCH:-${TMPDIR:-/tmp}}")
  _pp1_home=${HOME:-/nonexistent}
  _pp1_home=${_pp1_home%/}
  _pp1_phome=$(pp1_phys "${_pp1_home:-/}")
  _pp1_phome=${_pp1_phome%/}
  case "$_pp1_scratch/" in "$_pp1_home"/* | "$_pp1_phome"/*)
    echo "PP1: the scratch folder $_pp1_scratch is HOME or under HOME; Claude Code would read the CLAUDE.md files of its parent folders (set TMPDIR, or N2_SCRATCH, to a folder outside HOME)"; exit 1 ;;
  esac
  [ "$(uname -s)" = Linux ] || { echo "PP1: not run: no Linux user and network namespace on $(uname -s)"; exit 2; }
  command -v unshare >/dev/null 2>&1 || { echo "PP1: not run: no unshare program"; exit 2; }
  command -v ip >/dev/null 2>&1 || { echo "PP1: not run: no ip program"; exit 2; }
  unshare -rn true 2>/dev/null || { echo "PP1: not run: the user and network namespace cannot be made"; exit 2; }
  exec unshare -rn sh -c 'ip link set lo up && exec sh "$0" --inner' "$_pp1_self"
fi
N2_AGENTS=claude
. "$(dirname "$0")/lib.sh"
OUT="$REPO_DIR/fixtures/claude-code/pp1"
PP1_PIN=$(sed -n 's/^ *min_version: "\([0-9.]*\)",.*/\1/p' "$REPO_DIR/crates/zygo-core/src/client/claude_code.rs")
case "$PP1_PIN" in '' | *[!0-9.]*) echo "PP1: no pinned minimum in claude_code.rs"; exit 1 ;; esac
[ -n "${PP1_CLAUDE:-}" ] && [ -x "$PP1_CLAUDE" ] || { echo "PP1: not run: no Claude Code $PP1_PIN program (set PP1_CLAUDE)"; exit 2; }
EXTRA_ENV="DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1"
new_run PP1-version
# pp1_version <program>: the dotted version of `--version`, in the isolated environment.
pp1_version() {
  env -i PATH="$TOOL_PATH" HOME="$H" CLAUDE_CONFIG_DIR="$H/.claude" XDG_CONFIG_HOME="$H/.config" \
    DISABLE_AUTOUPDATER=1 "$1" --version 2>/dev/null | cut -d' ' -f1
}
V1=$(pp1_version "$PP1_CLAUDE")
case "$V1" in "$PP1_PIN"*) ;; *) echo "PP1: not run: no Claude Code $PP1_PIN program (PP1_CLAUDE is '$V1')"; exit 2 ;; esac
PROGS="$PP1_CLAUDE"
V2=$(pp1_version "$CLAUDE_BIN")
[ "$V2" = "$V1" ] || [ -z "$V2" ] || PROGS="$PROGS $CLAUDE_BIN"
rm -rf "$OUT"
mkdir -p "$OUT"
printf 'PP1 summary (scripts/premises/run-PP1.sh)\nversion arm tracer_in_system style_names\n' >"$OUT/summary.txt"
for prog in $PROGS; do
  CLAUDE_BIN=$prog
  ver=$(pp1_version "$prog")
  case "$ver" in '' | *[!0-9.]*) echo "PP1: $prog --version gave no dotted version"; exit 1 ;; esac
  echo "claude --version: $ver" >>"$OUT/summary.txt"
  for arm in named bare control; do
    new_run "PP1-$ver-$arm"
    mkdir -p "$RUN/plugins/pp1-plugin/.claude-plugin" "$RUN/plugins/pp1-plugin/output-styles"
    printf '{"name":"pp1-plugin","version":"0.0.1","description":"PP1"}\n' >"$RUN/plugins/pp1-plugin/.claude-plugin/plugin.json"
    printf -- '---\nname: pp1-style\ndescription: PP1 tracer style\n---\nPP1-STYLE-TRACER: answer in one word.\n' \
      >"$RUN/plugins/pp1-plugin/output-styles/pp1-style.md"
    case "$arm" in
      named) printf '{"outputStyle":"pp1-plugin:pp1-style"}\n' >"$RUN/s-$arm.json" ;;
      bare) printf '{"outputStyle":"pp1-style"}\n' >"$RUN/s-$arm.json" ;;
      control) printf '{}\n' >"$RUN/s-$arm.json" ;;
    esac
    start_mock
    case "$MOCK_URL" in *:49374*) echo "PP1: the mock URL $MOCK_URL holds :49374; refused"; exit 1 ;; esac
    run_claude -p "tracer-pp1-$arm" --plugin-dir "$RUN/plugins" --settings "$RUN/s-$arm.json" </dev/null \
      >"$RUN/out.txt" 2>"$RUN/err.txt" || true
    stop_mock
    python3 -I - "$RUN" "$arm" "$ver" "$OUT/summary.txt" >"$RUN/main.json" <<'PY'
import json, os, re, sys
run, arm, ver, summary = sys.argv[1:5]
recs = []
for f in sorted(os.listdir(run + "/rec")):
    if not f[0].isdigit():
        continue
    r = json.load(open(os.path.join(run, "rec", f)))
    if isinstance(r.get("body"), dict) and ("tracer-pp1-" + arm) in json.dumps(r["body"].get("messages")):
        recs.append(r)
# The system prompt: body.system and each message of role system (2.1.332 puts the output style there).
tracer = any("PP1-STYLE-TRACER" in json.dumps([r["body"].get("system")] + [m for m in r["body"].get("messages") or [] if m.get("role") == "system"])
             for r in recs)
names = sorted({m for r in recs for m in re.findall(r"[A-Za-z0-9_-]*:?pp1-style", json.dumps(r["body"]))})
with open(summary, "a") as s:
    s.write("%s %s %s %s\n" % (ver, arm, "yes" if tracer else "no", ",".join(names) or "-"))
json.dump(recs[-1] if recs else {"no request": True}, sys.stdout, indent=1)
PY
    scrub "$RUN/main.json" >"$RUN/scrubbed.json"
    pp1_reduce "$RUN/scrubbed.json" "$OUT/$ver-$arm.json"
  done
done
cat "$OUT/summary.txt"
echo "PP1 done"
