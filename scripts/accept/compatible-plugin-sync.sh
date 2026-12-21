#!/bin/sh
# Acceptance script for node P2 (D12 + D40):
#   Synchronize compatible plugin releases with compiled-in privileged WASM digests.
#
# Uses prepared executables, disposable local Git repositories, and an isolated HOME/XDG/git config.
# NO network access and NO cargo build during timed acceptance.
set -eu
LC_ALL=C

ROOT=$(cd "$(dirname "$0")/../.." && pwd)
cd "$ROOT"

ZYGO=${ZYGO_BIN:-}
if [ -z "$ZYGO" ]; then
    if [ -x "$ROOT/target/debug/zygo" ]; then
        ZYGO="$ROOT/target/debug/zygo"
    elif [ -x "$ROOT/target/release/zygo" ]; then
        ZYGO="$ROOT/target/release/zygo"
    fi
fi
if [ -z "$ZYGO" ] || [ ! -x "$ZYGO" ]; then
    printf 'compatible-plugin-sync: missing prepared zygo executable (set ZYGO_BIN or build target/debug/zygo)\n' >&2
    exit 1
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

fails=0
passed=0
ok() {
    printf 'ok   %s\n' "$1"
    passed=$((passed + 1))
}
bad() {
    printf 'FAIL %s\n' "$1" >&2
    fails=$((fails + 1))
}
check() {
    label=$1
    shift
    if "$@"; then ok "$label"; else bad "$label"; fi
}

HOME_DIR="$TMP/home"
CFG_DIR="$HOME_DIR/.config/zygo"
CACHE_DIR="$HOME_DIR/.cache/zygo"
DATA_DIR="$HOME_DIR/.local/share/zygo"
mkdir -p "$CFG_DIR" "$CACHE_DIR" "$DATA_DIR"

GIT_CFG="$TMP/gitconfig"
cat >"$GIT_CFG" <<'EOF'
[user]
	name = test
	email = test@example.invalid
[commit]
	gpgsign = false
[tag]
	gpgsign = false
[http]
	proxy = http://127.0.0.1:9
EOF

g() {
    GIT_CONFIG_GLOBAL="$GIT_CFG" GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 git "$@"
}

run_zygo() {
    HOME="$HOME_DIR" \
    XDG_CONFIG_HOME="$HOME_DIR/.config" \
    XDG_CACHE_HOME="$HOME_DIR/.cache" \
    XDG_DATA_HOME="$HOME_DIR/.local/share" \
    GIT_CONFIG_GLOBAL="$GIT_CFG" \
    GIT_CONFIG_NOSYSTEM=1 \
    GIT_TERMINAL_PROMPT=0 \
    "$ZYGO" "$@"
}

write_file() {
    mkdir -p "$(dirname "$1")"
    cat >"$1"
}

mk_plugin() {
    d=$1 name=$2 ver=$3 skill=$4 cmd=$5 style=$6 size=$7 mcp_arg=$8 script=$9
    mkdir -p "$d/.claude-plugin" "$d/skills/hello" "$d/commands" "$d/output-styles" "$d/work-sizes" "$d/scripts"
    write_file "$d/.claude-plugin/plugin.json" <<EOF
{"name":"$name","version":"$ver","description":"Test plugin $name","license":"MIT"}
EOF
    write_file "$d/skills/hello/SKILL.md" <<EOF
---
name: hello
description: Says hello
---
$skill
EOF
    write_file "$d/commands/hi.md" <<EOF
---
description: Say hi
---
$cmd
EOF
    write_file "$d/output-styles/clean.md" <<EOF
---
name: clean
description: Clean style
---
$style
EOF
    write_file "$d/work-sizes/unit.md" <<EOF
+++
name = "unit"
symbol = "u"
scale = [1, 2, 3]
+++
$size
EOF
    write_file "$d/.mcp.json" <<EOF
{"mcpServers":{"echo":{"command":"/bin/sh","args":["-c","$mcp_arg"]}}}
EOF
    write_file "$d/scripts/run.sh" <<EOF
#!/bin/sh
echo "$script"
EOF
    chmod 755 "$d/scripts/run.sh"
}

