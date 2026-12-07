#!/bin/sh
# Acceptance of node MK-7: the premises table, the conformance test and the content scan pass, and the docs name no removed file.
set -u
cd "$(dirname "$0")/../.." || exit 1
sh scripts/check-premises.sh || exit 1
cargo test --locked -p zygo-core --test conformance || exit 1
cargo test --locked -p zygo-scan --test forbidden_content || exit 1
if rg -n 'pin-builtin-marketplace|act101-approved|fixtures/act101-marketplace' CLAUDE.md docs/premises.md docs/live-checks.md; then
	echo "MK-7: a doc names a removed file"
	exit 1
fi
echo "MK-7: ok"
