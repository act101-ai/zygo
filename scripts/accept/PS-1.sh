#!/bin/sh
# Acceptance of node PS-1 (docs/work/phase5/nodes/PS-1.md): the zygo-plugins and zygo suites, then the external source
# tests of sync_external (ignored ones included): at least 16 `external_` tests run and all pass.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT
tests=crates/zygo-plugins/tests/sync_external.rs

# An `#[ignore` in the target must give the project reason `timing: …` or `network: …` (the `live_` tests, PS-2).
if grep -n '#\[ignore' "$tests" | grep -v -e '#\[ignore = "timing: ' -e '#\[ignore = "network: '; then
	echo "PS-1: $tests has an #[ignore] without a timing or network reason"
	exit 1
fi

cargo test -p zygo-plugins -p zygo --locked >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"

# The three `add` tests of an external plugin (timing tests, so ignored above), by exact name.
cargo test -p zygo-plugins -p zygo --locked --test marketplace --lib -- --include-ignored --exact \
	adding::an_external_plugin_is_listed_and_enable_all_leaves_it_out \
	adding::an_enable_name_with_an_external_source_is_refused_and_nothing_is_written \
	cmd::marketplace::tests::add_lists_an_external_plugin_and_refuses_to_enable_it >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
n=$(grep -Ec '^test (adding::an_external_plugin_is_listed_and_enable_all_leaves_it_out|adding::an_enable_name_with_an_external_source_is_refused_and_nothing_is_written|cmd::marketplace::tests::add_lists_an_external_plugin_and_refuses_to_enable_it) \.\.\. ok$' "$log" || true)
if [ "$n" -ne 3 ]; then
	echo "PS-1: $n of the 3 add tests ran and passed"
	exit 1
fi

# The `live_` tests reach GitHub; they run only by name, never here.
cargo test -p zygo-plugins --locked --test sync_external -- --include-ignored --skip live_ >"$log" 2>&1 || {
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