# ---- Case 1: Fresh sync selects highest eligible version (prerelease + zero-major + exact pin) ----
MP="$TMP/mp-main"
mkdir -p "$MP/.claude-plugin" "$MP/plugins"
g -C "$MP" init -q -b main

mk_mp_manifest() {
    ver=$1
    write_file "$MP/.claude-plugin/marketplace.json" <<EOF
{
  "name": "team",
  "owner": {"name": "Owner"},
  "plugins": [
    {"name": "demo", "source": "./plugins/demo", "description": "Demo", "version": "$ver"}
  ]
}
EOF
}

mk_plugin "$MP/plugins/demo" demo 1.0.0 "SKILL-1.0.0" "CMD-1.0.0" "STYLE-1.0.0" "SIZE-1.0.0" "MCP-1.0.0" "SCRIPT-1.0.0"
mk_mp_manifest 1.0.0
g -C "$MP" add -A
g -C "$MP" commit -q -m "v1.0.0"
g -C "$MP" tag v1.0.0
MP_C100=$(g -C "$MP" rev-parse HEAD)

mk_plugin "$MP/plugins/demo" demo 1.1.0-alpha.1 "SKILL-1.1.0-ALPHA" "CMD-1.1.0-ALPHA" "STYLE-1.1.0-ALPHA" "SIZE-1.1.0-ALPHA" "MCP-1.1.0-ALPHA" "SCRIPT-1.1.0-ALPHA"
mk_mp_manifest 1.1.0-alpha.1
g -C "$MP" add -A
g -C "$MP" commit -q -m "v1.1.0-alpha.1"
g -C "$MP" tag v1.1.0-alpha.1

mk_plugin "$MP/plugins/demo" demo 1.1.0 "SKILL-1.1.0" "CMD-1.1.0" "STYLE-1.1.0" "SIZE-1.1.0" "MCP-1.1.0" "SCRIPT-1.1.0"
mk_mp_manifest 1.1.0
g -C "$MP" add -A
g -C "$MP" commit -q -m "v1.1.0"
g -C "$MP" tag v1.1.0

# Higher major 2.0.0 must NOT be selected by minimum v1.0.0.
mk_plugin "$MP/plugins/demo" demo 2.0.0 "SKILL-2.0.0" "CMD-2.0.0" "STYLE-2.0.0" "SIZE-2.0.0" "MCP-2.0.0" "SCRIPT-2.0.0"
mk_mp_manifest 2.0.0
g -C "$MP" add -A
g -C "$MP" commit -q -m "v2.0.0"
g -C "$MP" tag v2.0.0

# Zero-major marketplace: minimum v0.3.0 selects v0.4.0 and ignores v0.2.0 and v1.0.0.
ZMP="$TMP/mp-zero"
mkdir -p "$ZMP/.claude-plugin" "$ZMP/plugins"
g -C "$ZMP" init -q -b main
mk_zmp() {
    ver=$1
    write_file "$ZMP/.claude-plugin/marketplace.json" <<EOF
{"name":"zero","owner":{"name":"Owner"},"plugins":[{"name":"zdemo","source":"./plugins/zdemo","description":"Zero","version":"$ver"}]}
EOF
    mk_plugin "$ZMP/plugins/zdemo" zdemo "$ver" "ZSKILL-$ver" "ZCMD-$ver" "ZSTYLE-$ver" "ZSIZE-$ver" "ZMCP-$ver" "ZSCRIPT-$ver"
    g -C "$ZMP" add -A
    g -C "$ZMP" commit -q -m "v$ver"
    g -C "$ZMP" tag "v$ver"
}
mk_zmp 0.2.0
mk_zmp 0.3.0
mk_zmp 0.4.0
mk_zmp 1.0.0

# Exact commit-pinned marketplace must stay on MP_C100 even though v1.1.0 exists.
write_file "$CFG_DIR/config.toml" <<EOF
[[marketplace]]
name = "team"
source = "$MP"
ref = "v1.0.0"
default_on = ["demo"]

