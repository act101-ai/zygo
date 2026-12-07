#!/bin/sh
# Acceptance of node MK-5 (docs/work/phase7/nodes/MK-5.md): the release flow. The publish script against a local bare
# repository, the workflow and scope tests, and no read of ACT101_TOKEN in .github. It stops at the first failure.
set -eu
cd "$(dirname "$0")/../.."

sh scripts/test-publish-marketplace.sh
python3 -m unittest discover -s scripts/ci -p 'workflow_test.py'
python3 -m unittest discover -s scripts/ci -p 'scope_test.py'
if rg -n 'ACT101_TOKEN|act101-ai/act101' .github; then
	echo "MK-5: .github still names ACT101_TOKEN or act101-ai/act101"
	exit 1
fi
echo "MK-5: ok"
