#!/bin/sh
# Acceptance of node QH-7 (docs/work/quota-hud/nodes/QH-7.md): the `zygo doctor` preview shows the quota block, and
# `spend` is not shown in the sample (D13). The preview loads the whole default set, so the script builds it after `zygo-hud`.
set -eu
cd "$(dirname "$0")/../.."

sh scripts/build-plugins.sh zygo-hud
sh scripts/build-plugins.sh
out=$(cargo test --locked -p zygo-hooks --lib preview_ 2>&1) || { printf '%s\n' "$out"; exit 1; }
printf '%s\n' "$out"
printf '%s\n' "$out" | grep -Eq 'test result: ok\. [1-9][0-9]* passed'
