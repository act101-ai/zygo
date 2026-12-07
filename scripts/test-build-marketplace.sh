#!/bin/sh
# Tests of scripts/build-marketplace.sh and scripts/vendor-act-lite.sh (MK§9 slice MK-1).
#   1. The real build writes a tree that `zygo plugin check` accepts, with the manifest name `zygo`.
#   2. The manifest lists each plugin folder of the tree and no other; the entries are in name order;
#      structured-dialog is the external entry.
#   3. The tag of marketplace/act-lite.pin equals act_lite of fixtures/act-lite/languages.json.
#   4. A tree with one broken manifest entry makes the build script fail and leaves no tree.
#   5. A missing plugin folder and a bad pin make the build script fail and leave no tree.
#   6. The vendor script refuses a bad tag and writes nothing.
set -eu
cd "$(dirname "$0")/.."
ROOT=$(pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fails=0

ok() { printf 'ok   %s\n' "$1"; }
bad() {
	printf 'FAIL %s\n' "$1"
	fails=$((fails + 1))
}

# A python helper that reads a manifest: names (in file order) of its plugin entries.
names() { python3 -I -c 'import json,sys; print("\n".join(e["name"] for e in json.load(open(sys.argv[1]))["plugins"]))' "$1"; }

# 1. the real build
if sh scripts/build-marketplace.sh >"$T/build.log" 2>&1; then
	ok "build exits 0"
else
	cat "$T/build.log"
	bad "build exits 0"
fi
TREE=target/marketplace
M=$TREE/.claude-plugin/marketplace.json
[ -f "$M" ] && ok "manifest exists" || bad "manifest exists"
[ -f "$TREE/README.md" ] && [ -f "$TREE/LICENSE" ] && ok "README.md and LICENSE in the tree" || bad "README.md and LICENSE in the tree"
[ "$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["name"])' "$M")" = zygo ] && ok "manifest name is zygo" || bad "manifest name is zygo"

# The plugin check of zygo, on the tree.
ZYGO=${ZYGO_BIN:-}
if [ -z "$ZYGO" ]; then
	cargo build -q --locked --offline -p zygo --bin zygo
	ZYGO=$ROOT/target/debug/zygo
fi
if "$ZYGO" plugin check "$TREE" >"$T/check.log" 2>&1; then ok "zygo plugin check accepts the tree"; else
	cat "$T/check.log"
	bad "zygo plugin check accepts the tree"
fi

# 2. the manifest and the folders agree
ls "$TREE/plugins" | LC_ALL=C sort >"$T/folders"
names "$M" | grep -vx structured-dialog | LC_ALL=C sort >"$T/listed"
cmp -s "$T/folders" "$T/listed" && ok "manifest lists each plugin folder and no other" || {
	diff "$T/folders" "$T/listed" || true
	bad "manifest lists each plugin folder and no other"
}
names "$M" >"$T/order"
LC_ALL=C sort "$T/order" | cmp -s - "$T/order" && ok "entries are in name order" || bad "entries are in name order"
python3 -I - "$M" <<'PY' && ok "structured-dialog is the external entry" || bad "structured-dialog is the external entry"
import json, sys
e = [e for e in json.load(open(sys.argv[1]))["plugins"] if e["name"] == "structured-dialog"]
assert len(e) == 1 and e[0]["source"] == {"source": "github", "repo": "act101-ai/structured-dialog"}, e
PY
for p in act-lite zygo-compact zygo-hud zygo-mail zygo-shaping zygo-work zygo-workspace; do
	[ -d "$TREE/plugins/$p" ] || bad "plugin folder $p"
done
[ -z "$(find "$TREE" -name '*.tmp' -o -name '.git' | head -n 1)" ] && ok "no temporary file in the tree" || bad "no temporary file in the tree"

# 3. the act-lite tag
pin_tag=$(sed -n 's/^tag = "\(.*\)"$/\1/p' marketplace/act-lite.pin)
lang_tag=$(sed -n 's/^ *"act_lite": *"\(.*\)",\{0,1\}$/\1/p' fixtures/act-lite/languages.json)
if [ -n "$pin_tag" ] && [ "$pin_tag" = "$lang_tag" ]; then ok "act-lite.pin tag $pin_tag equals act_lite"; else
	echo "act-lite.pin tag '$pin_tag', fixtures/act-lite/languages.json act_lite '$lang_tag'"
	bad "act-lite.pin tag equals act_lite"
fi
grep -Eq '^commit = "[0-9a-f]{40}"$' marketplace/act-lite.pin && ok "act-lite.pin has a 40-hex commit" || bad "act-lite.pin has a 40-hex commit"

# 3b. the pin file text of the tree: ref, commit, one zygo approval for each default_on plugin with code.
C40=0123456789abcdef0123456789abcdef01234567
cargo run -q --locked --offline -p zygo-plugins --example pin_digests -- render "$TREE" v0.0.0-test "$C40" >"$T/pin.txt" 2>"$T/pin.err" || {
	cat "$T/pin.err"
	bad "pin_digests render writes the pin file text"
}
if grep -qx 'ref = "v0.0.0-test"' "$T/pin.txt" && grep -qx "commit = \"$C40\"" "$T/pin.txt" &&
	[ "$(grep -c '^\[\[approval\]\]$' "$T/pin.txt")" = 7 ] &&
	[ "$(grep -c '^marketplace = "zygo"$' "$T/pin.txt")" = 7 ] && ! grep -q act101 "$T/pin.txt"; then
	ok "pin_digests render writes the pin file text"
else
	cat "$T/pin.txt"
	bad "pin_digests render writes the pin file text"
fi
cargo run -q --locked --offline -p zygo-plugins --example pin_digests -- render "$TREE" v0.0.0-test >/dev/null 2>&1 && bad "pin_digests render refuses a missing commit" || ok "pin_digests render refuses a missing commit"

# 4. a broken manifest entry: a plugin.json whose name is not the folder name.
cp -R target/plugins "$T/plugins-broken"
python3 -I - "$T/plugins-broken/zygo-hud/.claude-plugin/plugin.json" <<'PY'
import json, sys
p = sys.argv[1]
d = json.load(open(p))
d["name"] = "not-zygo-hud"
json.dump(d, open(p, "w"))
PY
if MARKETPLACE_PLUGINS=$T/plugins-broken MARKETPLACE_OUT=$T/out-broken ZYGO_BIN=$ZYGO sh scripts/build-marketplace.sh >"$T/broken.log" 2>&1; then
	bad "a broken manifest entry makes the build fail"
else
	ok "a broken manifest entry makes the build fail"
fi
[ ! -e "$T/out-broken" ] && ok "a failed build leaves no tree" || bad "a failed build leaves no tree"
[ -z "$(ls -d "$T"/out-broken* 2>/dev/null)" ] && ok "a failed build leaves no half tree" || bad "a failed build leaves no half tree"

# A failed build removes the tree of an earlier build: no stale tree looks valid.
mkdir -p "$T/out-stale"
echo old >"$T/out-stale/stale"
MARKETPLACE_PLUGINS=$T/plugins-broken MARKETPLACE_OUT=$T/out-stale ZYGO_BIN=$ZYGO sh scripts/build-marketplace.sh >/dev/null 2>&1 && bad "stale tree build fails" || ok "stale tree build fails"
[ ! -e "$T/out-stale" ] && ok "a failed build removes the stale tree" || bad "a failed build removes the stale tree"

# 5. a plugin folder with no plugin.json, and a missing plugin directory.
cp -R target/plugins "$T/plugins-nojson"
rm "$T/plugins-nojson/zygo-mail/.claude-plugin/plugin.json"
MARKETPLACE_PLUGINS=$T/plugins-nojson MARKETPLACE_OUT=$T/out-nojson ZYGO_BIN=$ZYGO sh scripts/build-marketplace.sh >/dev/null 2>&1 && bad "a folder with no plugin.json fails" || ok "a folder with no plugin.json fails"
[ ! -e "$T/out-nojson" ] && ok "no tree after a folder with no plugin.json" || bad "no tree after a folder with no plugin.json"
MARKETPLACE_PLUGINS=$T/none MARKETPLACE_OUT=$T/out-none ZYGO_BIN=$ZYGO sh scripts/build-marketplace.sh >/dev/null 2>&1 && bad "a missing plugin directory fails" || ok "a missing plugin directory fails"
[ ! -e "$T/out-none" ] && ok "no tree after a missing plugin directory" || bad "no tree after a missing plugin directory"

# 6. the vendor script refuses a bad tag before it touches anything.
before=$(cksum marketplace/act-lite.pin)
for t in '' '-x' 'a b' '../x' 'v1;rm'; do
	sh scripts/vendor-act-lite.sh "$t" >/dev/null 2>&1 && bad "vendor refuses tag '$t'" || ok "vendor refuses tag '$t'"
done
sh scripts/vendor-act-lite.sh >/dev/null 2>&1 && bad "vendor refuses no tag" || ok "vendor refuses no tag"
[ "$before" = "$(cksum marketplace/act-lite.pin)" ] && ok "a refused vendor run changes nothing" || bad "a refused vendor run changes nothing"
# An act-lite source with no plugin/ folder is refused and writes nothing.
mkdir "$T/src" && git -C "$T/src" init -q && git -C "$T/src" -c user.name=t -c user.email=t@t commit -q --allow-empty -m x && git -C "$T/src" tag v0.0.1
MARKETPLACE_ACT_LITE_SOURCE=$T/src sh scripts/vendor-act-lite.sh v0.0.1 >/dev/null 2>&1 && bad "vendor refuses a tag with no plugin/" || ok "vendor refuses a tag with no plugin/"
[ "$before" = "$(cksum marketplace/act-lite.pin)" ] && ok "no write after a refused source" || bad "no write after a refused source"

if [ "$fails" -ne 0 ]; then
	echo "test-build-marketplace: $fails failed"
	exit 1
fi
echo "test-build-marketplace: all passed"
