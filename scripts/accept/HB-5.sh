#!/bin/sh
# Acceptance of node HB-5 (docs/work/phase7/nodes/HB-5.md): a corrupt key file gives an error that names the file and
# leaves the OS store unchanged; a stale file entry is reported; `zygo auth <p> add` exits 1 with the path.
set -eu
cd "$(dirname "$0")/../.."

run() {
	out=$("$@" 2>&1) || {
		printf '%s\n' "$out"
		echo "HB-5: failed: $*"
		exit 1
	}
	printf '%s\n' "$out"
	n=$(printf '%s\n' "$out" | sed -n 's/^test result: ok\. \([0-9][0-9]*\) passed.*/\1/p' | head -n 1)
	if [ -z "$n" ] || [ "$n" -lt 1 ]; then
		echo "HB-5: no test ran: $*"
		exit 1
	fi
}

run cargo test --locked -p zygo-config --test keys
run cargo test --locked -p zygo --lib cmd::auth
echo "HB-5: ok"
