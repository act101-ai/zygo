#!/bin/sh
# Acceptance of node MK-4 (docs/work/phase7/nodes/MK-4.md): with act101 installed, a session gets no act-lite; zygo
# delivers and enables no act101 plugin. Runs the mk_nav tests of zygo-plugins and zygo-launch, checks that each row of
# the MK§6.6 rule has its passing tests (Claude Code: _cc; OpenCode, where the row applies: _oc), then NP-1 and the
# install-script tests. No test needs the program `act` (NP-C4). It stops at the first failure.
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

# The tests of zygo-hooks read the plugins that scripts/build-plugins.sh builds.
[ -f target/plugins/zygo-work/zygo/plugin.wasm ] || sh scripts/build-plugins.sh

: >"$log.all"
trap 'rm -f "$log" "$log.all"' EXIT
run cargo test --locked -p zygo-plugins --test snapshot mk_nav
cat "$log" >>"$log.all"
run cargo test --locked -p zygo-launch --test launch_plugin_lines mk_nav
cat "$log" >>"$log.all"

# Each row has one passing test for Claude Code, and for OpenCode where the row applies. A test of a row is named
# mk_nav_<row>_..._cc or mk_nav_<row>_..._oc. The rows: user (case 1), user_unusable (choice line B), own (case 2),
# own_and_unusable, none, act_program (the program `act` alone), own_file (the file reader).
bad=0
need() { # <name part> <suffix>
	grep -Eq "^test mk_nav_$1.*_$2 \.\.\. ok\$" "$log.all" || {
		echo "MK-4: no passing mk_nav_$1..._$2 test"
		bad=1
	}
}
for row in user_act101 user_unusable own_act101 own_and_unusable none act_program own_file; do need "$row" cc; done
for row in user_act101 user_unusable own_act101 none act_program; do need "$row" oc; done
grep -Eq '^test .*mk_nav.* \.\.\. (FAILED|ignored)' "$log.all" && {
	echo "MK-4: an mk_nav test failed or is ignored"
	bad=1
}
[ "$bad" -eq 0 ] || exit 1
echo "MK-4: every row has its tests"

sh scripts/accept/NP-1.sh
sh scripts/test-install.sh
