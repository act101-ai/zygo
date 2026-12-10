#!/bin/sh
# Acceptance of node UP-5 (docs/work/phase5/nodes/UP-5.md): the premise records stay valid, there is exactly one
# PU1 record in one of its two forms, the launcher source sets no update option of a client (client-model K§11
# item 52), and the live check LC-CC1 has its one owner-run row.
set -eu
cd "$(dirname "$0")/../.."

# (1) the premise records
sh scripts/check-premises.sh

# (2) exactly one PU1 record: a Results row of docs/premises.md (verified or failed, naming the summary), or a
# Results row of docs/live-checks.md (not run, default applied, no summary).
FX=fixtures/claude-code/update/summary.txt
np=$(grep -c '^| PU1 |' docs/premises.md || true)
nl=$(grep -c '^| PU1 |' docs/live-checks.md || true)
n=$((np + nl))
if [ "$n" -ne 1 ]; then
	echo "UP-5: expected exactly one PU1 record, found $n"
	exit 1
fi
# cell <row> <n>: the n-th cell of a table row (Id is 1, Result is 6, Evidence is 7)
cell() { printf '%s\n' "$1" | awk -F' [|] ' -v n="$2" '{ c = $n; sub(/ [|]$/, "", c); print c }'; }
if [ "$np" -eq 1 ]; then
	row=$(grep '^| PU1 |' docs/premises.md)
	res=$(cell "$row" 6)
	case "$res" in
	verified) want=true ;;
	failed) want=false ;;
	*)
		echo "UP-5: the Result cell of the PU1 row of docs/premises.md is not verified or failed: $res"
		exit 1
		;;
	esac
	case "$(cell "$row" 7)" in
	*"\`$FX\`"*) ;;
	*)
		echo "UP-5: the PU1 row of docs/premises.md does not name \`$FX\`"
		exit 1
		;;
	esac
	[ -s "$FX" ] || {
		echo "UP-5: $FX is missing or empty"
		exit 1
	}
	if [ "$(grep -c '^announces_own_updates:' "$FX" || true)" -ne 1 ] ||
		[ "$(grep -cx "announces_own_updates: $want" "$FX" || true)" -ne 1 ]; then
		echo "UP-5: $FX has no single line 'announces_own_updates: $want' (the PU1 row says $res)"
		exit 1
	fi
	if [ "$(grep -c '^release_source:' "$FX" || true)" -ne 1 ] ||
		[ "$(grep -Ec '^release_source: (none|https://[^ ]+ [^ ]+)$' "$FX" || true)" -ne 1 ]; then
		echo "UP-5: $FX has no single line 'release_source: <url> <field>' or 'release_source: none'"
		exit 1
	fi
	# D9: the versions of the summary are the versions of the row: the client version is the Version cell, and the npm
	# version (when the GET gave one) is named in the Evidence cell as "`version` <npm version> of".
	cv=$(sed -n 's/^client: Claude Code //p' "$FX")
	if [ "$(grep -c '^client:' "$FX" || true)" -ne 1 ] || [ "$cv" != "$(cell "$row" 4)" ]; then
		echo "UP-5: the client version of $FX ($cv) differs from the Version cell of the PU1 row of docs/premises.md ($(cell "$row" 4))"
		exit 1
	fi
	nv=$(sed -n 's/^npm_version: //p' "$FX")
	if [ "$(grep -c '^npm_version:' "$FX" || true)" -ne 1 ]; then
		echo "UP-5: $FX has no single line 'npm_version: <version>'"
		exit 1
	fi
	if [ "$nv" != - ]; then
		case "$(cell "$row" 7)" in
		*"\`version\` $nv of"*) ;;
		*)
			echo "UP-5: the npm version of $FX ($nv) is not named in the Evidence cell of the PU1 row of docs/premises.md (\`version\` $nv of)"
			exit 1
			;;
		esac
	fi
else
	row=$(grep '^| PU1 |' docs/live-checks.md)
	case "$(cell "$row" 6)" in
	'not run: '?*) ;;
	*)
		echo "UP-5: the Result cell of the PU1 row of docs/live-checks.md is not 'not run: <reason>'"
		exit 1
		;;
	esac
	case "$(cell "$row" 7)" in
	*'default applied'*) ;;
	*)
		echo "UP-5: the Evidence cell of the PU1 row of docs/live-checks.md does not hold 'default applied'"
		exit 1
		;;
	esac
	if [ -e "$FX" ]; then
		echo "UP-5: $FX exists, but the PU1 record says not run"
		exit 1
	fi
fi

# (3) K§11 item 52: the launcher source sets no update option of a client.
if [ ! -d crates/zygo-launch/src ]; then
	echo "UP-5: crates/zygo-launch/src does not exist"
	exit 1
fi
n=$(grep -rnE 'autoupdate|DISABLE_AUTOUPDATER|check_for_update_on_startup' crates/zygo-launch/src | wc -l | tr -d ' ')
if [ "$n" -ne 0 ]; then
	echo "UP-5: crates/zygo-launch/src has $n line(s) with a client update option"
	exit 1
fi

# (4) the live check LC-CC1: exactly one Results row, owner-run.
nc=$(grep -c '^| LC-CC1 |' docs/live-checks.md || true)
if [ "$nc" -ne 1 ]; then
	echo "UP-5: expected exactly one LC-CC1 row in docs/live-checks.md, found $nc"
	exit 1
fi
case "$(cell "$(grep '^| LC-CC1 |' docs/live-checks.md)" 6)" in
'not run: owner-run'*) ;;
*)
	echo "UP-5: the Result cell of the LC-CC1 row is not 'not run: owner-run ...'"
	exit 1
	;;
esac
echo "UP-5: ok"
