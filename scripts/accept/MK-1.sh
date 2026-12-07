#!/bin/sh
# Acceptance of node MK-1 (docs/work/phase7/nodes/MK-1.md): the marketplace tree script and its tests, then the
# scope tests. Deletes plugins/target/ and target/marketplace/ at the end, also after a failure.
set -eu
cd "$(dirname "$0")/../.."
trap 'rm -rf plugins/target target/marketplace' EXIT
sh scripts/test-build-marketplace.sh
python3 -m unittest discover -s scripts/ci -p 'scope_test.py'
