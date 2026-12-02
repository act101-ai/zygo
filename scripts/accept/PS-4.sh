#!/bin/sh
# Acceptance of node PS-4 (docs/work/phase5/nodes/PS-4.md): the suites of the three packages, then the docs part;
# it stops at the first failure. Then each test group of the contract must run one test or more:
# `source_approval_` (target `source_approval` of zygo-plugins, and the unit tests of zygo), `launch_approval_`
# (target `launch_approval` of zygo-launch and target `launch_approval` of zygo: two targets with one source path).
# 0 tests in a group is a fail. With the argument `docs`: the docs part only.
set -eu
cd "$(dirname "$0")/../.."

# The base-spec texts of the PS§12 rows with the mark PS§6.11, the `docs/install.md` row, and no approval in the
# installers.
docs() {
	spec=docs/specs/2026-11-18-zygo-design.md
	for t in 'and for a source approval also `source`' \
		'code: approved | approved (source) | needs approval | none' \
		'40c. *(2026-12-01, plugin sources design)* A launch in a terminal'; do
		grep -q -F -- "$t" "$spec" || {
			echo "PS-4: $spec does not hold: $t"
			exit 1
		}
	done
	sed -n '/^## Output style/,/^## Platforms/p' docs/install.md | grep -q -F approvals.toml || {
		echo "PS-4: the part Output style of docs/install.md does not name approvals.toml"
		exit 1
	}
	if grep -q -F structured-dialog scripts/install.sh scripts/install.ps1; then
		echo "PS-4: an installer names structured-dialog"
		exit 1
	fi
	echo "PS-4: docs ok"
}

if [ "${1:-}" = docs ]; then
	docs
	exit 0
fi

log=$(mktemp)
trap 'rm -f "$log"' EXIT
cargo test -p zygo-plugins -p zygo-launch -p zygo --locked >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
docs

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

# blocks <source path> <prefix>: the `Running` blocks of that source path with one passed test of the prefix or more.
blocks() {
	awk -v src="$1" -v pre="$2" '
		/^ *Running / { b++; cur = ($2 == "unittests") ? $3 : $2 }
		$1 == "test" && $NF == "ok" {
			name = $2; sub(/^.*::/, "", name)
			if (index(cur, src) == 1 && index(name, pre) == 1) seen[b] = 1
		}
		END { for (k in seen) n++; print n + 0 }' "$log"
}

fail=0
check() {
	n=$(count "$1" "$2")
	if [ "$n" -eq 0 ]; then
		echo "PS-4: no $2 test passed in $1"
		fail=1
	else
		echo "PS-4: $n $2 tests passed in $1"
	fi
}
check_each() {
	n=$(blocks "$1" "$2")
	if [ "$n" -lt "$3" ]; then
		echo "PS-4: $2 tests passed in $n targets $1, not $3"
		fail=1
	else
		echo "PS-4: $2 tests passed in $n targets $1"
	fi
}
check src/lib.rs source_approval_
check tests/source_approval.rs source_approval_
check_each tests/launch_approval.rs launch_approval_ 2
exit "$fail"
