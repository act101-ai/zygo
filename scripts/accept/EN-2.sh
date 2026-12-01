#!/bin/sh
# Acceptance of node EN-2 (docs/work/phase5/nodes/EN-2.md): the premise records stay valid, there is exactly one EN1
# record in one of its two forms, and live-mail.sh has the mode --en1.
set -eu
cd "$(dirname "$0")/../.."

# (a), (b)
sh scripts/check-premises.sh
sh scripts/premises/lib_test.sh

# (c) exactly one EN1 record: a Results row of docs/premises.md (verified or failed, with its evidence file), or a
# Results row of docs/live-checks.md (not run, default applied, no evidence file).
FX=fixtures/claude-code/mail/en1.txt
np=$(grep -c '^| EN1 |' docs/premises.md || true)
nl=$(grep -c '^| EN1 |' docs/live-checks.md || true)
n=$((np + nl))
if [ "$n" -ne 1 ]; then
	echo "EN-2: expected exactly one EN1 record, found $n"
	exit 1
fi
# cell <row> <n>: the n-th cell of a table row (Id is 1, Result is 6, Evidence is 7)
cell() { printf '%s\n' "$1" | awk -F' [|] ' -v n="$2" '{ c = $n; sub(/ [|]$/, "", c); print c }'; }
if [ "$np" -eq 1 ]; then
	row=$(grep '^| EN1 |' docs/premises.md)
	res=$(cell "$row" 6)
	case "$res" in
	verified | failed) ;;
	*)
		echo "EN-2: the Result cell of the EN1 row of docs/premises.md is not verified or failed: $res"
		exit 1
		;;
	esac
	case "$(cell "$row" 7)" in
	*"\`$FX\`"*) ;;
	*)
		echo "EN-2: the EN1 row of docs/premises.md does not name \`$FX\`"
		exit 1
		;;
	esac
	[ -s "$FX" ] || {
		echo "EN-2: $FX is missing or empty"
		exit 1
	}
	# The verdict of the row and of the evidence agree: verified has no FAIL line, failed has one.
	nf=$(grep -Ec '^[^ ]+ FAIL ' "$FX" || true)
	if [ "$res" = verified ] && [ "$nf" -ne 0 ]; then
		echo "EN-2: the EN1 row says verified, but $FX holds $nf FAIL line(s)"
		exit 1
	fi
	if [ "$res" = failed ] && [ "$nf" -eq 0 ]; then
		echo "EN-2: the EN1 row says failed, but $FX holds no FAIL line"
		exit 1
	fi
else
	row=$(grep '^| EN1 |' docs/live-checks.md)
	res=$(cell "$row" 6)
	ev=$(cell "$row" 7)
	case "$res" in
	'not run: '*) ;;
	*)
		echo "EN-2: the EN1 row of docs/live-checks.md has no Result cell that starts with 'not run: '"
		exit 1
		;;
	esac
	case "$ev" in
	*'default applied'*) ;;
	*)
		echo "EN-2: the Evidence cell of the EN1 row of docs/live-checks.md does not hold 'default applied'"
		exit 1
		;;
	esac
	if [ -e "$FX" ]; then
		echo "EN-2: $FX exists, but the EN1 record says not run"
		exit 1
	fi
fi

# (c2) the live check LC_EN: its section before ## Results, and exactly one Results row with a result
SEC='## EN1, LC_EN (enlistment premise and live check)'
ls=$(grep -nxF "$SEC" docs/live-checks.md | cut -d: -f1)
lr=$(grep -nx '## Results' docs/live-checks.md | cut -d: -f1)
if [ -z "$ls" ] || [ -z "$lr" ] || [ "$ls" -ge "$lr" ]; then
	echo "EN-2: docs/live-checks.md has no section '$SEC' before '## Results'"
	exit 1
fi
nr=$(grep -c '^| LC_EN |' docs/live-checks.md || true)
if [ "$nr" -ne 1 ]; then
	echo "EN-2: expected exactly one LC_EN row in docs/live-checks.md, found $nr"
	exit 1
fi
lrow=$(grep -n '^| LC_EN |' docs/live-checks.md)
if [ "${lrow%%:*}" -le "$lr" ]; then
	echo "EN-2: the LC_EN row is not in the Results table of docs/live-checks.md"
	exit 1
fi
lres=$(cell "${lrow#*:}" 6)
case "$lres" in
verified | failed | 'not run: '?*) ;;
*)
	echo "EN-2: the Result cell of the LC_EN row is not verified, failed or 'not run: <reason>': $lres"
	exit 1
	;;
esac

# (d) the mode --en1 and its usage text (the script exits at its first case, before it starts a program)
grep -q '^  1:--en1) MODE=en1 ;;$' scripts/premises/live-mail.sh || {
	echo "EN-2: live-mail.sh has no case line for --en1"
	exit 1
}
rc=0
out=$(sh scripts/premises/live-mail.sh 2>&1) || rc=$?
if [ "$rc" -ne 2 ]; then
	echo "EN-2: live-mail.sh with no argument exits $rc, not 2"
	exit 1
fi
case "$out" in
*--en1*) ;;
*)
	echo "EN-2: the usage text of live-mail.sh does not name --en1"
	exit 1
	;;
esac
echo "EN-2: ok"
