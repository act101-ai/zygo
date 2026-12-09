#!/bin/sh
# Checks docs/premises.md, the premise fixtures and the spec notes (node N2); rows and agent versions are driven by data (K§6.2.5, node PC-1).
# Prints the first failing item and exits 1; exits 0 when all items pass.
# It also scans for forbidden content (N38): fixtures/, the live scripts (scripts/premises/live*.sh),
# scripts/premises/live/, docs/live-checks.md and the spec and conformance lines naming N38.
# N2_FORBIDDEN_NAMES (optional, space-separated, given at run time, never written here): words
# that must not appear as whole words (any case) in that scope or docs/premises.md, such as the
# operator's user name.
set -uf
cd "$(dirname "$0")/.." || exit 1
. scripts/premises/ver.sh   # ver_ge (node PRB-2)

P=docs/premises.md
SPEC=docs/specs/2026-11-18-zygo-design.md
IDS="P1 P2 P3 P4 P5 P6a P6b Q1 Q2 Q3 Q4 Q5 Q6 Q7"
WSPEC=docs/specs/2026-11-20-workspaces-design.md
WIDS="PW6 PW11 PW15 PW1 PW2 PW3 PW4 PW5 PW7 PW9 PW10 PW16"
WSKIP=""
MSPEC=docs/specs/2026-11-24-mail-sync-design.md
MIDS="SP1 SP2 SP3 SP4 SP5 SP6"
# Session text design T§12.1 item 4 (node SX-10): ST rows; a failed one needs its P3-15 note in this spec.
SSPEC=docs/specs/2026-11-24-session-text-design.md
SIDS="ST1 ST2 ST3 ST4"
# Plugin sources design PS§11 (node PS-3, plan R2): PP rows; no spec-note rule.
PIDS="PP1"
# Quota HUD design Q§7 (node QH-1): PQ rows; no spec-note rule. The evidence names fixtures/claude-code/hud/pq1-rate-limits.json
# (for PQ1), whose top-level "result" agrees with the row: verified gives pass, failed gives fail. Node QH-2: PQ2 names
# fixtures/codex-login/pq2-rate-limits.json, whose "result" is `facts recorded` (row result `facts recorded`) or `fail`
# (row result failed); only a PQ row may have the result `facts recorded`, besides PA and PH rows.
QIDS="PQ1 PQ2"
# Auth providers design A§7 (nodes AP-1, AP-2, D4): PA rows; no spec-note rule. A PA row may also have the
# result "facts recorded" (node AP-2: PA1 and PA2 record facts; their pass runs in node AP-17).
AIDS="PA5 PA8 PA9 PA1 PA2 PA3"
# Plugin host design PH§8 (nodes PH-19, PH-25; D26): its premises PP1 to PP5 as the PH rows PH1 to PH5; no spec-note
# rule. A PH row may also have the result "open" (a platform or a machine of the premise was not run: the operator
# decides) or "facts recorded" (no pass bound: PH2). Its evidence names fixtures/plugin-host/<id in lower case>/result.json, whose top-level "result"
# agrees with the row: verified and open give pass, failed gives fail, facts recorded gives recorded.
HIDS="PH1 PH2 PH3 PH4 PH5"

fail() { printf '%s\n' "check-premises: $*"; exit 1; }

# Text tools (TF-5 round 3). Every grep, sed, tr, awk, cut, sort and wc reads bytes, not characters:
# LC_ALL=C is exported here, so a byte that is not UTF-8 cannot stop one (BSD tr and sed stop on one
# in a UTF-8 locale, and the line they drop is lost: macOS CI run 46133671018). Each runs through
# tool(), which writes a failure (grep: exit 2 or more; every other tool: any exit but 0) to $W/fail
# and the tool's error lines to $W/err.<tool>. tool_check fails the check on the first failure; it
# runs after each scan and before the ok line, so a tool that fails never lets the check pass. RULE
# names the scan in the message. The caller's LC_ALL is kept (U_LC_SET, U_LC_ALL) for the name grep of
# name_scan that folds case outside ASCII (F4).
U_LC_SET=${LC_ALL+1} U_LC_ALL=${LC_ALL-}
LC_ALL=C
export LC_ALL
W=$(command mktemp -d "${TMPDIR:-/tmp}/check-premises.XXXXXX") || fail "no scratch dir"
trap 'command rm -rf "$W"' EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
RULE=setup
tool() { # <tool> <argument>...
  _tl_t=$1
  shift
  command "$_tl_t" "$@" 2>>"$W/err.$_tl_t"
  _tl_s=$?
  case $_tl_t:$_tl_s in *:0 | grep:1) return "$_tl_s" ;; esac
  printf '%s|%s|%s\n' "$_tl_t" "$_tl_s" "$RULE" >>"$W/fail"
  return "$_tl_s"
}
grep() { tool grep "$@"; }
sed() { tool sed "$@"; }
tr() { tool tr "$@"; }
awk() { tool awk "$@"; }
cut() { tool cut "$@"; }
sort() { tool sort "$@"; }
wc() { tool wc "$@"; }
tool_check() {
  [ -s "$W/fail" ] || return 0
  _tc_l=$(command sed -n 1p "$W/fail")
  _tc_t=${_tc_l%%|*} _tc_l=${_tc_l#*|}
  fail "$_tc_t error (${_tc_l#*|}, exit ${_tc_l%%|*}): $(command sed -n 1p "$W/err.$_tc_t" 2>/dev/null | command cut -c1-160)"
}

# A dated note of a failed P, Q, ST or PW row (node FX-32, review F1-F3, F5): NDATE is a real date shape (spec
# §19 and §19a: Note YYYY-MM-DD); NTEXT is the note text up to its own closing ")*". The text may hold ")", and
# anything inside a `code span`; outside a code span it holds no "*" (no start of another note, no italic span)
# and no ")*", so an unclosed note is not closed by a later ")*" on its line.
NDATE='[0-9]{4}-(0[1-9]|1[0-2])-(0[1-9]|[12][0-9]|3[01])'
NTEXT='([^)*`]|`[^`]*`|\)+[^)*`]|\)+`[^`]*`)*\)+\*'

# nontrivial <path>: a regular file (not a symlink) of more than 2 bytes that is not {} or [] (the rule
# of K§6.3.7, docs/specs/2026-11-25-client-model-design.md, "fixture:<path>"; a file of only NULs or
# only blanks passes, as it did before TF-3). NUL bytes are deleted with the blanks, as the shell did
# in the command substitution before TF-3, so no shell sees a NUL there (bash >=4.4 warns on stderr).
# NT_TEXT (set below, after $W/rf): the paths, one on each line, of files that hold three bytes in
# sequence from "!" to "~" (printable ASCII, no blank). Such a file has more than 2 bytes and is not
# {} or [], so it passes with no process of its own; one grep run finds them all (two processes for
# each evidence path were a large part of the run time). A path that is not in NT_TEXT gets the two
# tests of the rule. No file changes during a run.
NL='
'
NT_TEXT=""
nontrivial() {
  [ -f "$1" ] && [ ! -L "$1" ] || return 1
  case $NL$NT_TEXT$NL in *"$NL$1$NL"*) return 0 ;; esac
  [ "$(wc -c <"$1" | tr -d ' ')" -gt 2 ] || return 1
  case "$(tr -d ' \t\r\n\000' <"$1")" in '{}'|'[]') return 1 ;; esac
  return 0
}

