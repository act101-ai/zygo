#!/bin/sh
# Acceptance of node UP-6 (docs/work/phase5/nodes/UP-6.md): the premise records stay valid, and there is exactly one
# PU2 record in one of its two forms (the two items of the contract Acceptance).
set -eu
cd "$(dirname "$0")/../.."

# (1) the premise records
sh scripts/check-premises.sh

# (2) exactly one PU2 record: a Results row of docs/premises.md (verified or failed, naming the summary), or a
# Results row of docs/live-checks.md (not run, default applied, no summary).
FX=fixtures/opencode/update/summary.txt
np=$(grep -c '^| PU2 |' docs/premises.md || true)
nl=$(grep -c '^| PU2 |' docs/live-checks.md || true)
n=$((np + nl))
if [ "$n" -ne 1 ]; then
	echo "UP-6: expected exactly one PU2 record, found $n"
	exit 1
fi
# cell <row> <n>: the n-th cell of a table row (Id is 1, Result is 6, Evidence is 7)
cell() { printf '%s\n' "$1" | awk -F' [|] ' -v n="$2" '{ c = $n; sub(/ [|]$/, "", c); print c }'; }
if [ "$np" -eq 1 ]; then
	row=$(grep '^| PU2 |' docs/premises.md)
	res=$(cell "$row" 6)
	case "$res" in
	verified) want=true ;;
	failed) want=false ;;
	*)
		echo "UP-6: the Result cell of the PU2 row of docs/premises.md is not verified or failed: $res"
		exit 1
		;;
	esac
	case "$(cell "$row" 7)" in
	*"\`$FX\`"*) ;;
	*)
		echo "UP-6: the PU2 row of docs/premises.md does not name \`$FX\`"
		exit 1
		;;
	esac
	[ -s "$FX" ] || {
		echo "UP-6: $FX is missing or empty"
		exit 1
	}
	if [ "$(grep -c '^announces_own_updates:' "$FX" || true)" -ne 1 ] ||
		[ "$(grep -cx "announces_own_updates: $want" "$FX" || true)" -ne 1 ]; then
		echo "UP-6: $FX has no single line 'announces_own_updates: $want' (the PU2 row says $res)"
		exit 1
	fi
	if [ "$(grep -c '^release_source:' "$FX" || true)" -ne 1 ] ||
		[ "$(grep -Ec '^release_source: (none|https://[^ ]+ [^ ]+)$' "$FX" || true)" -ne 1 ]; then
		echo "UP-6: $FX has no single line 'release_source: <url> <field>' or 'release_source: none'"
		exit 1
	fi
else
	row=$(grep '^| PU2 |' docs/live-checks.md)
	case "$(cell "$row" 6)" in
	'not run: '?*) ;;
	*)
		echo "UP-6: the Result cell of the PU2 row of docs/live-checks.md is not 'not run: <reason>'"
		exit 1
		;;
	esac
	case "$(cell "$row" 7)" in
	*'default applied'*) ;;
	*)
		echo "UP-6: the Evidence cell of the PU2 row of docs/live-checks.md does not hold 'default applied'"
		exit 1
		;;
	esac
	if [ -e "$FX" ]; then
		echo "UP-6: $FX exists, but the PU2 record says not run"
		exit 1
	fi
fi
echo "UP-6: ok"
