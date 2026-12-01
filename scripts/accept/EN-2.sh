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
if [ "$np" -eq 1 ]; then
	row=$(grep '^| EN1 |' docs/premises.md)
	case "$row" in
	*'| verified |'* | *'| failed |'*) ;;
	*)
		echo "EN-2: the EN1 row of docs/premises.md has no cell verified or failed"
		exit 1
		;;
	esac
	case "$row" in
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
else
	row=$(grep '^| EN1 |' docs/live-checks.md)
	# Columns: Id | Check | Agent | Version | Date | Result | Evidence
	res=$(printf '%s\n' "$row" | awk -F' [|] ' '{ print $6 }')
	ev=$(printf '%s\n' "$row" | awk -F' [|] ' '{ print $7 }')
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
