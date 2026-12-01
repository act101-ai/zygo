#!/bin/sh
# Acceptance of node WS-3 (docs/work/phase5/nodes/WS-3.md): the CI test of the PW18 record, then the premise check.
set -eu
cd "$(dirname "$0")/../.."
cargo test -p zygo-workspace --test slice_premise --locked
sh scripts/check-premises.sh
