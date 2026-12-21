#!/bin/sh
# Writes the zygo marketplace tree (MK§6.3, D15) to target/marketplace/:
#   README.md, LICENSE                 from marketplace/
#   plugins/zygo/                      the client plugin zygo (MK§6.7): the commands and the skill of the binary, written by
#                                      `cargo run -p zygo-plugins --example client_plugin`
#   plugins/<name>/                    one for each folder of target/plugins/ (scripts/build-plugins.sh)
#   .claude-plugin/marketplace.json    marketplace/marketplace.head.json, then one entry for each plugin folder; all
#                                      entries in name order; the description and the version of a built entry come
#                                      from its .claude-plugin/plugin.json
# Then it runs the marketplace check of `zygo plugin check` on the tree; a violation stops the script.
#
# Usage: sh scripts/build-marketplace.sh
# Environment (for tests):
#   MARKETPLACE_PLUGINS  a folder of built plugins in place of target/plugins; the plugin build is skipped
#   CLIENT_PLUGIN_DIR    a prepared client plugin zygo folder in place of `cargo run -p zygo-plugins --example client_plugin`
#   MARKETPLACE_OUT      the tree folder in place of target/marketplace
#   ZYGO_BIN             a built zygo program in place of `cargo run -p zygo`
# The tree is written to <out>.tmp and moved to <out> after the check passes. The script removes <out> at the start,
# so a failed build leaves no tree, and no stale tree looks valid. Exit 0: the tree is written; 1: failed.
set -eu
LC_ALL=C
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC=$ROOT/marketplace
OUT=${MARKETPLACE_OUT:-$ROOT/target/marketplace}
TMP=$OUT.tmp

fail() {
    printf 'build-marketplace: %s\n' "$1" >&2
    exit 1
}

rm -rf "$OUT" "$TMP"
trap 'rm -rf "$TMP"' EXIT

if [ -n "${MARKETPLACE_PLUGINS:-}" ]; then
    PLUGINS=$MARKETPLACE_PLUGINS
else
    sh "$ROOT/scripts/build-plugins.sh" || fail "build-plugins failed"
    PLUGINS=$ROOT/target/plugins
fi
[ -d "$PLUGINS" ] || fail "no folder $PLUGINS"
for f in README.md LICENSE marketplace.head.json; do
    [ -f "$SRC/$f" ] || fail "no $SRC/$f"
done

mkdir -p "$TMP/.claude-plugin" "$TMP/plugins"
cp "$SRC/README.md" "$SRC/LICENSE" "$TMP/"
for d in "$PLUGINS"/*/; do
    [ -d "$d" ] || fail "no plugin folder in $PLUGINS"
    name=$(basename "$d")
    [ "$name" != zygo ] || fail "$PLUGINS/zygo: the name is taken by the client plugin"
    [ -f "$d.claude-plugin/plugin.json" ] || fail "$name: no .claude-plugin/plugin.json"
    cp -R "$d" "$TMP/plugins/$name"
done
if [ -n "${CLIENT_PLUGIN_DIR:-}" ]; then
    [ -d "$CLIENT_PLUGIN_DIR" ] || fail "no folder $CLIENT_PLUGIN_DIR"
    [ -f "$CLIENT_PLUGIN_DIR/.claude-plugin/plugin.json" ] || fail "$CLIENT_PLUGIN_DIR: no .claude-plugin/plugin.json"
    cp -R "$CLIENT_PLUGIN_DIR" "$TMP/plugins/zygo"
else
    cargo run -q --locked --offline --manifest-path "$ROOT/Cargo.toml" -p zygo-plugins --example client_plugin -- "$TMP/plugins/zygo" ||
        fail "could not write the client plugin zygo"
fi

# The manifest: the head, then one entry for each plugin folder that the head does not list, in name order.
python3 -I - "$SRC/marketplace.head.json" "$TMP" <<'PY' || fail "could not write the manifest"
import json, os, sys

head_path, tree = sys.argv[1], sys.argv[2]
with open(head_path) as f:
    manifest = json.load(f)
entries = list(manifest["plugins"])
listed = {e["name"] for e in entries}
for name in sorted(os.listdir(os.path.join(tree, "plugins"))):
    if name in listed:
        sys.exit("%s: listed in the head and built" % name)
    with open(os.path.join(tree, "plugins", name, ".claude-plugin", "plugin.json")) as f:
        meta = json.load(f)
    entry = {"name": name, "source": "./plugins/" + name}
    for key in ("description", "version"):
        if key in meta:
            entry[key] = meta[key]
    entries.append(entry)
manifest["plugins"] = sorted(entries, key=lambda e: e["name"])
with open(os.path.join(tree, ".claude-plugin", "marketplace.json"), "w") as f:
    json.dump(manifest, f, indent=2)
    f.write("\n")
PY

if [ -n "${ZYGO_BIN:-}" ]; then
    "$ZYGO_BIN" plugin check "$TMP" || fail "zygo plugin check refused the tree"
else
    cargo run -q --locked --offline --manifest-path "$ROOT/Cargo.toml" -p zygo --bin zygo -- plugin check "$TMP" ||
        fail "zygo plugin check refused the tree"
fi

mv "$TMP" "$OUT"
printf 'build-marketplace: %s\n' "$OUT" >&2
