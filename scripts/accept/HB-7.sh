#!/bin/sh
# Acceptance of node HB-7 (docs/work/phase7/nodes/HB-7.md): `marketplace update` checks `sha` entries too and shows each
# source move (old and new source) of an external plugin; the printed report names the new source.
set -eu
cd "$(dirname "$0")/../.."

run() {
	out=$("$@" 2>&1) || {
		printf '%s\n' "$out"
		echo "HB-7: failed: $*"
		exit 1
	}
	printf '%s\n' "$out"
	n=$(printf '%s\n' "$out" | sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' | head -n 1)
	if [ -z "$n" ] || [ "$n" -lt 1 ]; then
		echo "HB-7: no test ran: $*"
		exit 1
	fi
}

run cargo test --locked -p zygo-plugins --test sync_external external_update
run cargo test --locked -p zygo --lib cmd::marketplace
echo "HB-7: ok"
