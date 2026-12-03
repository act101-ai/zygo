#!/bin/sh
# Acceptance of node SL-19 (docs/work/phase5/nodes/SL-19.md): PR #391 (HUD OP15, merge 11bb38ae) is an ancestor of
# HEAD, the specs hold the OP15 text, then the exact test targets of the conflicted and changed test files: one cargo
# call for each target with the named tests; it stops at the first failure. Each call must pass one test or more;
# 0 tests in a call is a fail. With the argument `docs`: the ancestor check and the spec checks only.
set -eu
cd "$(dirname "$0")/../.."

git merge-base --is-ancestor 11bb38ae420b9c64837658475025def0b9060869 HEAD || {
	echo "SL-19: 11bb38ae is not an ancestor of HEAD"
	exit 1
}

# has <file> <text>: the file holds the text.
has() {
	grep -q -F -- "$2" "$1" || {
		echo "SL-19: $1 does not hold: $2"
		exit 1
	}
}
has docs/specs/2026-11-21-statusline-hud-design.md '| OP15 | (2026-12-02) (1) A session that `zygo up` did not start'
has docs/specs/2026-11-21-statusline-hud-design.md '(nf-cod-terminal_tmux) | U+EBC8 | `▣` | U+25A3 |'
has docs/specs/2026-11-21-statusline-hud-design.md '| Ctx | `󰍛` (nf-md-memory) | U+F035B | `◔` | U+25D4 |'
has docs/specs/2026-11-22-workspace-mail-design.md '`✉ <n>` in both sets (plain set changed by HUD OP15, 2026-12-02)'
has docs/specs/2026-11-24-session-runtime-design.md 'Plain set: `◷ <form>` (plain set changed by HUD OP15, 2026-12-02)'
has docs/specs/2026-11-30-status-line-design.md '2026-12-02 (SL-19, D100; HUD OP15, operator)'
echo "SL-19: ancestor and spec text ok"
if [ "${1:-}" = docs ]; then
	exit 0
fi

log=$(mktemp)
trap 'rm -f "$log"' EXIT

# run <label> <cargo test arguments>: one call; the passed count comes from its `test result:` line.
run() {
	label=$1
	shift
	cargo test --locked "$@" >"$log" 2>&1 || {
		cat "$log"
		echo "SL-19: $label failed"
		exit 1
	}
	n=$(awk '/^test result: ok\./ { s += $4 } END { print s + 0 }' "$log")
	if [ "$n" -eq 0 ]; then
		cat "$log"
		echo "SL-19: $label ran no test"
		exit 1
	fi
	echo "SL-19: $label: $n passed"
}

run statusline_render -p zygo-hooks --test statusline_render -- h14_ the_glyph_table_names_each_icon_of_a_set \
	tokens_spend_cache_trimmed failure_markers_and_stale_dimming workspace_phase member_mail mail_count_forms run_time_ \
	update_segment_ client_update_segment_ twoline_ layout_ slcolor_ slset_ line2_
run statusline_phase -p zygo-hooks --test statusline_phase enlist_hud_hides_the_phase_and_shows_name_and_mail_for_a_direct_member
run statusline_model_switch -p zygo-hooks --test statusline_model_switch -- \
	switch_in_passthrough_shows_the_stdin_model_and_its_catalog_window stdin_id_not_in_the_catalog_shows_with_no_window \
	passthrough_before_the_first_request_shows_the_stdin_model catalog_row_is_matched_by_upstream_model_on_the_dialect \
	long_ids_with_the_same_served_cut_take_the_catalog_path window_comes_from_the_id_row_when_its_upstream_name_differs \
	window_comes_from_the_id_row_when_it_is_on_another_dialect_only
run render_unit -p zygo-hooks --lib pinned_segment_in_a_drop_list_is_never_removed
run usage_doctor -p zygo --test usage_doctor h14_32_doctor_
run statusline_data -p zygo-hooks --test statusline_data h14_34_view_with_the_default_style_renders_compact
run compact_cmd -p zygo --test compact_cmd statusline_without_a_session_dir_prints_nothing