REAL=$(pwd -P)
# in_repo <path>: true when the directory of the repository-relative <path> resolves to the same path
# under the repository's real root (no component is a symlink, '.' or empty, and the directory is
# readable), or does not exist (nontrivial then
# reports the path). For a relative path with a "/", no "//" and no "/" at its end, the directory is
# the path without its last "/" and the text after it, which is what dirname prints; dirname runs for
# any other path. IR_OK: the directories (with no white space) that passed, which are not resolved again.
IR_OK=""
in_repo() {
  case $1 in
    *//* | */) edir=$(dirname "$1") ;;
    [!/]*/*) edir=${1%/*} ;;
    *) edir=$(dirname "$1") ;;
  esac
  case " $IR_OK " in *" $edir "*) return 0 ;; esac
  [ -d "$edir" ] || return 0
  # cd -P in this shell (no process for each directory): PWD is then the physical path; cd "$REAL" goes back.
  cd -P "$REAL/$edir" 2>/dev/null || return 1
  _ir=$PWD
  cd "$REAL" || fail "cannot go back to $REAL"
  [ "$_ir" = "$REAL/$edir" ] || return 1
  case $edir in *[[:space:]]*) ;; *) IR_OK="$IR_OK $edir" ;; esac
  return 0
}

[ -s "$P" ] || fail "$P is missing or empty"
! grep -q "$(printf '\r')" "$P" || fail "$P has CRLF line endings"
[ -s "$SPEC" ] || fail "$SPEC is missing"
[ -s "$MSPEC" ] || fail "$MSPEC is missing"   # node MS-25 Produces: SP rows are checked against it
grep -q '^## ' "$P" || fail "$P has no '## ' line (the header lines end at the first one)"

# HDR: one "name<TAB>value<TAB>line" line per "<Name>: <value>" header line before the first "## ",
# the value trimmed of blanks and tabs at its ends. Lines in a fenced code block (``` or ~~~, up to
# three blanks before it) or an HTML comment (<!-- to -->) are skipped. A value that still holds a
# tab fails (it would split the record). A row's agent needs a value that is a bare dotted version.
# Here and in every command substitution below whose value feeds a decision, the command reads the
# file itself and tr -d deletes each NUL from its output: the shell did the same in the substitution
# before TF-3, so a NUL changes no result (a blank in its place would: "<NUL>```" would be a fence),
# and no shell sees a NUL there (bash >=4.4 warns on stderr). No tr writes into a reader that stops
# early (awk exit), so with SIGPIPE ignored no tr gets EPIPE (TF-3 round 2). The value of a header
# line that holds a tab gives HDR as that line's number alone; a header name never starts with a digit.
HDR=$(awk '
  { s = $0; sub(/^ ? ? ?/, "", s); f3 = substr(s, 1, 3) }
  fence != "" { if (f3 == fence) fence = ""; next }
  cmt { if (index($0, "-->")) cmt = 0; next }
  f3 == "```" || f3 == "~~~" { fence = f3; next }
  index($0, "<!--") { if (!index(substr($0, index($0, "<!--") + 4), "-->")) cmt = 1; next }
  /^## / { exit }
  /^[A-Za-z][A-Za-z0-9 ._-]*[A-Za-z0-9]:/ {
    i = index($0, ":"); v = substr($0, i + 1); gsub(/^[ \t]+|[ \t]+$/, "", v)
    if (index(v, "\t")) { bad = NR; exit }
    out = out substr($0, 1, i - 1) "\t" v "\t" NR "\n"
  }
  END { if (bad) { print bad; exit } printf "%s", out }' "$P" | tr -d '\000')
case $HDR in [0-9]*) fail "$P:$HDR: the value of a header line holds a tab" ;; esac
# A name given again must have the same value as its first header line. Here and in every awk or
# grep below that reads a pipe, the reader reads to the end and keeps the first match (no exit, no
# grep -q), so with SIGPIPE ignored the writer gets no EPIPE (TF-3 round 3).
dup=$(printf '%s\n' "$HDR" | awk -F'\t' 'd == "" && $1 in v && v[$1] != $2 { d = $3 "\t" $1 ": " $2 "\t" $1 ": " v[$1] } !($1 in v) { v[$1] = $2 } END { if (d != "") print d }')
TAB=$(printf '\t')
SOH=$(printf '\001')
if [ -n "$dup" ]; then
  IFS=$TAB read -r ln h1 h0 <<EOF_DUP
$dup
EOF_DUP
  fail "$P:$ln: header '$h1' differs from the first header line '$h0'"
fi

# version_of <name>: sets want to the header value for that name (the first line wins), or to nothing.
# VER_SEEN keeps each answer as "<name><SOH><value><newline>" after a newline, so awk runs one time
# for a name. A name comes from a row with no SOH and no newline, so the key "<newline><name><SOH>"
# finds only the entry of that name; an answer that holds a SOH or a newline is not kept.
VER_SEEN=$NL
version_of() {
  case $VER_SEEN in *"$NL$1$SOH"*)
    want=${VER_SEEN#*"$NL$1$SOH"}
    want=${want%%"$NL"*}
    return 0 ;;
  esac
  want=$(printf '%s\n' "$HDR" | N="$1" awk -F'\t' '!f && $1 == ENVIRON["N"] { v = $2; f = 1 } END { if (f) print v }')
  case $1$want in *"$SOH"* | *"$NL"*) ;; *) VER_SEEN="$VER_SEEN$1$SOH$want$NL" ;; esac
}

# TROWS: "line<TAB>id<TAB>r|o" for every table line of the file (it starts with zero to three
# blanks and "|"; a line with four or more leading blanks or a leading tab is not a table line, as
# Markdown renders it as code), the first cell trimmed at its ends, in file order; r marks a row of
# the Results table (its header row starts "| Id | Item |"; it ends at the first line that is not a
# table line), o any other table line. The Results header and separator rows are left out.
TROWS=$(awk -F'|' '
  !t && /^\| Id \| Item \|/ { t = 1; next }
  t == 1 { t = 2; if ($0 ~ /^ ? ? ?\|[-:| \t]*$/) next }
  t == 2 && $0 !~ /^ ? ? ?\|/ { t = 3 }
  /^ ? ? ?\|/ { id = $2; gsub(/^[ \t]+|[ \t]+$/, "", id); print NR "\t" id "\t" (t == 2 ? "r" : "o") }
' "$P" | tr -d '\000')
# The file has one Results table: a second header row "| Id | Item |" fails.
res2=$(awk '/^\| Id \| Item \|/ { if (n++) { print NR; exit } }' "$P")
[ -z "$res2" ] || fail "$P:$res2: a second Results table header row '| Id | Item |'"
# ROWS: "line<TAB>id" for every row of the Results table.
ROWS=$(printf '%s\n' "$TROWS" | awk -F'\t' '$3 == "r" { print $1 "\t" $2 }')
[ -n "$ROWS" ] || fail "$P has no Results table (a header row '| Id | Item |' and its rows)"
# One awk run finds the first row whose id is not of that form (a process for each row was a large part of
# the run time); it reads to the end, as every reader of a pipe here does.
bad=$(printf '%s\n' "$ROWS" | awk -F'\t' '!b && $2 !~ /^[A-Za-z0-9][A-Za-z0-9-]*$/ { b = 1; print $1 "\t" substr($0, length($1) + 2) }')
if [ -n "$bad" ]; then
  IFS=$TAB read -r ln id <<EOF_ROWS
$bad
EOF_ROWS
  fail "$P:$ln: row id '$id' is empty or not of the form [A-Za-z0-9][A-Za-z0-9-]*"
fi
IDLIST=$(printf '%s\n' "$TROWS" | cut -f2)
# $W/ids: IDLIST as a file. The number of rows of an id is how many table lines of the whole file have
# that id as their first cell (the lines of $W/ids that are exactly the id); awk counts them for all
# the ids in one run (below, and in the run that makes $W/rf).
printf '%s\n' "$IDLIST" >"$W/ids" || fail "no scratch file"
CHECKED=""

# trim <text>: sets _t to the text without the blanks and tabs at its ends.
trim() {
  _t=${1#"${1%%[! $TAB]*}"}
  _t=${_t%"${_t##*[! $TAB]}"}
}
# plus_n <text>: sets _n to the number of values that " + " joins in the text (text that is not
# empty): 1 and the number of " + ", found from the left, each after the end of the one before it.
plus_n() {
  _n=1 _pn_r=$1
  while :; do
    case $_pn_r in *' + '*) _n=$((_n + 1)) _pn_r=${_pn_r#*' + '} ;; *) return 0 ;; esac
  done
}
# $W/rf: the cells of every Results row, from one awk run (a process for each cell of each row was
# most of the run time). Ten lines for each row, in the order of ROWS: its line number, its id, the
# number of rows of that id, 1 when the row holds a SOH byte (else 0), its cells 4 to 7 (Agent, Version, Date, Result), each
# without the blanks and tabs at its ends, its cells 8 to the last (Evidence) joined by "|", and the
# evidence paths. An escaped "\|" is a literal "|" inside a cell, not a cell border. Each NUL of the
# file is deleted first, as in HDR and TROWS.
printf '%s\n' "$ROWS" >"$W/rows" || fail "no scratch file"
tr -d '\000' <"$P" >"$W/p"
awk -F'|' '
  function cells(a, b,   i, s) {
    s = ""; for (i = a; i <= b; i++) s = s (i > a ? "|" : "") $i
    gsub(p, "|", s); return s
  }
  function trimmed(s) { sub(/^[ \t]+/, "", s); sub(/[ \t]+$/, "", s); return s }
  BEGIN { p = "\001" }
  FNR == 1 { file++ }   # the first two files hold one line or more
  file == 1 { c[$0]++; next }
  file == 2 { i = index($0, "\t"); id[substr($0, 1, i - 1)] = substr($0, i + 1); next }
  FNR in id {
    soh = index($0, p) ? 1 : 0
    gsub(/\\[|]/, p)
    print FNR; print id[FNR]; print c[id[FNR]] + 0; print soh
    print trimmed(cells(4, 4)); print trimmed(cells(5, 5)); print trimmed(cells(6, 6)); print trimmed(cells(7, 7))
    ev = cells(8, NF - 1); print ev
    # The evidence paths: each `(fixtures|docs|scripts)/...` code span with no blank, from the left,
    # without its two backticks, joined by one blank.
    ps = ""
    while (match(ev, /`(fixtures|docs|scripts)\/[^` ]+`/)) {
      ps = ps (ps == "" ? "" : " ") substr(ev, RSTART + 1, RLENGTH - 2)
      ev = substr(ev, RSTART + RLENGTH)
    }
    print ps
  }' "$W/ids" "$W/rows" "$W/p" >"$W/rf"
# NT_TEXT (see nontrivial): grep reads each evidence path of $W/rf (line 10 of each row; the paths are
# split at the single blanks, and each is one word for grep, with IFS a newline) and the required
# files of the loop after the rows. It is a shortcut only, so it is not a tool() call: a path that
# grep cannot read or does not list gets the tests of nontrivial, which report it.
# shellcheck disable=SC2046
NT_TEXT=$(IFS=$NL
  LC_ALL=C command grep -alE -e '[!-~][!-~][!-~]' -- $(command awk '
    NR % 10 == 0 { n = split($0, a, /[ ]/); for (i = 1; i <= n; i++) if (!(a[i] in seen)) { seen[a[i]] = 1; print a[i] } }' "$W/rf" 2>/dev/null) \
    fixtures/claude-code/help.txt fixtures/opencode/help/opencode.txt \
    fixtures/claude-code/tool-output/Bash.json fixtures/claude-code/tool-output/Read.json \
    fixtures/claude-code/tool-output/Grep.json fixtures/claude-code/tool-output/Glob.json \
    fixtures/claude-code/tool-output/WebFetch.json fixtures/claude-code/settings-schema.json \
    fixtures/opencode/debug-config.json fixtures/opencode/result.json \
    fixtures/act-lite/status.json fixtures/act-lite/README.md fixtures/act-lite/languages.json /dev/null 2>/dev/null)

# Spec sections: §19 is from "## 19." to "## 19a."; §19a is from "## 19a." to "## 20.".
S19=$(awk '/^## 19\. /{f=1;next} /^## 19a\. /{f=0} f' "$SPEC" | tr -d '\000')
S19A=$(awk '/^## 19a\. /{f=1;next} /^## 20\. /{f=0} f' "$SPEC" | tr -d '\000')
S105=$(awk '/^### 10\.5 /{f=1;next} /^### 10\.6 /{f=0} f' "$SPEC" | tr -d '\000')

# Mail-sync spec S§20: from "## 20." to the next "## " heading.
S20M=$(awk '/^## 20\. /{f=1;next} /^## /{f=0} f' "$MSPEC" | tr -d '\000')
# Mail-sync change log: one entry per line ("- <date> · <sections> · <who> · <text>", continuation lines joined).
MLOG=$(awk '/^## Change log/{f=1;next} /^## /{f=0} f' "$MSPEC" | tr -d '\000' |
  awk '/^- /{if(e!="")print e; e=$0; next} /^  /{sub(/^ +/," "); e=e $0; next} END{if(e!="")print e}')

# sp_answered <id> <evidence>: 0 when the evidence names, as a whole id, a work node that has a node file
# docs/work/<phase>/nodes/<node>.md, or an S§ section that a change-log entry of the mail-sync spec lists in its
# sections field and whose text names <id> (node MS-25 Acceptance). The awk prints a line for a match and exits 0,
# as every text tool here must (tool(): any other exit is a tool failure).
sp_answered() {
  for t in $(printf '%s\n' "$2" | tr -c 'A-Za-z0-9-' '\n' | grep -E '^[A-Z]+-[0-9]+$' | sort -u); do
    [ -z "$(find docs/work -type f -path "docs/work/*/nodes/$t.md" 2>/dev/null)" ] || return 0
  done
  for s in $(printf '%s\n' "$2" | grep -oE 'S§[0-9]+[0-9a-z.]*' | sed 's/\.*$//' | sort -u); do
    hit=$(printf '%s\n' "$MLOG" | awk -F' · ' -v s="$s" -v id="$1" '
      function whole(str, tok,   i, b, c) {
        while ((i = index(str, tok)) > 0) {
          b = (i > 1) ? substr(str, i - 1, 1) : ""; c = substr(str, i + length(tok), 1)
          if (b !~ /[A-Za-z0-9]/ && c !~ /[0-9.a-z]/) return 1
          str = substr(str, i + length(tok))
        }
        return 0
      }
      whole($2, s) && $0 ~ ("(^|[^A-Za-z0-9])" id "([^0-9]|$)") { ok = 1 }
      END { if (ok) print "ok" }')
    [ -z "$hit" ] || return 0
  done
  return 1
}