[[marketplace]]
name = "zero"
source = "$ZMP"
ref = "v0.3.0"
default_on = ["zdemo"]

[[marketplace]]
name = "exact"
source = "$MP"
ref = "v1.0.0"
commit = "$MP_C100"
default_on = ["demo"]
EOF

run_zygo plugins sync >"$TMP/sync1.out" 2>&1
run_zygo plugins list >"$TMP/list1.out" 2>&1
check "fresh sync selects team:demo 1.1.0 (ignores 2.0.0 and 1.1.0-alpha.1)" test -d "$DATA_DIR/plugins/team/demo/1.1.0"
check "fresh sync does not select team:demo 2.0.0" test ! -e "$DATA_DIR/plugins/team/demo/2.0.0"
check "fresh sync zero-major selects 0.4.0 (ignores 0.2.0 and 1.0.0)" test -d "$DATA_DIR/plugins/zero/zdemo/0.4.0"
check "fresh sync zero-major does not select 1.0.0" test ! -e "$DATA_DIR/plugins/zero/zdemo/1.0.0"
check "explicit exact commit constraint stays at 1.0.0" test -d "$DATA_DIR/plugins/exact/demo/1.0.0"
check "unapproved code is flagged by plugins list" grep -q "team:demo 1.1.0 .*code: needs approval" "$TMP/list1.out"

# Approve team:demo 1.1.0 once, then simulate an old session snapshot from 1.1.0.
run_zygo plugins approve team:demo --yes >"$TMP/approve1.out" 2>&1
OLD_SNAP="$TMP/old-session-snap"
mkdir -p "$OLD_SNAP"
cp -R "$DATA_DIR/plugins/team/demo/1.1.0" "$OLD_SNAP/demo"

# ---- Case 2: Publish later compatible marketplace version (same zygo executable!) ----
mk_plugin "$MP/plugins/demo" demo 1.2.0 "SKILL-1.2.0" "CMD-1.2.0" "STYLE-1.2.0" "SIZE-1.2.0" "MCP-1.2.0" "SCRIPT-1.2.0"
mk_mp_manifest 1.2.0
g -C "$MP" add -A
g -C "$MP" commit -q -m "v1.2.0"
g -C "$MP" tag v1.2.0

run_zygo plugins sync >"$TMP/sync2.out" 2>&1
run_zygo plugins list >"$TMP/list2.out" 2>&1
check "compatible update synced team:demo 1.2.0" test -d "$DATA_DIR/plugins/team/demo/1.2.0"
check "updated skill content present" grep -q "SKILL-1.2.0" "$DATA_DIR/plugins/team/demo/1.2.0/skills/hello/SKILL.md"
check "updated command content present" grep -q "CMD-1.2.0" "$DATA_DIR/plugins/team/demo/1.2.0/commands/hi.md"
check "updated output-style content present" grep -q "STYLE-1.2.0" "$DATA_DIR/plugins/team/demo/1.2.0/output-styles/clean.md"
check "updated MCP config present" grep -q "MCP-1.2.0" "$DATA_DIR/plugins/team/demo/1.2.0/.mcp.json"
check "updated work-size data present" grep -q "SIZE-1.2.0" "$DATA_DIR/plugins/team/demo/1.2.0/work-sizes/unit.md"
check "changed code in 1.2.0 requires re-approval" grep -q "team:demo 1.2.0 .*code: needs approval" "$TMP/list2.out"
check "old session snapshot remains unchanged at 1.1.0" grep -q "SKILL-1.1.0" "$OLD_SNAP/demo/skills/hello/SKILL.md"

run_zygo plugins approve team:demo --yes >"$TMP/approve2.out" 2>&1

