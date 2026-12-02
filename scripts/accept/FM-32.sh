#!/bin/sh
# Acceptance of node FM-32 (docs/work/phase5/nodes/FM-32.md): the base-spec text follows the code, one row of the
# table of feature modules design FM§12 at a time. In this order, and it stops at the first failure: the premise
# check, the forbidden content scan, the conformance tests; then, for each row of FM§12, one fixed string that the
# changed text of that row holds, in the spec file of that row. The first argument of `row` is the row (its first
# cell in FM§12). The script fails when a row of FM§12 has no `row` line. With the argument `rows`, only the last
# part runs (the revert proofs of the plan).
set -eu
cd "$(dirname "$0")/../.."

FM=docs/specs/2026-12-01-feature-modules-design.md
HC=docs/specs/2026-11-30-host-contract-design.md
SL=docs/specs/2026-11-30-status-line-design.md
K=docs/specs/2026-11-25-client-model-design.md
Z=docs/specs/2026-11-18-zygo-design.md
W=docs/specs/2026-11-20-workspaces-design.md
R=docs/roadmap/phase-5.md

if [ "${1:-}" != rows ]; then
	sh scripts/check-premises.sh
	cargo test --locked -p zygo-scan --test forbidden_content
	cargo test --locked -p zygo-core --test conformance
fi

seen=$(mktemp)
trap 'rm -f "$seen" "$seen.fm"' EXIT
bad=0

row() {
	printf '%s\n' "$1" >>"$seen"
	grep -q -F -- "$3" "$2" || {
		printf 'FM-32: row "%s": "%s" is not in %s\n' "$1" "$3" "$2"
		bad=1
	}
}

row 'HC§6.2' "$HC" 'pub struct ToolDecl'
row 'HC-G2, HC§6.3' "$HC" 'FM-D18'
row 'HC§6.9' "$HC" 'FM-D17'
row 'HC§6.10' "$HC" 'crates/zygo-work/tests/guards.rs'
row 'HC§11 item 5, item 8' "$HC" '`Module::ALL` holds the ten modules of FM§6.1'
row 'SL§6.1, SL§6.7, SL§6.8, SL-D11' "$SL" 'FM-D2'
row 'K§6.1.2 concern 5' "$K" 'mcp_tool'
row 'K§6.2.2; §8.1 of the base spec' "$K" 'A-23 Slash verbs'
row 'K§6.2.2; §8.1 of the base spec' "$Z" '| A-23 | Slash verbs |'
row '§13.2 (`docs/specs/2026-11-18-zygo-design.md:669`)' "$Z" 'SOURCES'
row '§15.4 (`:791`)' "$Z" 'features_ok'
row '§17.1' "$Z" 'VerbDecl'
row 'W§13 (`docs/specs/2026-11-20-workspaces-design.md:587`)' "$W" 'mux::open'
# Present before FM-32 (first premise of the contract): the roadmap text of FM-D12.
row 'Roadmap P5-10, P5-22, P5-28' "$R" 'The source contract gets no "progress" method (FM-D12)'

# Each row of the table of FM§12 has a `row` line above.
awk '/^## 12\. Base-spec changes/{f=1;next} /^## 13\. /{f=0} f && /^\| / && !/^\| Spec \|/' "$FM" |
	sed 's/^| \([^|]*\) |.*/\1/' >"$seen.fm"
while IFS= read -r cell; do
	grep -q -x -F -- "$cell" "$seen" || {
		printf 'FM-32: row "%s" of FM§12 has no line in this script\n' "$cell"
		bad=1
	}
done <"$seen.fm"
exit "$bad"
