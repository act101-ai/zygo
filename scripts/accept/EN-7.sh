#!/bin/sh
# Acceptance of node EN-7 (docs/work/phase5/nodes/EN-7.md): the E§11 step 8 tests (ignored ones included), then the
# whole zygo-workspace suite.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT

# An `#[ignore` within the 3 lines before `fn enlist_` must give the project reason `timing: …`.
for f in crates/zygo-workspace/tests/up.rs crates/zygo-workspace/tests/down.rs crates/zygo-workspace/tests/admin.rs \
	crates/zygo-workspace/tests/snapshot.rs crates/zygo-workspace/tests/enlist.rs; do
	awk -v file="$f" '
	{ l[NR] = $0 }
	/^fn enlist_/ {
		for (i = NR - 3; i < NR; i++) {
			if (i > 0 && l[i] ~ /#\[ignore/ && l[i] !~ /= "timing: /) {
				name = $2
				sub(/\(.*/, "", name)
				printf "EN-7: %s:%d: %s is ignored without a timing reason\n", file, i, name
				bad = 1
			}
		}
	}
	END { exit bad }
	' "$f"
done

cargo test -p zygo-workspace --locked enlist_ -- --include-ignored >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
if grep -q 'tmux tests skipped' "$log"; then
	echo "EN-7: tmux tests skipped; the step 8 tests need tmux"
	exit 1
fi
# Each name of E§11 step 8 must run and pass in its test target.
awk '
BEGIN {
	want["enlist_up_refuses_a_loadout_name_that_a_direct_record_has"] = "up"
	want["enlist_up_with_a_live_direct_member_is_not_unreachable"] = "up"
	want["enlist_attach_to_an_enlisted_workspace_says_down"] = "up"
	want["enlist_up_prints_no_detached_line_for_a_direct_record"] = "up"
	want["enlist_up_builds_the_loadout_on_an_enlisted_state_and_keeps_direct_records"] = "up"
	want["enlist_up_removes_auto_enlisted"] = "up"
	want["enlist_up_reset_keeps_direct_records"] = "up"
	want["enlist_up_restore_keeps_direct_records_and_makes_no_pane_for_them"] = "up"
	want["enlist_down_does_not_drain_save_or_signal_a_direct_member"] = "down"
	want["enlist_down_prints_the_outside_tmux_line"] = "down"
	want["enlist_down_with_no_tmux_session_and_a_live_direct_member_says_not_running"] = "down"
	want["enlist_down_still_stops_a_hand_started_pane_member"] = "down"
	want["enlist_repair_of_stopping_passes_over_a_live_direct_member"] = "down"
	want["enlist_snapshot_keeps_direct_records_and_gives_no_pane_their_key"] = "snapshot"
	want["enlist_ls_row_of_an_enlisted_workspace"] = "admin"
	want["enlist_workspace_status_marks_a_direct_member"] = "admin"
	want["enlist_forget_refuses_while_a_direct_member_is_live"] = "admin"
	want["enlist_forget_pane_removes_an_ended_direct_record"] = "admin"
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
	if ($NF == "ok" && (name in want) && want[name] == target) ok[name] = 1
}
END {
	n = 0
	for (k in want) {
		n++
		if (!(k in ok)) {
			printf "EN-7: %s did not run and pass in %s\n", k, want[k]
			bad = 1
		}
	}
	if (!bad) printf "EN-7: the %d tests of E§11 step 8 ran and passed\n", n
	exit bad
}
' "$log"

cargo test -p zygo-workspace --locked >"$log" 2>&1 || {
	cat "$log"
	exit 1
}
cat "$log"
