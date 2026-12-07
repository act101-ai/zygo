#!/bin/sh
# Acceptance of node MK-3 (docs/work/phase7/nodes/MK-3.md): a config, an approvals file and a store of zygo 0.6.6 keep
# each feature after the upgrade (MK§11 items 1 to 11). Runs the three test targets of the node, then checks that for
# each item one test or more named `mk_upgrade_<item>_...` ran and passed. An ignored or failed `mk_upgrade_` test is
# a failure. Stops at the first failure.
set -eu
cd "$(dirname "$0")/../.."
log=$(mktemp)
trap 'rm -f "$log"' EXIT

# `zygo doctor` and the launch of the binary tests read the plugins that scripts/build-plugins.sh builds.
[ -f target/plugins/zygo-work/zygo/plugin.wasm ] || sh scripts/build-plugins.sh

run() {
	"$@" >"$log.one" 2>&1 || {
		cat "$log.one"
		rm -f "$log.one"
		exit 1
	}
	cat "$log.one" | tee -a "$log"
	rm -f "$log.one"
}

: >"$log"
run cargo test --locked -p zygo-config --test legacy_ids
run cargo test --locked -p zygo-plugins --test migrate
run cargo test --locked -p zygo --test legacy_upgrade

awk '
BEGIN {
	bad = 0
}
/^test .* \.\.\. / {
	name = $2
	if (name !~ /^mk_upgrade_[0-9]+_/) next
	if ($0 ~ /\.\.\. ignored/ || $NF == "FAILED") {
		printf "MK-3: %s did not pass\n", name
		bad = 1
		next
	}
	if ($NF == "ok") {
		item = name
		sub(/^mk_upgrade_/, "", item)
		sub(/_.*/, "", item)
		ok[item] = 1
	}
}
END {
	for (i = 1; i <= 11; i++) {
		if (!(i in ok)) {
			printf "MK-3: MK§11 item %d has no mk_upgrade_%d_ test that ran and passed\n", i, i
			bad = 1
		}
	}
	exit bad
}
' "$log"
echo "MK-3: items 1 to 11 each have a passing mk_upgrade_ test"
