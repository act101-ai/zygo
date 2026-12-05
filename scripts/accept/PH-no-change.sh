#!/bin/sh
# The no-change proof of a module move (plugin host design PH§6.13, D25; host contract design HC§6.10): after a node
# moves modules out of the binary into plugins of the default set, the no-change set of HC§6.10 passes against the
# plugins built from plugins/, and no moved module is in Module::ALL.
#
# Usage: sh scripts/accept/PH-no-change.sh <id> [<id> ...]
#   <id>  a moved module id (for example compact_tool, or mail: the plugin zygo-mail, PH-21). The run fails when an
#         id is a module of Module::ALL. An id
#         that names no module passes that check and names a part of a module that stays: statusline-segments (the
#         line 1 segments of statusline, PH-18) and results-filters (the shaping filters of results, PH-20) each have
#         their own check in crates/zygo-core/tests/moved_modules.rs.
#
# In this order: the plugin build (sh scripts/build-plugins.sh, into target/plugins), the Module::ALL check
# (crates/zygo-core/tests/moved_modules.rs with ZYGO_MOVED_MODULES), then each test target of the no-change set, one
# cargo call for each crate. The tests that need the default set get it from target/plugins through
# zygo_plugins::testing (default_set_marketplace, install_default_set). Each step runs; the exit is 1 when one failed.
# HC§6.10 names crates/zygo-proxy/tests/passthrough.rs; that target is now claude_kind.rs (commit 99398864).
# Exit 0: each step passed; 1: a step failed; 2: usage.
set -u
cd "$(dirname "$0")/../.."

if [ "$#" -eq 0 ]; then
    printf '%s\n' "PH-no-change: name at least one moved module id" "usage: sh scripts/accept/PH-no-change.sh <id> [<id> ...]" >&2
    exit 2
fi
for id in "$@"; do
    case $id in
        '' | *[!a-z0-9_-]*)
            printf 'PH-no-change: bad module id: %s\n' "$id" >&2
            exit 2
            ;;
    esac
done

ZYGO_PLUGINS_DIR="$(pwd)/target/plugins"
export ZYGO_PLUGINS_DIR
failed=""

step() {
    name=$1
    shift
    printf 'PH-no-change: %s\n' "$name" >&2
    "$@" || failed="$failed
  $name"
}

if ! sh scripts/build-plugins.sh; then
    printf 'PH-no-change: the plugin build failed\n' >&2
    exit 1
fi
step "not in Module::ALL: $*" env ZYGO_MOVED_MODULES="$*" cargo test --locked -p zygo-core --test moved_modules

# The no-change set of HC§6.10, one line for each crate.
step zygo-mcp cargo test --locked --no-fail-fast -p zygo-mcp --test tools_list_golden --test readbacks --test work_verdict --test mail_tools --test mcp_server
step zygo cargo test --locked --no-fail-fast -p zygo --test mcp_stdio --test help_golden --test cli_surface --test slash_parity --test usage_doctor --test definition_doctor --test definition_surfaces
# The mail CLI of the moved module mail (PH-21): zygo mail ls|read|send through the verb of zygo-mail.
step zygo-mail-cli cargo test --locked --no-fail-fast -p zygo --test mail_cli
step zygo-launch cargo test --locked --no-fail-fast -p zygo-launch --test claude_code --test opencode
step zygo-plugins cargo test --locked --no-fail-fast -p zygo-plugins --test embedded_golden --test snapshot
step zygo-hooks cargo test --locked --no-fail-fast -p zygo-hooks --test session_text --test subagent_text --test hook_render_sites --test hook_render --test reinject --test statusline_render --test shaping
step zygo-config cargo test --locked --no-fail-fast -p zygo-config --test config_layers --test profile --test loadout_gate
step zygo-usage cargo test --locked --no-fail-fast -p zygo-usage --test savings --test report_snapshot
step zygo-work cargo test --locked --no-fail-fast -p zygo-work --test guards --test policy
step zygo-proxy cargo test --locked --no-fail-fast -p zygo-proxy --test claude_kind

if [ -n "$failed" ]; then
    printf 'PH-no-change: failed:%s\n' "$failed" >&2
    exit 1
fi
printf 'PH-no-change: pass (%s)\n' "$*" >&2
