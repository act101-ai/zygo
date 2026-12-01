#!/bin/sh
# Acceptance of node EN-5 (docs/work/phase5/nodes/EN-5.md): the E§11 step 7 tests, then the tools/list golden test of HC-1.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT

cargo test -p zygo-workspace -p zygo-mcp -p zygo --locked -- enlist_wake_ enlist_after_send_ enlist_mail_ enlist_cli_send_ >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
# Each name of E§11 step 7 must run and pass in its test target; an ignored test of the 4 groups is a fail.
awk '
BEGIN {
	want["enlist_wake_of_a_direct_member_is_no_pane_with_no_tmux_call_and_no_log_line"] = "mail_wake"
	want["enlist_after_send_queues_no_retry_for_a_direct_member"] = "mail_wake"
	want["enlist_mail_tool_text_for_a_direct_member_promises_no_wake"] = "mail_tools"
	want["enlist_mail_send_tool_gives_wake_none_for_a_direct_member"] = "mail_tools"
	want["enlist_mail_tools_are_listed_for_a_direct_member"] = "mail_tools"
	want["enlist_cli_send_line_says_no_wake_for_a_direct_member"] = "mail_cli"
	want["enlist_cli_send_line_for_a_pane_member_is_as_before"] = "mail_cli"
	bad = 0
}
/^ *Running / {
	target = ""
	if (match($0, /Running tests\/[A-Za-z0-9_]+\.rs/)) {
		target = substr($0, RSTART + 14, RLENGTH - 17)
	}
	next
}
/^test .* \.\.\. / {
	name = $2
	sub(/^unix::/, "", name)
	if (name !~ /^enlist_(wake_|after_send_|mail_|cli_send_)/) next
	if ($0 ~ /\.\.\. ignored/) {
		printf "EN-5: %s is ignored\n", name
		bad = 1
		next
	}
	if ($NF == "ok" && (name in want) && want[name] == target) ok[name] = 1
}
END {
	for (n in want) {
		if (!(n in ok)) {
			printf "EN-5: %s did not run and pass in %s\n", n, want[n]
			bad = 1
		}
	}
	exit bad
}
' "$log"

cargo test --locked -p zygo-mcp --test tools_list_golden >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
grep -q '^test tools_list_matches_the_goldens \.\.\. ok$' "$log" || {
	echo "EN-5: tools_list_matches_the_goldens did not run"
	exit 1
}
