#!/bin/sh
# Acceptance of node MK-2 (docs/work/phase7/nodes/MK-2.md): the built-in marketplace is `zygo` and its pin is a build
# input. Runs the test targets of the node, then the build of zygo-config with and without a pin file, then PS-3, then
# checks that the deleted files are gone. It stops at the first failure.
set -eu
cd "$(dirname "$0")/../.."
ROOT=$(pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

# The tests of zygo-plugin-host read the plugins that scripts/build-plugins.sh builds.
[ -f target/plugins/zygo-work/zygo/plugin.wasm ] || sh scripts/build-plugins.sh

cargo test --locked -p zygo-config --test pin
cargo test --locked -p zygo-plugins --test builtin
cargo test --locked -p zygo-plugins --test snapshot --test source_approval
cargo test --locked -p zygo-launch --test plugin_delivery_store
cargo test --locked -p zygo-config --test config_layers --test builtin
cargo test --locked -p zygo-plugin-host --test rights

# ZYGO_REQUIRE_PIN=1 with no pin file must fail the build of zygo-config.
if env -u ZYGO_MARKETPLACE_PIN ZYGO_REQUIRE_PIN=1 cargo check --locked -p zygo-config >"$tmp/nopin.log" 2>&1; then
	cat "$tmp/nopin.log"
	echo "MK-2: ZYGO_REQUIRE_PIN=1 with no pin file passed the build"
	exit 1
fi
grep -q "ZYGO_REQUIRE_PIN=1" "$tmp/nopin.log" || {
	cat "$tmp/nopin.log"
	echo "MK-2: the build failed for another reason than the missing pin file"
	exit 1
}
echo "MK-2: ZYGO_REQUIRE_PIN=1 with no pin file fails the build"

# With a pin file from `pin_digests render` it must pass. The tree is the act-lite copy of marketplace/ with the
# plugins of plugins/ built by scripts/build-plugins.sh: scripts/build-marketplace.sh writes it (it uses $ZYGO_BIN
# when set, else it builds the zygo program).
MARKETPLACE_OUT="$tmp/tree" MARKETPLACE_PLUGINS="$ROOT/target/plugins" sh scripts/build-marketplace.sh >"$tmp/tree.log" 2>&1 || {
	cat "$tmp/tree.log"
	echo "MK-2: scripts/build-marketplace.sh failed"
	exit 1
}
version=$(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' Cargo.toml | head -n 1)
commit=$(printf 'mk2' | sha1sum | cut -d' ' -f1)
cargo run -q --locked -p zygo-plugins --example pin_digests -- render "$tmp/tree" "v$version" "$commit" >"$tmp/pin.toml"
ZYGO_REQUIRE_PIN=1 ZYGO_MARKETPLACE_PIN="$tmp/pin.toml" cargo check --locked -p zygo-config
echo "MK-2: ZYGO_REQUIRE_PIN=1 with a pin file passes the build"

# A bad pin file (another ref) fails the build.
sed 's/^ref = .*/ref = "v0.0.0-bad"/' "$tmp/pin.toml" >"$tmp/bad.toml"
if ZYGO_MARKETPLACE_PIN="$tmp/bad.toml" cargo check --locked -p zygo-config >"$tmp/bad.log" 2>&1; then
	echo "MK-2: a pin file with another ref passed the build"
	exit 1
fi
echo "MK-2: a pin file with another ref fails the build"

# Put the build of zygo-config back to its no-pin state for the next runs.
cargo check --locked -p zygo-config

sh scripts/accept/PS-3.sh

for f in crates/zygo-plugins/data/act101-approved.toml fixtures/act101-marketplace scripts/pin-builtin-marketplace.sh; do
	if [ -e "$ROOT/$f" ]; then
		echo "MK-2: $f exists"
		exit 1
	fi
done
echo "MK-2: ok"