# Each id of IDS, WIDS, MIDS, SIDS, PIDS, QIDS, AIDS and HIDS has exactly one row. bad: the first id that does not, a blank
# and its number of rows.
bad=$(awk -v req="$IDS $WIDS $MIDS $SIDS $PIDS $QIDS $AIDS $HIDS" '{ c[$0]++ }
  END { n = split(req, r, " "); for (i = 1; i <= n; i++) if (c[r[i]] != 1) { print r[i] " " (c[r[i]] + 0); exit } }' "$W/ids")
[ -z "$bad" ] || fail "${bad%% *}: expected exactly one row, found ${bad#* }"

# A table line outside the Results table whose first cell has the form of a premise id
# (capital letters, then a digit: P1, P6a, Q7, PW15-bash, PC1) is a Results row in the wrong place.
out=$(printf '%s\n' "$TROWS" | awk -F'\t' 'o == "" && $3 == "o" && $2 ~ /^[A-Z]+[0-9][A-Za-z0-9-]*$/ { o = $1 "\t" $2 } END { if (o != "") print o }')
if [ -n "$out" ]; then
  fail "$P:${out%%"$TAB"*}: row '${out#*"$TAB"}' is outside the Results table"
fi

# Each row is the ten lines of $W/rf (on descriptor 3; a row holds no newline, and read -r with an
# empty IFS keeps each line as it is).
while IFS= read -r ln <&3; do
  IFS= read -r id <&3 && IFS= read -r n <&3 && IFS= read -r soh <&3 && IFS= read -r agent <&3 && IFS= read -r ver <&3 &&
    IFS= read -r date <&3 && IFS= read -r result <&3 && IFS= read -r evidence <&3 && IFS= read -r paths <&3 ||
    fail "$P:$ln: the cells of the row were not read"
  [ "$n" -eq 1 ] || fail "$id: expected exactly one row, found $n"
  # The awk run above uses \001 as the placeholder of an escaped "|", so a row that holds one fails closed.
  [ "$soh" = 0 ] || fail "$P:$ln: row '$id' holds a SOH byte (\\001), the placeholder of an escaped '|'"

  # Four digits, "-", two digits, "-", two digits.
  case $date in
    [0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]) ;;
    *) fail "$id: date '$date' is not YYYY-MM-DD" ;;
  esac

  # Agent and Version may each list several values joined by " + ", in the same order.
  [ -n "$agent" ] || fail "$id: the Agent cell is empty"
  [ -n "$ver" ] || fail "$id: the Version cell is empty"
  plus_n "$agent"; na=$_n
  plus_n "$ver"; nv=$_n
  [ "$na" -eq "$nv" ] || fail "$id: $na agent(s) but $nv version(s)"
  i=1 ar=$agent vr=$ver
  while [ "$i" -le "$na" ]; do
    # a, v: value i of each cell (the text before the next " + "), without the blanks and tabs at its ends.
    trim "${ar%%' + '*}"; a=$_t
    trim "${vr%%' + '*}"; v=$_t
    ar=${ar#*' + '} vr=${vr#*' + '}
    version_of "$a"
    [ -n "$want" ] || fail "$id: agent '$a' has no header line '$a: <version>' before the first '## ' of $P"
    # A bare dotted version: digits and single dots, with a digit at each end.
    case $want in '' | .* | *. | *..* | *[!0-9.]*)
      fail "$id: header '$a: $want': header version must be a bare dotted version" ;;
    esac
    # The rule is chosen per header name (K§6.2.5): an agent version is a minimum (operator,
    # 2026-11-21); act-lite stays exact; tmux is a minimum with at most one letter after it.
    case "$a" in
      'act-lite') [ "$v" = "$want" ] || fail "$id: version '$v' differs from the header's '$want' for $a" ;;
      'tmux') ver_ge "${v%[a-z]}" "$want" || fail "$id: version '$v' is below the header's '$want' for tmux, or not a dotted number with at most one letter after it" ;;
      # The git header is the version that the build pins, a minimum (mail-sync S§18 and its change-log line
      # 2026-11-27 · S§18; node MS-25 Produces: SP rows checked against the git: header): the rule below.
      *) ver_ge "$v" "$want" || fail "$id: version '$v' is below the header's '$want' for $a, or not a dotted number" ;;
    esac
    i=$((i + 1))
  done

  case "$result" in
    verified|failed) ;;
    'facts recorded') case " $AIDS $HIDS PQ2 " in *" $id "*) ;; *) fail "$id: result '$result' is only for a PA, PH or PQ2 row" ;; esac ;;
    open) case " $HIDS " in *" $id "*) ;; *) fail "$id: result '$result' is only for a PH row" ;; esac ;;
    *) fail "$id: result '$result' is not verified or failed" ;;
  esac

  # paths: the evidence paths of the row, joined by one blank (a path holds no blank).
  [ -n "$paths" ] || fail "$id: evidence names no path"
  allpaths=$paths
  while [ -n "$paths" ]; do
    f=${paths%% *}
    case $paths in *' '*) paths=${paths#* } ;; *) paths="" ;; esac
    case "$f" in /* | .. | ../* | */.. | */../*) fail "$id: evidence path $f is absolute or holds a '..' component" ;; esac
    in_repo "$f" || fail "$id: evidence path $f is not a plain path inside the repository (a symlink, \`.\`/\`//\` part, or unreadable directory)"
    nontrivial "$f" || fail "$id: evidence path $f is missing, not a regular file, or trivial"
  done

  # Node PH-19 (D26): a PH row names its record, and the record's result agrees with the row.
  case " $HIDS " in *" $id "*)
    rec=fixtures/plugin-host/$(printf '%s' "$id" | tr 'A-Z' 'a-z')/result.json
    case " $allpaths " in *" $rec "*) ;; *) fail "$id: the evidence does not name $rec" ;; esac
    case $result in verified | open) want=pass ;; failed) want=fail ;; *) want=recorded ;; esac
    got=$(sed -n 's/^  "result": *"\([^"]*\)".*$/\1/p' "$rec" | sed -n 1p)
    [ "$got" = "$want" ] || fail "$id: $rec gives result '$got', not '$want' (the row says $result)" ;;
  esac

  # Node QH-1 (quota HUD design Q§7): a PQ row names its record, and the record's result agrees with the row.
  case " $QIDS " in *" $id "*)
    case "$id" in PQ2) rec=fixtures/codex-login/pq2-rate-limits.json ;; *) rec=fixtures/claude-code/hud/pq1-rate-limits.json ;; esac
    case " $allpaths " in *" $rec "*) ;; *) fail "$id: the evidence does not name $rec" ;; esac
    case $result in verified) want=pass ;; 'facts recorded') want='facts recorded' ;; *) want=fail ;; esac
    got=$(sed -n 's/^  "result": *"\([^"]*\)".*$/\1/p' "$rec" | sed -n 1p)
    [ "$got" = "$want" ] || fail "$id: $rec gives result '$got', not '$want' (the row says $result)" ;;
  esac

  # Node MS-25 Produces: SP1-SP6 are checked against the mail-sync spec (its S§20 items).
  case "$id" in SP*)
    case $NL$S20M in *"$NL- **$id** "*) ;; *) fail "$id: the mail-sync spec S§20 has no item **$id**" ;; esac ;;
  esac
  if [ "$result" = failed ]; then
    case "$id" in
      # Node MS-25 Acceptance: "a failed SP row names the spec change or work node that answers it".
      SP*) sp_answered "$id" "$evidence" ||
        fail "$id: failed, but the evidence names no work node (docs/work/<phase>/nodes/<id>.md) and no spec change (an S§ section whose mail-sync change-log line names $id)" ;;
      # Session text design T§12.1 items 3 and 4 (node SX-10 Acceptance, review F5): the dated P3-15 note in T§12.1
      # of $SSPEC (from "### 12.1 " to "### 12.2 "), with a real date shape; its text may hold ")" (NTEXT, node FX-32).
      # A missing $SSPEC gives no note (command awk: its error is not a tool failure).
      ST*) [ "$( (command awk '/^### 12\.1 /{f=1;next} /^### 12\.2 /{f=0} f' "$SSPEC" 2>/dev/null || true) | tr -d '\000' |
        grep -Ec "\*\(Note $NDATE, P3-15, $id: $NTEXT")" -gt 0 ] ||
        fail "$id: failed, but the session-text spec has no dated note *(Note YYYY-MM-DD, P3-15, $id: …)*" ;;
    esac
  fi
  case " $IDS " in *" $id "*)
  if [ "$result" = failed ]; then
    pat="\*\(Note $NDATE, N2, $id: $NTEXT"   # node FX-32: NDATE and NTEXT above
    case "$id" in
      P*) [ "$(printf '%s\n' "$S19" | grep -Ec "$pat")" -gt 0 ] || fail "$id: failed, but spec §19 has no dated note *(Note YYYY-MM-DD, N2, $id: …)*" ;;
      Q*) [ "$(printf '%s\n' "$S19A" | grep -Ec "$pat")" -gt 0 ] || fail "$id: failed, but spec §19a has no dated note *(Note YYYY-MM-DD, N2, $id: …)*" ;;
    esac
    if [ "$id" = P6a ]; then
      [ "$(printf '%s\n' "$S105" | grep -Ec "$pat")" -gt 0 ] || fail "P6a: failed, but spec §10.5 has no dated note amending the language list"
      nontrivial fixtures/act-lite/README.md || fail "P6a: failed, but fixtures/act-lite/README.md is missing or trivial"
      nontrivial fixtures/act-lite/languages.json || fail "P6a: failed, but fixtures/act-lite/languages.json is missing or trivial"
    fi
  fi ;;
  esac
  case " $WIDS " in *" $id "*)
    if [ -s "$WSPEC" ]; then
      grep -Eq "^\| $id \|.*Result $date: $result([ .;,]|\$)" "$WSPEC" || fail "$id: the W§17 row has no 'Result $date: $result'"
      # Node FX-32 (review F5): the note is dated with the row's date, a real date shape, and its text is NTEXT.
      [ "$result" != failed ] || { printf '%s\n' "$date" | grep -Eq "^$NDATE\$" &&
        grep -Eq "\*\(Note $date, [A-Z0-9-]+, $id: $NTEXT" "$WSPEC"; } ||
        fail "$id: failed, but the workspaces spec has no dated note *(Note $date, <node>, $id: …)*"
    else
      WSKIP=1
    fi ;;
  esac
  CHECKED="${CHECKED:+$CHECKED }$id"
done 3<"$W/rf"

for f in fixtures/claude-code/help.txt fixtures/opencode/help/opencode.txt \
  fixtures/claude-code/tool-output/Bash.json fixtures/claude-code/tool-output/Read.json \
  fixtures/claude-code/tool-output/Grep.json fixtures/claude-code/tool-output/Glob.json \
  fixtures/claude-code/tool-output/WebFetch.json fixtures/claude-code/settings-schema.json \
  fixtures/opencode/debug-config.json fixtures/opencode/result.json; do
  nontrivial "$f" || fail "required file $f is missing, not a regular file, or trivial"
done
nontrivial fixtures/act-lite/status.json || nontrivial fixtures/act-lite/languages.json ||
  fail "required file fixtures/act-lite/status.json or fixtures/act-lite/languages.json is missing"

# Forbidden content (credentials, machine paths, e-mail addresses, names).
# Scope (N38): fixtures/, the live scripts (scripts/premises/live*.sh), scripts/premises/live/,
# docs/live-checks.md (each when it exists), and the lines of the spec and docs/conformance.md that
# name N38 (NOTES; scan and name_scan read them too). The live scripts' helpers (lib.sh,
# workspace_lib.sh) are not scanned here; tests/forbidden_content.rs (every tracked file) covers them. Every grep
# reads files as text (-a), so a hit in a binary file is a line with its content.
# A path in the scope that holds whitespace would be split and not scanned, and one that holds
# ':' could pass for a grep hit line of another file, so either fails.
SCOPE=fixtures
set +f   # the live*.sh glob needs globbing (set -f at the top)
for f in scripts/premises/live scripts/premises/live*.sh docs/live-checks.md; do
  case $f in *[[:space:]]*) fail "a path in the scan scope holds whitespace: '$f'" ;; esac
  [ -e "$f" ] && SCOPE="$SCOPE $f"
done
set -f
# One find looks for all three kinds of path (a name with white space, a name with ':', a symlink); it finds
# none in the usual case, and then the three checks below (each of which would run its own find) are not run.
# shellcheck disable=SC2086
if [ -n "$(find $SCOPE \( -name '*[[:space:]]*' -o -name '*:*' -o -type l \) -print 2>/dev/null | sed -n 1p)" ]; then
# shellcheck disable=SC2086
bad=$(find $SCOPE -name '*[[:space:]]*' 2>/dev/null | sed -n 1p)
[ -z "$bad" ] || fail "a path in the scan scope holds whitespace: '$bad'"
# shellcheck disable=SC2086
bad=$(find $SCOPE -name '*:*' 2>/dev/null | sed -n 1p)
[ -z "$bad" ] || fail "a path in the scan scope holds ':': $bad"
# grep -r does not follow symlinks on macOS, so a symlink in the scope is neither scanned nor evidence.
# shellcheck disable=SC2086
lnk=$(find $SCOPE -type l 2>/dev/null | sed -n 1p)
[ -z "$lnk" ] || fail "$lnk is a symlink; a symlink in the scan scope is not scanned and is not evidence"
fi
# settings-schema.json is the upstream schema kept verbatim (its source is beside it); so is the
# Codex config.schema.json (from the pinned rust-v0.172.0 tag, K§6.3.7). Their own example texts
# ("//Users/alice/…", "Bearer token") are exempt from the path and bearer rules and from the
# N2_FORBIDDEN_NAMES scan only, and only while each is still the upstream copy: a verbatim file
# that exists must be a regular file whose sha256 equals the value pinned below, and the first
# "sha256: <hex>" line of its source file (the same path with the final .json replaced by
# .source.txt) must give the same value. The pins live in this script so that a new upstream copy
# needs a reviewed change here; a fetch that rewrites the file and its source line together fails.
VERBATIM="fixtures/claude-code/settings-schema.json fixtures/codex/config.schema.json"
# pin_of <verbatim file>: its pinned sha256 (the Codex value is the one PC-2 pins in codex/base.sh).
pin_of() {
  case $1 in
    fixtures/claude-code/settings-schema.json) echo f26f028ad94a1e2a28e9dad1f80832ab196a8e080bd3a7d7a32e6428a15e0611 ;;
    fixtures/codex/config.schema.json) echo 52fb96b1ff79a51bf9ce31695a4a22d4e80f57591d91bad5747b657f4e612bac ;;
  esac
}
# SHA256: shasum -a 256, else sha256sum. sha256_of <file>: its sha256 in lower-case hex.
if command -v shasum >/dev/null 2>&1; then SHA256="shasum -a 256"
elif command -v sha256sum >/dev/null 2>&1; then SHA256=sha256sum
else fail "no sha256 tool (need shasum or sha256sum)"
fi
# shellcheck disable=SC2086
sha256_of() { $SHA256 <"$1" | awk '{ print tolower($1) }'; }
for f in $VERBATIM; do
  [ -e "$f" ] || [ -L "$f" ] || continue
  [ -f "$f" ] && [ ! -L "$f" ] || fail "verbatim file $f is not a regular file"
  src=${f%.json}.source.txt
  [ -f "$src" ] || fail "verbatim file $f has no source file $src"
  pin=$(pin_of "$f")
  want=$(sed -n 's/^sha256:[[:space:]]*\([0-9A-Fa-f]\{64\}\)[[:space:]]*$/\1/p' "$src" | sed -n 1p | tr 'A-F' 'a-f')
  got=$(sha256_of "$f")
  [ "$got" = "$pin" ] && [ "$want" = "$pin" ] ||
    fail "verbatim file $f (sha256 $got) and its source file $src (sha256 ${want:-<none>}) must both give the pinned sha256 $pin"
done
# VX: the ERE ^(<path>|<path>):<digits>: for the list (a grep -n hit line of exactly that file), dots
# escaped. It is always applied case-sensitively, so only the exact path is exempt.
VX="^($(printf '%s' "$VERBATIM" | sed 's/[.]/\\./g; s/ /|/g')):[0-9]+:"
# NOTES: the N38 lines, each NUL deleted, as the shell did before TF-3 (scan and name_scan match on
# NOTES, so a blank in place of a NUL would change a hit: "sk-<NUL>ant-" is "sk-ant-"; TF-3 round 2).
NOTES=$( (grep -anH 'N38' "$SPEC" docs/conformance.md 2>/dev/null | tr -d '\000') || true)
# The scans (scan, cx_scan and env_scan, below) each read the whole scope with grep -r, and there are
# many of them: the file reads were most of the run time. A call of one of them only queues its arguments
# and its ERE (the files $W/pat.s, $W/pat.c and $W/pat.e, one ERE on each line); run_scans, called after the last
# call, reads each scope one time and runs the queue in order. For a scope (s: SCOPE; c: fixtures/codex;
# e: fixtures/claude-code and fixtures/opencode), one grep -r with every ERE of the scope, in any case
# (a superset of what each scan matches), writes the lines that match to $W/u.<scope> as "path:line:text"
# (in the order of the scan's own grep -r) and, in a second run, the same lines as text only to $W/ut.<scope>
# (an ERE must see the text and not the prefix: ^ and a leading class are at the start of the text);
# $W/ub.<scope> is $W/u.<scope> with each NUL changed to a blank. For scope s, the N38 lines (NOTES, which a
# scan matches as whole "path:line:text" lines) follow in each file. The scan then asks its own ERE (and
# its own case rule) of $W/m.<scope> (the text lines): no match gives no hit line and no process but that
# grep; a match gives the same hit lines as the grep -r of the scan would (fast_h). When a prepass grep
# fails (grep exit 2 or more: an unreadable file), FAST is 0 and each scan reads the scope itself, so every
# error message is as it was.
FAST=0
SQ=0
q_add() { # <kind> <ERE> <arg>...
  SQ=$((SQ + 1))
  eval "Q${SQ}k=\$1 Q${SQ}_1=\$2 Q${SQ}_2=\${3-} Q${SQ}_3=\${4-} Q${SQ}_4=\${5-} Q${SQ}_5=\${6-}"
  case $1 in s) _qs=s ;; c) _qs=c ;; *) _qs=e ;; esac
  printf '%s\n' "$2" >>"$W/pat.$_qs"
}
scan() { q_add s "$@"; }
cx_scan() { q_add c "$@"; }
env_scan() { q_add e "$@"; }
# fast_h <scope> <ERE> <grep option> <exempt ERE>: writes $W/h as the pipeline of the scan does: one grep
# on $W/m.<scope> gives the line numbers of the matches (the lines go through tr, so awk never sees a NUL);
# awk takes those lines of $W/ub.<scope> and drops the lines that the exempt ERE matches (it is the VX
# prefix, or "^$" for none: the same ERE for awk and for grep -E).
fast_h() {
  : >"$W/h"
  grep -n $3 -- "$2" "$W/m.$1" >"$W/gn"
  case $? in
    0) ;;
    1) return 0 ;;
    *) FAST=0; return 1 ;;
  esac
  tr '\000' ' ' <"$W/gn" | FH_X="$4" awk -F: 'NR == FNR { w[$1]; next } FNR in w && $0 !~ ENVIRON["FH_X"]' - "$W/ub.$1" >"$W/h"
}
run_scans() {
  FAST=1
  for _rs in s c e; do
    [ -s "$W/pat.$_rs" ] || continue
    case $_rs in s) _sc=$SCOPE ;; c) _sc=fixtures/codex ;; *) _sc="fixtures/claude-code fixtures/opencode" ;; esac
    # shellcheck disable=SC2086
    command grep -rn -aiE -f "$W/pat.$_rs" -- $_sc >"$W/u.$_rs" 2>/dev/null
    _r1=$?
    # shellcheck disable=SC2086
    command grep -rh -aiE -f "$W/pat.$_rs" -- $_sc >"$W/ut.$_rs" 2>/dev/null
    _r2=$?
    if [ "$_r1" -gt 1 ] || [ "$_r2" -gt 1 ]; then FAST=0; break; fi
    command tr '\000' ' ' <"$W/u.$_rs" >"$W/ub.$_rs" || { FAST=0; break; }
    cp "$W/ut.$_rs" "$W/m.$_rs" 2>/dev/null || { FAST=0; break; }
    if [ "$_rs" = s ]; then
      printf '%s\n' "$NOTES" >>"$W/m.s" && printf '%s\n' "$NOTES" >>"$W/ub.s" || { FAST=0; break; }
    fi
  done
  _n=1
  while [ "$_n" -le "$SQ" ]; do
    eval "_k=\$Q${_n}k _1=\$Q${_n}_1 _2=\$Q${_n}_2 _3=\$Q${_n}_3 _4=\$Q${_n}_4 _5=\$Q${_n}_5"
    case $_k in
      s) scan_do "$_1" "$_2" "$_3" "$_4" "$_5" ;;
      c) cx_scan_do "$_1" "$_2" "$_3" "$_4" ;;
      *) env_scan_do "$_1" "$_2" "$_3" ;;
    esac
    _n=$((_n + 1))
  done
}
# scan <ERE> <exempt ERE> <label> [i] [<drop sed -E script>]: the first line that matches and is not
# exempt fails; i: the ERE matches any case (the exempt ERE never does). The exempt ERE drops the whole
# hit line, so it is only the VX line prefix (a verbatim file); an exempt form inside a line is a drop
# script, which keeps the rest of the line under the check (TF-5 round 1 F1). grep and sed run with
# LC_ALL=C, byte by byte, so a byte that is not UTF-8 cannot stop BSD sed; a drop sed that fails
# leaves the line as it was, so the line fails (TF-5 round 2 F2). <drop sed -E script>:
# applied to a hit line, which fails only when the ERE still matches the result; the message shows
# the line as written. A NUL in a hit line becomes a blank first (read stops at a NUL); both are
# outside every character class of the rules and of the drop script. After the first hit line the
# loop (also in cx_scan and env_scan) only reads the rest with cat, with no drop script: the commands
# before it get no EPIPE when SIGPIPE is ignored (bash: "printf: write error: Broken pipe"; TF-3 round
# 2), and many hit lines cost no more than one (round 3). read takes one byte at a time from a pipe,
# so cat gets every byte after the hit line.
# The hit lines go to the file $W/h, and the loop reads that file. Before the loop, all_dropped
# applies the drop script to all the hit lines in one sed run and looks for the ERE in the result with
# one grep run (the loop starts two processes for each hit line, which was most of the scan time).
# When that sed gives exit 0 and that grep gives exit 1, no line is left a hit, so the loop does not
# run. For any other result (a line still matches, or sed or grep fails) the loop runs as before and
# gives the answer, so a tool failure still leaves the line a hit.
# all_dropped <ERE> <drop sed -E script> <file> <grep option>...: 0 only when sed gives exit 0 on the
# file and grep, with the options, then finds the ERE in no line of the result. It writes no tool
# failure: the loop does that. When sed gives exit 0 and grep gives exit 0 (a line is left), AD_N is the
# number of the first such line: the loop would skip each line before it (its sed gives exit 0 and its grep
# gives exit 1, as they do in the one run) and print that line, so the caller prints line AD_N of the hit
# file (a sed run) and does not start the loop (two processes for each line before it were most of the
# run time of a scan with a hit line that passes). For any other result AD_N is empty and the loop runs.
AD_N=""
all_dropped() {
  _ad_e=$1 _ad_s=$2 _ad_f=$3
  shift 3
  AD_N=""
  LC_ALL=C command sed -E "$_ad_s" <"$_ad_f" >"$W/d" 2>/dev/null || return 1
  LC_ALL=C command grep "$@" -- "$_ad_e" <"$W/d" >/dev/null 2>&1
  _ad_r=$?
  [ "$_ad_r" -ne 0 ] || {
    # A line is left: its number, from the same grep with -n in place of -q.
    _ad_o=""
    for _ad_a in "$@"; do
      case $_ad_a in -q) ;; -q?*) _ad_o="$_ad_o -${_ad_a#-q}" ;; *) _ad_o="$_ad_o $_ad_a" ;; esac
    done
    # shellcheck disable=SC2086
    _ad_l=$(LC_ALL=C command grep -n $_ad_o -- "$_ad_e" <"$W/d" 2>/dev/null | LC_ALL=C command sed -n 1p) &&
      AD_N=${_ad_l%%:*}
    case $AD_N in *[!0-9]*) AD_N="" ;; esac
  }
  [ "$_ad_r" -eq 1 ]
}
scan_do() {
  RULE=$3
  o=-aE; [ "${4:-}" != i ] || o=-aiE
  if [ "$FAST" = 1 ] && fast_h s "$1" "$o" "${2:-^\$}"; then :
  else
  # shellcheck disable=SC2086
  (LC_ALL=C grep -rn $o -- "$1" $SCOPE; printf '%s\n' "$NOTES" | LC_ALL=C grep $o -- "$1") |
    LC_ALL=C grep -av -E -- "${2:-^\$}" | tr '\000' ' ' >"$W/h"
  fi
  hit="" AD_N=""
  # shellcheck disable=SC2086
  if [ -s "$W/h" ] && { [ -z "${5:-}" ] || ! all_dropped "$1" "$5" "$W/h" -q $o; }; then
    if [ -n "$AD_N" ]; then
      hit=$(LC_ALL=C command sed -n "${AD_N}p" "$W/h")
    else
    hit=$(while IFS= read -r ln; do
      if [ -n "${5:-}" ]; then
        d=$(printf '%s\n' "$ln" | LC_ALL=C sed -E "$5") || d=$ln
        printf '%s\n' "$d" | LC_ALL=C grep -q $o -- "$1"
        case $? in (1) continue ;; esac
      fi
      printf '%s\n' "$ln"
      cat >/dev/null
      break
    done <"$W/h")
    fi
  fi
  [ -z "$hit" ] || fail "forbidden content ($3): $(printf '%s\n' "$hit" | cut -c1-160)"
  tool_check
}
# L: the left edge of a key or id: line start, a non-word character, or a JSON backslash escape
# (\n, \t, \r, \b, \f, \uXXXX) right before it in nested JSON text.
L='(^|[^A-Za-z0-9_]|\\[nrtbf]|\\u[0-9A-Fa-f]{4})'
# XK: an x-api-key name and its separator, each quote bare, backslash-escaped once or more (JSON in
# JSON: \\\"; TF-5 round 2) or absent. The name is spelled in any case with bracket classes, because
# sed -E (the drop script XKX) is case-exact. The rule's value starts with any number of
# backslashes and then a character that is not a quote, a backslash or a blank, so "\abc" is a value
# and an escaped empty string (\"\") is not (TF-5 round 2).
XK='[xX]-[aA][pP][iI]-[kK][eE][yY](\\*["'"'"'])?[[:space:]]*[:=][[:space:]]*(\\*["'"'"'])?'
# XKX: drops each omitted x-api-key value, "<XK>[omitted]" followed by a value end of scrub.py (a
# blank, ", ', "," or \; kept) or the line end, so a hit line fails when any other value is left on
# it, in any case (TF-5 round 1 F1, round 2 F1). An exempt ERE would drop the whole line, and a
# value beside it.
XKX='s/('"$XK"')\[omitted\]([[:space:]"'"'"',\\]|$)/\4/g'
scan 'sk-ant-' '' 'API key'
scan 'Bearer [A-Za-z0-9]' "$VX" 'bearer token'
scan "$XK"'\\*[^"'"'"'\\[:space:]]' '' 'x-api-key value' i "$XKX"
scan '/Users/' "$VX" 'macOS home path'
scan '/private/var/' '' 'temporary path'
scan '/var/folders/' '' 'temporary path'
# An address at exactly the reserved domain example.invalid (RFC 2606; the live scripts' git test
# identity) is not a leak (K§11 item 10). Only "<local>@example.invalid" is dropped: <local> is
# [A-Za-z0-9._-]+ after the line start or a character outside [A-Za-z0-9._%!+@-] (so a percent hack
# or bang path such as bob%corp.com@… or corp.com!bob@… is not exempt), and the domain is followed
# by the line end or a character outside [A-Za-z0-9.@-]. The drop repeats until nothing matches
# (each drop takes the character after it, which may start the next address).
MAILX=$(printf '%s\n' ':a' 's/(^|[^A-Za-z0-9._%!+@-])[A-Za-z0-9._-]+@example\.invalid([^A-Za-z0-9.@-]|$)/\1\2/' 'ta')
scan '[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}' '' 'e-mail address' '' "$MAILX"
scan 'sk-ant-o' '' 'claude.ai login token'
scan "${L}sk-[A-Za-z0-9_-]{20,}" '' 'API key'
scan 'sk-(proj|svcacct|admin)-' '' 'OpenAI key'
scan 'sk-[A-Za-z0-9]*\*{3,}' '' 'masked key'
scan "${L}org-[A-Za-z0-9]{8,}" '' 'organization id'
scan "${L}proj_[A-Za-z0-9]{8,}" '' 'project id'
scan 'zyg_[A-Za-z0-9]' '' 'zygo token'
scan '[A-Za-z]:(\\\\|\\|/)Users(\\\\|\\|/)' "$VX" 'Windows home path' i
scan "${L}gh[pousr]_[A-Za-z0-9]{20,}" '' 'GitHub token'
scan 'github_pat_[A-Za-z0-9_]{20,}' '' 'GitHub token'
scan 'eyJ[A-Za-z0-9_-]{5,}\.[A-Za-z0-9_-]{5,}\.' '' 'JWT'
# cx_scan <ERE> <label> [i] [<drop sed -E script>]: as scan, over fixtures/codex only (PC-11 leak
# classes of Codex captures); the verbatim files are exempt. As in scan, grep and sed run with
# LC_ALL=C and a drop sed that fails leaves the line a hit (TF-5 round 2).
cx_scan_do() {
  RULE=$2
  o=-aE; [ "${3:-}" != i ] || o=-aiE
  if [ "$FAST" = 1 ] && fast_h c "$1" "$o" "$VX"; then :
  else
  # shellcheck disable=SC2086
  LC_ALL=C grep -rn $o -- "$1" fixtures/codex | LC_ALL=C grep -av -E -- "$VX" | tr '\000' ' ' >"$W/h"
  fi
  hit="" AD_N=""
  # shellcheck disable=SC2086
  if [ -s "$W/h" ] && { [ -z "${4:-}" ] || ! all_dropped "$1" "$4" "$W/h" -q $o; }; then
    if [ -n "$AD_N" ]; then
      hit=$(LC_ALL=C command sed -n "${AD_N}p" "$W/h")
    else
    hit=$(while IFS= read -r ln; do
      if [ -n "${4:-}" ]; then
        d=$(printf '%s\n' "$ln" | LC_ALL=C sed -E "$4") || d=$ln
        printf '%s\n' "$d" | LC_ALL=C grep -q $o -- "$1"
        case $? in (1) continue ;; esac
      fi
      printf '%s\n' "$ln"
      cat >/dev/null
      break
    done <"$W/h")
    fi
  fi
  [ -z "$hit" ] || fail "forbidden content ($2): $(printf '%s\n' "$hit" | cut -c1-160)"
  tool_check
}
# TAG <shell> and ECX <environment_context> in their three bracket forms (plain, <..>, &lt;..&gt;).
# The shell rules have the scope of scrub.py (review round 2 G1): the <shell> tag after an
# environment_context opening on the same line (a captured block is one JSON string line;
# rescrub_codex.py --check also reads blocks over several lines), and a login shell path at the start
# of an exec "command" or "cmd" field. Prose that names a shell passes.
TAG='(<|\\u003[cC]|&lt;)shell(>|\\u003[eE]|&gt;)'
ECX='(<|\\u003[cC]|&lt;)environment_context(>|\\u003[eE]|&gt;)'
CMD='\\?"(command|cmd)\\?"[[:space:]]*:[[:space:]]*\\?"(/[^[:space:]"'"'"'\\/]+)*/(zsh|bash|fish|sh|dash|ksh|mksh|tcsh|csh) -lc'
# /private/tmp followed by "/" or the end of the path (as scrub.py); seatbelt as a JSON key or value.
cx_scan '/private/tmp([^A-Za-z0-9_.-]|$)' 'macOS temporary path'
cx_scan '\\?"seatbelt\\?"' 'macOS sandbox name' i
cx_scan "$ECX.*$TAG" 'login shell tag' '' "s/$TAG\\(omitted\\)//g"
cx_scan "$CMD" 'login shell command'
cx_scan '\\?"platform(Os|Family)\\?"[[:space:]]*:[[:space:]]*\\?"' 'OS name' '' 's/\\?"platform(Os|Family)\\?"[[:space:]]*:[[:space:]]*\\?"\(os omitted\)//g'
cx_scan '(msg|fco|ctco)_[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}' 'Codex item id' i
cx_scan '__CF' 'macOS env name'
cx_scan 'marketplace-(macos|linux|windows)-[A-Za-z0-9_-]' 'marketplace OS name'
# A time-bearing ULID after a lower-case prefix (resp_, msg_, fc_; scrub.py ULID); a placeholder of
# time 0 is dropped. A bare ULID has no rule (Codex ids carry a prefix; ordinary hashes would match).
cx_scan "${L}[a-z]{1,8}_[0-7][0-9A-HJKMNP-TV-Z]{25}([^0-9A-Za-z]|\$)" 'time-bearing id' '' 's/[a-z]{1,8}_0{10}[0-9A-HJKMNP-TV-Z]{16}//g'
# env_scan <ERE> <label> [<drop sed -E script>]: as cx_scan, case-sensitive, over fixtures/claude-code
# and fixtures/opencode (PC-13). The drop script is applied to the hit's text (without its "path:line:"
# prefix, so ^ is the line start); the hit fails only when the ERE still matches the result. grep and
# sed run with LC_ALL=C, byte by byte, so the time stays linear on long lines (review round 2 G4). A
# drop sed that fails leaves the text a hit (TF-5 round 2). The verbatim files are exempt.
env_scan_do() {
  RULE=$2
  if [ "$FAST" = 1 ] && fast_h e "$1" -aE "$VX"; then :
  else
  LC_ALL=C grep -rn -aE -- "$1" fixtures/claude-code fixtures/opencode | LC_ALL=C grep -av -E -- "$VX" | tr '\000' ' ' >"$W/h"
  fi
  hit="" AD_N=""
  # $W/t: the text of each hit line (the line without the text up to its second ":", as ${ln#*:*:}).
  if [ -s "$W/h" ] && { [ -z "${3:-}" ] || ! { LC_ALL=C command sed 's/^[^:]*:[^:]*://' <"$W/h" >"$W/t" 2>/dev/null &&
    all_dropped "$1" "$3" "$W/t" -qaE; }; }; then
    if [ -n "$AD_N" ]; then
      hit=$(LC_ALL=C command sed -n "${AD_N}p" "$W/h")
    else
    hit=$(while IFS= read -r ln; do
      if [ -n "${3:-}" ]; then
        d=$(printf '%s\n' "${ln#*:*:}" | LC_ALL=C sed -E "$3") || d=${ln#*:*:}
        printf '%s\n' "$d" | LC_ALL=C grep -qaE -- "$1"
        case $? in (1) continue ;; esac
      fi
      printf '%s\n' "$ln"
      cat >/dev/null
      break
    done <"$W/h")
    fi
  fi
  [ -z "$hit" ] || fail "forbidden content ($2): $(printf '%s\n' "$hit" | cut -c1-160)"
  tool_check
}
# ci_all <text>...: an ERE for each text in any case ([Ss][Hh]...), one on each line; the text holds no ERE
# syntax but . / ( ) | - and no newline. One awk run makes all of them (a process for each was a large part of
# the run time). The caller reads the lines in order.
ci_all() {
  printf '%s\n' "$@" | awk '{ for (i = 1; i <= length($0); i++) { c = substr($0, i, 1); u = toupper(c); l = tolower(c)
    printf "%s", (u != l ? "[" u l "]" : c) } printf "\n" }'
}
CR=$(printf '\r')
NBSP=$(printf '\302\240')
# The Claude Code environment block lines, the forms of scrub.py ENV_SHELL and ENV_OS. A line start
# (ENL, review round 2 G1, fail closed): the line start, a carriage return, one or more backslashes
# then n or r, or a \u000a or \u000d escape. Blanks or escaped tabs may follow it (EIN). After the
# colon: blanks, escaped tabs, no-break spaces (G8; EWS), and a quote, plain or \"-escaped (EQ). The
# dash form, the key in any case, fails for any value but the key's own placeholder as the whole value
# (then a quote, a backslash, a CR or the line end; F6, G5); the dashless form only with a capital
# first letter and a host value (G2): a known shell name or its path, or Darwin, Linux, Windows or
# macOS then a version digit.
ENL='(^|'"$CR"'|\\+[nr]|\\[uU]000[aAdD])'
EIN='([[:blank:]]|\\t)*'
EWS='([[:blank:]]|\\t|'"$NBSP"'|\\u00[aA]0)*'
EQ='(\\?["'"'"'])?'
EEND='(["'"'"'\\'"$CR"']|$)'
# The case-free forms of the texts below, from one ci_all run (in this order): shell, os version, the shell
# path directories, bin/), the Windows shell names, the shell names, the OS names, windows, hell, s version,
# x-stainless-arch and x-stainless-runtime-version.
CIO=$(ci_all shell 'os version' \
  '((/usr(/local)?)?/bin/|/opt/homebrew/bin/|/home/linuxbrew/\.linuxbrew/bin/|/run/current-system/sw/bin/|/nix/store/' \
  'bin/)' '(bash|pwsh|powershell|cmd)' \
  '(zsh|bash|fish|sh|tcsh|csh|ksh|mksh|dash|nu|xonsh|pwsh|powershell|cmd)(\.exe)?' \
  '(darwin|linux|windows|macos|ubuntu|debian|fedora|freebsd|openbsd|nixos)' windows hell 's version' \
  x-stainless-arch x-stainless-runtime-version)
{ IFS= read -r ESH; IFS= read -r EOS; IFS= read -r CI_SHD; IFS= read -r CI_BIN; IFS= read -r CI_WIN
  IFS= read -r CI_SHN; IFS= read -r CI_OSN; IFS= read -r CI_WINDOWS; IFS= read -r CI_HELL; IFS= read -r CI_SVER
  IFS= read -r CI_XSA; IFS= read -r CI_XSR; } <<EOF_CI
