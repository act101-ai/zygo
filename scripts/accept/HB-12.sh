#!/bin/sh
# Acceptance of node HB-12 (docs/work/phase7/nodes/HB-12.md): each workspace package has version 0.6.7, and the binary reports it.
set -eu
cd "$(dirname "$0")/../.."
want=0.6.7
meta=$(cargo metadata --locked --format-version 1 --no-deps)
bad=$(printf '%s' "$meta" | python3 -I -c '
import json, sys
want = sys.argv[1]
for p in json.load(sys.stdin)["packages"]:
    if p["version"] != want:
        print(p["name"] + " " + p["version"])
' "$want")
if [ -n "$bad" ]; then
    echo "HB-12: workspace packages not at $want:" >&2
    echo "$bad" >&2
    exit 1
fi
out=$(cargo run --locked -q -p zygo -- --version)
case "$out" in
*"$want"*) ;;
*)
    echo "HB-12: zygo --version reports '$out', want $want" >&2
    exit 1
    ;;
esac
echo "HB-12: ok ($out)"
