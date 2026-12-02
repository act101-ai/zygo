#!/bin/sh
# Acceptance of node OC-12 (docs/work/phase5/nodes/OC-12.md): the OpenCode subcommand walk reads a name of
# SUBCOMMANDS after an unknown flag, or after a flag that is not a root value flag of OpenCode 2.4.3, as the
# subcommand (fixtures/opencode/live/oc-parse.txt P7), so the V§6.1.3 refusal holds. Exact test targets only: no
# package-wide run. No test runs a real opencode.
set -eu
cd "$(dirname "$0")/../.."

# run <n> <cargo test arguments>: the target passes, with exactly <n> tests
run() {
	n=$1
	shift
	if ! out=$(cargo test --locked "$@" 2>&1); then
		printf '%s\n' "$out"
		echo "OC-12: failed: cargo test $*"
		exit 1
	fi
	case "$out" in
	*"test result: ok. $n passed"*) ;;
	*)
		printf '%s\n' "$out"
		echo "OC-12: expected $n passed tests: cargo test $*"
		exit 1
		;;
	esac
}

run 8 -p zygo-core --test client_args -- --exact \
	oc12_walk_a_subcommand_word_after_a_non_root_flag_is_the_subcommand \
	oc12_walk_a_root_value_flag_keeps_its_value \
	oc12_is_print_follows_the_walk \
	oc12_root_value_flags_follow_the_pinned_root_help \
	oc2_cli_root_booleans_do_not_hide_the_subcommand \
	oc2_path_subcommand_is_a_name_of_the_table \
	oc2_path_command_path_gives_each_word_with_its_index \
	subcommand_and_events_off_follow_each_client
run 8 -p zygo-launch --test opencode -- --exact \
	oc12_a_flag_without_a_root_value_does_not_bypass_the_refusal \
	oc12_run_after_an_unknown_flag_gets_the_run_places \
	oc2_cli_a_root_boolean_does_not_bypass_the_refusal \
	oc2_path_refusal_lines \
	oc2_cli_tui_pick_model_goes_into_the_inline_config \
	oc2_cli_tui_pick_agent_sets_default_agent \
	yolo_user_flags_before_run \
	oc2_cli_yolo_places_auto_for_the_tui_and_run_only
run 4 -p zygo-launch --test stub_launch -- --exact \
	oc12_a_word_after_a_non_root_flag_is_refused_and_the_agent_does_not_start \
	agent_session_args_go_before_the_users_args_and_after_opencode_run \
	oc2_path_refused_launch_exits_2_and_the_agent_does_not_start \
	oc2_cli_tui_pick_reaches_the_child
run 3 -p zygo-workspace --test args -- --exact \
	oc2_cli_subcommand_follows_the_root_booleans_of_2_4_3 \
	filter_and_opencode_subcommand_share_one_value_rule \
	an_unlisted_opencode_flag_keeps_its_value
run 4 -p zygo-workspace --test args_spec -- --exact \
	oc12_session_args_follow_run_after_an_unknown_flag \
	subcommand_reads_the_descriptor \
	session_args_at_reads_the_descriptor \
	oc2_cli_session_args_at_follows_run_and_mini

# the spec text (V§6.1.3 note and the change-log line)
SPEC=docs/specs/2026-11-30-opencode-2-design.md
grep -q -F '*(Note 2026-12-02, node OC-12' "$SPEC" || {
	echo "OC-12: $SPEC has no V§6.1.3 note of OC-12"
	exit 1
}
grep -q -F -e '- 2026-12-02 (OC-12' "$SPEC" || {
	echo "OC-12: $SPEC has no change-log line of OC-12"
	exit 1
}
echo "OC-12: ok"