$CIO
EOF_CI
# Review round 3 H3: the host values of scrub.py SHELL_VAL and OS_VAL (Linuxbrew, NixOS and Nix store
# shell paths, a Windows path to a shell .exe, plain or with escaped backslashes; Windows_NT, "Windows "
# and Linux and BSD distributions).
SHD="$CI_SHD"'[0-9A-Za-z]+-[^/[:space:]"'"'"'\\]+/'"$CI_BIN"
SHW='[A-Za-z]:(\\{1,2}[^\\"'"'$CR"']+)*\\{1,2}'"$CI_WIN"'\.[Ee][Xx][Ee]'
SHV="($SHD?$CI_SHN|$SHW)"'([^A-Za-z0-9_./-]|$)'
OSV="($CI_OSN[[:blank:]]*[0-9]|$CI_WINDOWS[_ ])"
EVAL='[^\\"'"'"'[:space:]]'
# The drop keeps the character after the placeholder (group 3: EWS and EQ are groups 1 and 2), which
# may start the next line.
env_scan "$ENL$EIN-$EWS$ESH:$EWS$EQ$EVAL" 'shell name' "s/$ESH:$EWS$EQ\\(omitted\\)$EEND/\\3/g"
env_scan "${ENL}${EIN}S${CI_HELL}:$EWS$EQ$SHV" 'shell name'
env_scan "$ENL$EIN-$EWS$EOS:$EWS$EQ$EVAL" 'OS version' "s/$EOS:$EWS$EQ\\(os omitted\\)$EEND/\\3/g"
env_scan "${ENL}${EIN}O${CI_SVER}:$EWS$EQ$OSV" 'OS version'
# The Stainless SDK's arch and runtime version headers (scrub.py STAINLESS_RE; F3), any case; only the
# key's own placeholder as the whole value is dropped (G5; group 3: XSA and XSR hold groups 1 and 2).
# x-stainless-os, the OS family, is kept.
XSA="$CI_XSA"'(\\?["'"'"'])?[[:space:]]*[:=][[:space:]]*(\\?["'"'"'])?'
XSR="$CI_XSR"'(\\?["'"'"'])?[[:space:]]*[:=][[:space:]]*(\\?["'"'"'])?'
XSV='[^"'"'"'\\[:space:],]'
env_scan "$XSA$XSV" 'Stainless arch' "s/$XSA"'\(arch omitted\)'"$EEND/\\3/g"
env_scan "$XSR$XSV" 'Stainless runtime version' "s/$XSR"'\(version omitted\)'"$EEND/\\3/g"
# The pid of a Claude Code messaging socket (scrub.py CC_SOCK; review round 2 G7; round 3 H5: also
# with escaped slashes).
env_scan '/cc-socks\\*/[0-9]+\.sock' 'socket pid'
run_scans

