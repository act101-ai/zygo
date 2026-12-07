#!/bin/sh
# Acceptance of node QH-3 (docs/work/quota-hud/nodes/QH-3.md): the segments `quota` and `quota.reset` are declared in
# the frame table, the plugin manifest, the default layout, the drop order and the `SEGMENTS` table.
set -eu
cd "$(dirname "$0")/../.."

cargo test --locked -p zygo-core --test module_segments segreg_
cargo test --locked -p zygo-core --test moved_modules the_hud_manifest_declares_the_segments_the_frame_keeps
sh scripts/build-plugins.sh zygo-hud
cargo test --locked -p zygo-hooks --test statusline_render segreg_table_has_one_row_per_declared_segment
