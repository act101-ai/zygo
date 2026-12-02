#!/bin/sh
# Acceptance of node PS-1 (docs/work/phase5/nodes/PS-1.md): the zygo-plugins and zygo suites, then the external source
# tests of sync_external (ignored ones included): at least 16 `external_` tests run and all pass.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT
tests=crates/zygo-plugins/tests/sync_external.rs

# An `#[ignore` in the target must give the project reason `timing: …`.
if grep -n '#\[ignore' "$tests" | grep -v '#\[ignore = "timing: '; then
	echo "PS-1: $tests has an #[ignore] without a timing reason"
	exit 1
fi

cargo test -p zygo-plugins -p zygo --locked >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"

cargo test -p zygo-plugins --locked --test sync_external -- --include-ignored >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
if grep -E '^test .* \.\.\. (FAILED|ignored)$' "$log"; then
	echo "PS-1: a test of sync_external failed or did not run"
	exit 1
fi
n=$(grep -Ec '^test external_[A-Za-z0-9_]* \.\.\. ok$' "$log" || true)
if [ "$n" -lt 16 ]; then
	echo "PS-1: $n external_ tests passed in sync_external; at least 16 must run and pass"
	exit 1
fi
echo "PS-1: $n external_ tests ran and passed"
