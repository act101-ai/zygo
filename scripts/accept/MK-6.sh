#!/bin/sh
# Acceptance of node MK-6 (docs/work/phase7/nodes/MK-6.md): the record of premise MK-P1. The recorded asset parses and
# holds its digests, then the marketplace tag names the recorded commit, and this commit is the `commit` of the asset.
set -eu
cd "$(dirname "$0")/../.."

cargo test --locked -p zygo-config --test release_pin

dir=fixtures/zygo-marketplace
tag=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["zygo_tag"])' "$dir/MK-P1.json")
want=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["marketplace_commit"])' "$dir/MK-P1.json")
repo=$(python3 -I -c 'import json,sys;print(json.load(open(sys.argv[1]))["marketplace_repository"])' "$dir/MK-P1.json")
pinned=$(sed -n 's/^commit = "\(.*\)"$/\1/p' "$dir/marketplace-pin.toml")

got=$(git ls-remote --tags "$repo" "refs/tags/$tag" | awk '{print $1}')
if [ -z "$got" ] || [ "$got" != "$want" ]; then
	echo "MK-6: tag $tag of $repo is '$got', recorded '$want'"
	exit 1
fi
if [ "$pinned" != "$want" ]; then
	echo "MK-6: the asset commit '$pinned' is not the recorded commit '$want'"
	exit 1
fi
echo "MK-6: ok ($tag -> $want)"
