#!/bin/sh
# Acceptance of node QH-9 (docs/work/quota-hud/nodes/QH-9.md): the records of the live runs of the gauge (PQ1
# `live_gauge`, PQ2 `through_proxy` and `live_gauge`) agree with the rows of docs/premises.md. The live run is
# scripts/premises/live-quota-hud.sh (by hand); this script reads the records only.
set -eu
cd "$(dirname "$0")/../.."

cargo test --locked -p zygo-proxy --test codex_premise pq2_
cargo test --locked -p zygo-hooks --test quota_premise
sh scripts/check-premises.sh
