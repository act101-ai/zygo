#!/bin/sh
# Tests of scripts/build-marketplace.sh (MK§9 slice MK-1).
#   1. The real build writes a tree that `zygo plugin check` accepts, with the manifest name `zygo`; the tree has no
#      folder plugins/act-lite.
#   2. The plugin folders of the tree are the manifest entries with a relative source and no other; the entries are in
#      name order; act-lite and act101-skills (git-subdir) and structured-dialog (github) are external entries.
#   3. Each external entry has a description and no version, ref or sha; the pin file text has one block for each
#      built plugin with code and none for act-lite.
#   4. A tree with one broken manifest entry makes the build script fail and leaves no tree.
#   5. A missing plugin folder and a folder act-lite among the built plugins make the build script fail and leave no tree.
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
[ ! -e "$TREE/plugins/act-lite" ] && ok "the tree has no folder plugins/act-lite" || bad "the tree has no folder plugins/act-lite"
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
python3 -I - "$M" <<'PY' | LC_ALL=C sort >"$T/listed"
import json, sys
for e in json.load(open(sys.argv[1]))["plugins"]:
    if isinstance(e["source"], str):
        print(e["name"])
PY
cmp -s "$T/folders" "$T/listed" && ok "plugin folders are the manifest entries with a relative source and no other" || {
	diff "$T/folders" "$T/listed" || true
	bad "plugin folders are the manifest entries with a relative source and no other"
}
names "$M" >"$T/order"
LC_ALL=C sort "$T/order" | cmp -s - "$T/order" && ok "entries are in name order" || bad "entries are in name order"
python3 -I - "$M" <<'PY' && ok "act-lite, act101-skills and structured-dialog are external entries" || bad "act-lite, act101-skills and structured-dialog are external entries"
import json, sys
es = {e["name"]: e for e in json.load(open(sys.argv[1]))["plugins"]}
assert es["act-lite"]["source"] == {"source": "git-subdir", "url": "https://github.com/act101-ai/act-lite.git", "path": "plugin"}, es["act-lite"]
assert es["act101-skills"]["source"] == {"source": "git-subdir", "url": "https://github.com/act101-ai/engineering-skills.git", "path": "plugin"}, es["act101-skills"]
assert es["structured-dialog"]["source"] == {"source": "github", "repo": "act101-ai/structured-dialog"}, es["structured-dialog"]
PY
python3 -I - "$M" <<'PY' && ok "each external entry has a description and no version, ref or sha" || bad "each external entry has a description and no version, ref or sha"
import json, sys
ext = [e for e in json.load(open(sys.argv[1]))["plugins"] if isinstance(e["source"], dict)]
assert {e["name"] for e in ext} == {"act-lite", "act101-skills", "structured-dialog"}, ext
for e in ext:
    assert isinstance(e.get("description"), str) and e["description"].strip(), e
    for k in ("version", "ref", "sha"):
        assert k not in e and k not in e["source"], (e["name"], k)
PY
for p in zygo-compact zygo-hud zygo-mail zygo-shaping zygo-work zygo-workspace zygo; do
	[ -d "$TREE/plugins/$p" ] || bad "plugin folder $p"
done
[ -z "$(find "$TREE" -name '*.tmp' -o -name '.git' | head -n 1)" ] && ok "no temporary file in the tree" || bad "no temporary file in the tree"

# The built plugins have code; the client plugin zygo has none, and act-lite is not in the tree.
ls target/plugins | LC_ALL=C sort >"$T/built"

# 3b. the pin file text of the tree: ref, commit, one zygo approval for each built plugin with code, none for act-lite.
C40=0123456789abcdef0123456789abcdef01234567
cargo run -q --locked --offline -p zygo-plugins --example pin_digests -- render "$TREE" v0.0.0-test "$C40" >"$T/pin.txt" 2>"$T/pin.err" || {
	cat "$T/pin.err"
	bad "pin_digests render writes the pin file text"
}
if grep -qx 'ref = "v0.0.0-test"' "$T/pin.txt" && grep -qx "commit = \"$C40\"" "$T/pin.txt" &&
	[ "$(grep -c '^\[\[approval\]\]$' "$T/pin.txt")" = "$(wc -l <"$T/built")" ] &&
	[ "$(grep -c '^marketplace = "zygo"$' "$T/pin.txt")" = "$(wc -l <"$T/built")" ] && ! grep -q act101 "$T/pin.txt" &&
	sed -n 's/^plugin = "\(.*\)"$/\1/p' "$T/pin.txt" | LC_ALL=C sort | cmp -s - "$T/built"; then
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

# 5. a folder act-lite among the built plugins: the head lists the name.
cp -R target/plugins "$T/plugins-actlite"
mkdir -p "$T/plugins-actlite/act-lite/.claude-plugin"
echo '{"name":"act-lite","version":"1.0.0","description":"x"}' >"$T/plugins-actlite/act-lite/.claude-plugin/plugin.json"
MARKETPLACE_PLUGINS=$T/plugins-actlite MARKETPLACE_OUT=$T/out-actlite ZYGO_BIN=$ZYGO sh scripts/build-marketplace.sh >/dev/null 2>&1 && bad "a folder act-lite among the built plugins fails" || ok "a folder act-lite among the built plugins fails"
[ ! -e "$T/out-actlite" ] && ok "no tree after a folder act-lite" || bad "no tree after a folder act-lite"

# 5b. a plugin folder with no plugin.json, and a missing plugin directory.
cp -R target/plugins "$T/plugins-nojson"
rm "$T/plugins-nojson/zygo-mail/.claude-plugin/plugin.json"
MARKETPLACE_PLUGINS=$T/plugins-nojson MARKETPLACE_OUT=$T/out-nojson ZYGO_BIN=$ZYGO sh scripts/build-marketplace.sh >/dev/null 2>&1 && bad "a folder with no plugin.json fails" || ok "a folder with no plugin.json fails"
[ ! -e "$T/out-nojson" ] && ok "no tree after a folder with no plugin.json" || bad "no tree after a folder with no plugin.json"
MARKETPLACE_PLUGINS=$T/none MARKETPLACE_OUT=$T/out-none ZYGO_BIN=$ZYGO sh scripts/build-marketplace.sh >/dev/null 2>&1 && bad "a missing plugin directory fails" || ok "a missing plugin directory fails"
[ ! -e "$T/out-none" ] && ok "no tree after a missing plugin directory" || bad "no tree after a missing plugin directory"

if [ "$fails" -ne 0 ]; then
	echo "test-build-marketplace: $fails failed"
	exit 1
fi
echo "test-build-marketplace: all passed"