# ---- Case 3: Force-moved higher compatible tag without acceptance is refused ----
mk_plugin "$MP/plugins/demo" demo 1.2.0 "SKILL-1.2.0-MOVED" "CMD-1.2.0" "STYLE-1.2.0" "SIZE-1.2.0" "MCP-1.2.0" "SCRIPT-1.2.0"
mk_mp_manifest 1.2.0
g -C "$MP" add -A
g -C "$MP" commit -q -m "moved v1.2.0"
g -C "$MP" tag -f v1.2.0 >/dev/null 2>&1
run_zygo plugins sync >"$TMP/sync3.out" 2>&1
check "moved tag keeps previous content" grep -q "SKILL-1.2.0" "$DATA_DIR/plugins/team/demo/1.2.0/skills/hello/SKILL.md"
check "moved tag does not overwrite with unaccepted bytes" sh -c '! grep -q "SKILL-1.2.0-MOVED" "$1"' _ "$DATA_DIR/plugins/team/demo/1.2.0/skills/hello/SKILL.md"
check "moved tag warning printed" grep -q "tag v1.2.0 moved" "$TMP/sync3.out"

# ---- Case 4: Failed fetch retains eligible verified copy ----
rm -rf "$ZMP"
run_zygo plugins sync >"$TMP/sync4.out" 2>&1
check "failed fetch retains verified eligible zero:zdemo 0.4.0" grep -q "ZSKILL-0.4.0" "$DATA_DIR/plugins/zero/zdemo/0.4.0/skills/hello/SKILL.md"
check "failed fetch reports partial/offline" grep -qE "plugins: (partial|offline)" "$TMP/sync4.out"

# ---- Case 5: Tampered store bytes are detected and refused ----
echo "TAMPERED" >>"$DATA_DIR/plugins/team/demo/1.2.0/skills/hello/SKILL.md"
run_zygo plugins list >"$TMP/list5.out" 2>&1 || true
check "tampered store copy detected by plugins list" grep -qE "(changed|tamper|sync)" "$TMP/list5.out"

# ---- Case 6: Independent marketplace-only publication does not collide with binary release tags ----
BARE="$TMP/bare-mp.git"
TREE1="$TMP/pub-tree1"
TREE2="$TMP/pub-tree2"
mkdir -p "$TREE1/.claude-plugin" "$TREE1/plugins/x" "$TREE2/.claude-plugin" "$TREE2/plugins/x"
printf '{"name":"zygo","plugins":[]}\n' >"$TREE1/.claude-plugin/marketplace.json"
printf 'one\n' >"$TREE1/plugins/x/file"
printf '{"name":"zygo","plugins":[]}\n' >"$TREE2/.claude-plugin/marketplace.json"
printf 'two\n' >"$TREE2/plugins/x/file"
g init -q --bare -b main "$BARE"
BASE_COMMIT=$(printf 'base' | sha1sum | cut -d' ' -f1)
printf '#!/bin/sh\nprintf "ref = \\"%%s\\"\\ncommit = \\"%%s\\"\\n" "$3" "$4"\n' >"$TMP/pin-stub"
chmod +x "$TMP/pin-stub"
if ZYGO_MARKETPLACE_REMOTE="$BARE" ZYGO_COMMIT="$BASE_COMMIT" MARKETPLACE_OUT="$TREE1" MARKETPLACE_PIN_OUT="$TMP/pin1.toml" PIN_DIGESTS="$TMP/pin-stub" \
    sh scripts/publish-marketplace.sh v1.3.0 >"$TMP/pub1.out" 2>"$TMP/pub1.err"; then
    V130_COMMIT=$(g -C "$BARE" rev-parse "refs/tags/v1.3.0^{commit}")
    if ZYGO_MARKETPLACE_REMOTE="$BARE" MARKETPLACE_OUT="$TREE2" MARKETPLACE_PIN_OUT="$TMP/pin2.toml" \
        sh scripts/publish-marketplace.sh --marketplace-only marketplace-v1.3.1 >"$TMP/pub2.out" 2>"$TMP/pub2.err"; then
        check "marketplace-only leaves baseline v1.3.0 intact" test "$(g -C "$BARE" rev-parse "refs/tags/v1.3.0^{commit}")" = "$V130_COMMIT"
        check "marketplace-only does not create binary tag v1.3.1" test -z "$(g -C "$BARE" tag -l v1.3.1)"
        check "marketplace-only creates independent marketplace-v1.3.1" test -n "$(g -C "$BARE" tag -l marketplace-v1.3.1)"
    else
        cat "$TMP/pub2.err" >&2
        bad "marketplace-only publish v1.3.1"
    fi
