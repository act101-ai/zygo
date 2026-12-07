#!/bin/sh
# Acceptance of node MK-8 (docs/work/phase7/nodes/MK-8.md): the client plugin `zygo` leaves the binary and comes from
# the marketplace `zygo` as `zygo:zygo`. Builds the marketplace tree, which holds plugins/zygo/, then runs the tests of
# the node: the golden compare (with the tree), the snapshot tests mk_client_plugin, the slash parity test and the
# OpenCode tests. Each target must run one test or more. It deletes plugins/target/ and target/marketplace/ at the end,
# also after a failure. It stops at the first failure.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
cleanup() {
	rm -f "$log"
	rm -rf plugins/target target/marketplace
}
trap cleanup EXIT

sh scripts/build-marketplace.sh
for f in .claude-plugin/plugin.json skills/zygo-cli/SKILL.md commands/status.md; do
	[ -f "target/marketplace/plugins/zygo/$f" ] || {
		echo "MK-8: target/marketplace/plugins/zygo/$f is missing"
		exit 1
	}
done
grep -q '"name": "zygo"' target/marketplace/.claude-plugin/marketplace.json || {
	echo "MK-8: the marketplace manifest has no name zygo"
	exit 1
}
echo "MK-8: the marketplace tree holds plugins/zygo/"

run() { # <test target args...>: at least one test runs and none fails
	"$@" >"$log" 2>&1 || {
		cat "$log"
		exit 1
	}
	cat "$log"
	grep -Eq '^test result: ok\. [1-9][0-9]* passed' "$log" || {
		echo "MK-8: no test ran: $*"
		exit 1
	}
}

run cargo test --locked -p zygo-plugins --test embedded_golden
run cargo test --locked -p zygo-plugins --test snapshot mk_client_plugin
run cargo test --locked -p zygo --test slash_parity
run cargo test --locked -p zygo-launch --test opencode
echo "MK-8: ok"
