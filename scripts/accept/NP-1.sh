#!/bin/sh
# Acceptance of node NP-1 (docs/work/phase5/nodes/NP-1.md): the np_nav tests (NP§13 items 1 to 6), the navigation call
# test of today, the store delivery tests, the premise check and the conformance tests (NP§13 item 17). Stops at the
# first failure.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT

run() {
	"$@" >"$log" 2>&1 || {
		cat "$log"
		exit 1
	}
	cat "$log"
}

# (a) The np_nav tests: six or more run and pass, one or more for each of NP§13 items 1 to 6; an ignored or failed
# np_nav test is a failure.
run cargo test --locked -p zygo-core -p zygo-hooks -p zygo-work -p zygo-launch np_nav
awk '
BEGIN {
	want["np_nav_act101_tool_names"] = 1
	want["np_nav_sentence_names_act101"] = 2
	want["np_nav_view_navigation_plugin_round_trips"] = 3
	want["np_nav_act101_store_names_act101"] = 4
	want["np_nav_act_lite_store_names_act_lite"] = 5
	want["np_nav_guard_with_an_act101_view_denies_then_permits_after_skeleton"] = 6
	bad = 0
	n = 0
}
/^test .* \.\.\. / {
	name = $2
	if (name !~ /np_nav/) next
	if ($0 ~ /\.\.\. ignored/ || $NF == "FAILED") {
		printf "NP-1: %s did not pass\n", name
		bad = 1
		next
	}
	if ($NF == "ok") {
		n++
		ok[name] = 1
	}
}
END {
	if (n < 6) {
		printf "NP-1: %d np_nav tests passed; 6 or more must run\n", n
		bad = 1
	}
	for (t in want) {
		if (!(t in ok)) {
			printf "NP-1: %s (NP§13 item %d) did not run and pass\n", t, want[t]
			bad = 1
		}
	}
	exit bad
}
' "$log"

# (b) The navigation call cases of today.
run cargo test --locked -p zygo-work --test nav_client navigation_reads_the_client_tool_names
grep -q '^test navigation_reads_the_client_tool_names \.\.\. ok$' "$log" || {
	echo "NP-1: navigation_reads_the_client_tool_names did not run"
	exit 1
}

# (c) The store delivery tests; the four tests of today must be among them.
run cargo test --locked -p zygo-launch --test plugin_delivery_store
for t in claude_code_delivers_the_base_snapshot_and_turns_navigation_on \
	claude_code_without_act_lite_on_path_delivers_the_base_snapshot_without_navigation \
	opencode_delivers_the_base_store_plugins_and_turns_navigation_on \
	opencode_without_act_lite_on_path_delivers_the_base_store_plugins_without_navigation; do
	grep -q "^test $t \.\.\. ok\$" "$log" || {
		echo "NP-1: $t did not run and pass"
		exit 1
	}
done

# (d), (e) NP§13 item 17: the base-spec rows keep the premise check and the conformance tests green.
sh scripts/check-premises.sh
run cargo test --locked -p zygo-core --test conformance