else
    cat "$TMP/pub1.err" >&2
    bad "baseline publish v1.3.0"
fi

# ---- Case 7: External sources (no marketplace commit change, major bump guard, sha/branch, offline retention) ----
# Note: the zygo CLI intentionally scrubs GIT_CONFIG_GLOBAL, so local GitHub-mapped external fixtures run
# through the prebuilt sync_external test binary (no network, no cargo build).
EXT_BIN=$(ls -t "$ROOT"/target/debug/deps/sync_external-* 2>/dev/null | awk '!/\.d$/ {print; exit}' || true)
if [ -n "$EXT_BIN" ] && [ -x "$EXT_BIN" ]; then
    "$EXT_BIN" compatible_external_sync_updates_without_marketplace_commit_change --exact >"$TMP/ext1.out" 2>&1
    check "external compatible update without marketplace commit change" grep -q "1 passed" "$TMP/ext1.out"
    "$EXT_BIN" compatible_external_sync_blocks_major_bump_and_keeps_prior_copy --exact >"$TMP/ext2.out" 2>&1
    check "external automatic marketplace update cannot raise allowed major" grep -q "1 passed" "$TMP/ext2.out"
    "$EXT_BIN" compatible_external_fetch_failure_retains_eligible_verified_copy --exact >"$TMP/ext3.out" 2>&1
    check "external fetch failure retains eligible verified copy" grep -q "1 passed" "$TMP/ext3.out"
    "$EXT_BIN" external_pin_sha_wins_over_a_newer_branch_head --exact >"$TMP/ext4.out" 2>&1
    check "external explicit sha constraint unchanged" grep -q "1 passed" "$TMP/ext4.out"
    "$EXT_BIN" external_pin_ref_branch_gives_the_branch_head --exact >"$TMP/ext5.out" 2>&1
    check "external non-semantic branch ref unchanged" grep -q "1 passed" "$TMP/ext5.out"
else
    bad "prebuilt sync_external test binary missing in target/debug/deps"
fi

# ---- Case 8: Explicit marketplace update stays within compatible major (including zero-major) ----
MP_BIN=$(ls -t "$ROOT"/target/debug/deps/marketplace-* 2>/dev/null | awk '!/\.d$/ {print; exit}' || true)
if [ -n "$MP_BIN" ] && [ -x "$MP_BIN" ]; then
    "$MP_BIN" compatible_updating >"$TMP/mp.out" 2>&1
    check "marketplace update stays within compatible major (including 0.x)" grep -q "2 passed" "$TMP/mp.out"
else
    bad "prebuilt marketplace test binary missing in target/debug/deps"
fi

# ---- Case 9: D40 privileged first-party WASM host rights stay bound to compiled-in digests ----
check "D40: first_party.rs unchanged (uses marketplace_pin::builtin)" grep -q "identity(marketplace_pin::builtin(), marketplace, name, digest)" "$ROOT/crates/zygo-plugin-host/src/first_party.rs"
RIGHTS_BIN=$(ls -t "$ROOT"/target/debug/deps/rights-* 2>/dev/null | awk '!/\.d$/ {print; exit}' || true)
if [ -n "$RIGHTS_BIN" ] && [ -x "$RIGHTS_BIN" ]; then
    "$RIGHTS_BIN" d40_changed_digest_for_privileged_first_party_plugin_does_not_acquire_host_rights --exact >"$TMP/d40.out" 2>&1
    check "D40: changed digest denied first-party host rights" grep -q "1 passed" "$TMP/d40.out"
else
    bad "D40: prebuilt rights test binary missing in target/debug/deps"
fi

printf '\ncompatible-plugin-sync: %d passed, %d failed\n' "$passed" "$fails"
[ "$fails" -eq 0 ]
