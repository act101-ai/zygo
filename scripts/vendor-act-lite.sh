#!/bin/sh
# Writes the copy of the act-lite plugin that the zygo marketplace delivers (D16, MK§6.2):
#   marketplace/plugins/act-lite/   the folder plugin/ of act101-ai/act-lite at <tag>, through the fixture writer
#                                   write_fixture (crates/zygo-plugins/src/builtin.rs): only the plugin parts, and
#                                   person names made neutral
#   marketplace/act-lite.pin        the tag and the commit
# Usage: sh scripts/vendor-act-lite.sh <tag>
# The tag must equal act_lite of fixtures/act-lite/languages.json (a test compares them).
# Environment: MARKETPLACE_ACT_LITE_SOURCE (a git URL or path in place of the GitHub repository), PIN_DIGESTS (a
# built pin_digests program in place of `cargo run`).
# Everything is built in a scratch folder under marketplace/ first. The copy and the pin are swapped in at the end,
# so a failure before that leaves the old copy and the old pin as they were. Exit 0: written; 1: failed; 2: usage.
set -eu
LC_ALL=C

SELF=$(CDPATH= cd -P -- "$(dirname -- "$0")/.." && pwd)
DEST=$SELF/marketplace/plugins/act-lite
PIN=$SELF/marketplace/act-lite.pin

die() {
  echo "vendor-act-lite: $1" >&2
  exit 1
}
usage() {
  echo "usage: sh scripts/vendor-act-lite.sh <tag>" >&2
  exit 2
}

[ $# -eq 1 ] || usage
TAG=$1
case $TAG in
  '' | -* | *[!A-Za-z0-9._+-]*) echo "vendor-act-lite: tag must match ^[A-Za-z0-9._+][A-Za-z0-9._+-]*\$" >&2; exit 2 ;;
esac

URL=${MARKETPLACE_ACT_LITE_SOURCE:-https://github.com/act101-ai/act-lite}
mkdir -p "$SELF/marketplace/plugins"
W=$(mktemp -d "$SELF/marketplace/.vendor.XXXXXX")
trap 'rm -rf "$W"' EXIT

git -c advice.detachedHead=false clone --quiet --branch "$TAG" -- "$URL" "$W/src" || die "clone of $TAG failed"
COMMIT=$(git -C "$W/src" rev-parse --verify --quiet "refs/tags/$TAG^{commit}") || die "$TAG is not a tag"
[ -f "$W/src/plugin/.claude-plugin/plugin.json" ] || die "$TAG has no plugin/ folder with .claude-plugin/plugin.json"

if [ -n "${PIN_DIGESTS:-}" ]; then
  "$PIN_DIGESTS" fixture "$W/src" "$W/tree" || die "pin_digests failed"
else
  "${CARGO:-cargo}" run -q --offline --manifest-path "$SELF/Cargo.toml" -p zygo-plugins --example pin_digests -- fixture "$W/src" "$W/tree" ||
    die "pin_digests failed"
fi
[ -f "$W/tree/plugin/.claude-plugin/plugin.json" ] || die "the fixture has no plugin/ folder"
printf '# Written by scripts/vendor-act-lite.sh. Do not edit.\ntag = "%s"\ncommit = "%s"\n' "$TAG" "$COMMIT" >"$W/pin"

mv "$W/tree/plugin" "$W/new"
[ ! -e "$DEST" ] || mv "$DEST" "$W/old"
mv "$W/new" "$DEST" || {
  [ ! -e "$W/old" ] || mv "$W/old" "$DEST"
  die "could not write $DEST"
}
mv "$W/pin" "$PIN"
echo "vendored act-lite $TAG $COMMIT"
