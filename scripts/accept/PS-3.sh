#!/bin/sh
# Acceptance of node PS-3 (docs/work/phase5/nodes/PS-3.md): the suites of the five packages, then
# check-premises.sh; it stops at the first failure. (The pin check of the old act101 marketplace went with MK-2.) Then each test
# group of the contract must run one test or more: `style_name_` (zygo-config), `choose_` (target `style` of
# zygo-plugins), `output_style_` (target `output_style` of zygo-launch, and zygo), `default_style_` (zygo-plugins,
# target `output_style` of zygo-launch, and zygo). 0 tests in a group is a fail.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT

cargo test -p zygo-config -p zygo-plugins -p zygo-launch -p zygo -p zygo-core --locked >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
sh scripts/check-premises.sh

# count <source path of the target, as cargo prints it after `Running`> <test name prefix>: the passed tests of
# that prefix in that target. Cargo prints `Running tests/<x>.rs (...)` for a test target and
# `Running unittests src/lib.rs (...)` for the unit tests of a library.
count() {
	awk -v src="$1" -v pre="$2" '
		/^ *Running / { cur = ($2 == "unittests") ? $3 : $2 }
		$1 == "test" && $NF == "ok" {
			name = $2; sub(/^.*::/, "", name)
			if (index(cur, src) == 1 && index(name, pre) == 1) n++
		}
		END { print n + 0 }' "$log"
}

fail=0
check() {
	n=$(count "$1" "$2")
	if [ "$n" -eq 0 ]; then
		echo "PS-3: no $2 test passed in $1"
		fail=1
	else
		echo "PS-3: $n $2 tests passed in $1"
	fi
}
check src/lib.rs style_name_
check tests/config_layers.rs style_name_
check tests/profile.rs style_name_
check tests/style.rs choose_
check tests/output_style.rs output_style_
check tests/output_style.rs default_style_
check tests/usage_doctor.rs output_style_
check tests/usage_doctor.rs default_style_
check tests/builtin.rs default_style_
exit "$fail"
