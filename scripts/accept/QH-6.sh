#!/bin/sh
# Acceptance of node QH-6 (docs/work/quota-hud/nodes/QH-6.md): the plugin `zygo-hud` draws the segments `quota` and
# `quota.reset`; the frame couples `quota.reset` to `quota`; stale data dims the `codex` gauge only. The render tests
# load the whole default set, so the script builds it after `zygo-hud`.
set -eu
cd "$(dirname "$0")/../.."

sh scripts/build-plugins.sh zygo-hud
cargo test --manifest-path plugins/Cargo.toml --locked -p zygo-hud quota
sh scripts/build-plugins.sh
cargo test --locked -p zygo-hooks --test statusline_render quota_
