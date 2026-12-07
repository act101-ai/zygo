#!/bin/sh
# Acceptance of node HB-2 (docs/work/phase7/nodes/HB-2.md): `plan_status` refuses a `program` that holds a secret, in
# the plugin `zygo-work` and its mirror in `crates/zygo-work`. Builds the plugin, then one cargo call for each crate with
# the tests `plan_report`; each call must pass one test or more (0 tests is a fail). `plugins/target/` is deleted at the end.
set -eu
cd "$(dirname "$0")/../.."

log=$(mktemp)
trap 'rm -f "$log"; rm -rf plugins/target' EXIT

# run <label> <command...>: one call; the passed count comes from its `test result:` lines.
run() {
	label=$1
	shift
	"$@" >"$log" 2>&1 || {
		cat "$log"
		echo "HB-2: $label failed"
		exit 1
	}
	n=$(awk '/^test result: ok\./ { s += $4 } END { print s + 0 }' "$log")
	if [ "$n" -eq 0 ]; then
		cat "$log"
		echo "HB-2: $label ran no test"
		exit 1
	fi
	echo "HB-2: $label: $n passed"
}

sh scripts/build-plugins.sh zygo-work
run plugin cargo test --manifest-path plugins/Cargo.toml --locked -p zygo-work plan_report
run crate cargo test --locked -p zygo-work plan_report
echo "HB-2: ok"