# name_scan <label> <name> [<word characters>] [<exempt ERE>]: the name as a whole word (any case;
# it may hold spaces), also right after a JSON backslash escape. Word characters: A-Za-z0-9_ unless
# given (host names: A-Za-z0-9_-, as in scrub.py). A hit line ("path:line:text") that matches the
# exempt ERE is dropped, as in scan. The message names the file and line, never the name. A NUL in a
# hit line becomes a blank first, as in scan, so no shell sees a NUL in the command substitution
# (bash >=4.4 warns on stderr; TF-3); grep matched the raw bytes, and the message keeps only the
# "path:line" part, so the blank changes no result. sed -n 1p, not head, keeps the first hit line: it
# reads to the end, so with SIGPIPE ignored tr and grep get no EPIPE (TF-3 round 2).
name_scan() {
  e=$(printf '%s' "$2" | sed 's/[][\.*^$+?(){}|/]/\\&/g')
  wc=${3:-A-Za-z0-9_}
  rx="(^|[^$wc]|\\\\[nrtbf])$e([^$wc]|\$)"
  RULE=$1
  # The name grep runs twice: in the caller's locale, which folds case outside ASCII (Ë and ë), and
  # with LC_ALL=C, which matches next to a byte that is not UTF-8; a hit of either fails (TF-5 round
  # 3 F4). Every other tool here runs with LC_ALL=C.
  # shellcheck disable=SC2086
  hit=$( (
      (if [ -n "$U_LC_SET" ]; then LC_ALL=$U_LC_ALL; export LC_ALL; else unset LC_ALL; fi
       grep -rnaiE -- "$rx" $SCOPE "$P"; printf '%s\n' "$NOTES" | grep -aiE -- "$rx")
      grep -rnaiE -- "$rx" $SCOPE "$P"; printf '%s\n' "$NOTES" | grep -aiE -- "$rx"
    ) | grep -av -E -- "${4:-^\$}" | tr '\000' ' ' | sed -n 1p)
  [ -z "$hit" ] || fail "$1: $(printf '%s\n' "$hit" | cut -d: -f1-2)"
  tool_check
}
for w in ${N2_FORBIDDEN_NAMES:-}; do name_scan "forbidden name from N2_FORBIDDEN_NAMES" "$w" A-Za-z0-9_ "$VX"; done
# The machine's host names (from the OS at run time, full and short): hostname, and on macOS
# scutil LocalHostName and ComputerName. A name shorter than 4 characters or localhost is skipped.
host_names() {
  { hostname 2>/dev/null || true
    if command -v scutil >/dev/null 2>&1; then
      scutil --get LocalHostName 2>/dev/null || true
      scutil --get ComputerName 2>/dev/null || true
    fi
  } | while IFS= read -r h; do [ -z "$h" ] || printf '%s\n%s\n' "$h" "${h%%.*}"; done | sort -u
}
while IFS= read -r h; do
  [ -n "$h" ] || continue
  if [ ${#h} -lt 4 ] || [ "$(printf '%s' "$h" | tr 'A-Z' 'a-z')" = localhost ]; then
    echo "check-premises: note: a host name is shorter than 4 characters or localhost; host-name scan skipped for it"
    continue
  fi
  name_scan "host name" "$h" A-Za-z0-9_-
done <<EOF_HOSTS
$(host_names)
EOF_HOSTS
[ -n "${N2_FORBIDDEN_NAMES:-}" ] || echo "check-premises: note: N2_FORBIDDEN_NAMES not set; name scan skipped"

[ -z "$WSKIP" ] || echo "check-premises: note: $WSPEC not found; W§17 result check skipped"
RULE=end
tool_check
printf '%s\n' "check-premises: ok ($CHECKED)"
exit 0
