#!/bin/sh
# Builds the first-party plugins of plugins/ (plugin host design PH§6.10, D29) and writes each one as a marketplace
# plugin folder: target/plugins/<name>/.claude-plugin/plugin.json, zygo/plugin.toml and zygo/plugin.wasm.
#
# Usage: sh scripts/build-plugins.sh [<name> ...]
#   With no name, each plugin of plugins/ (each folder with a zygo/plugin.toml). The build is a release build for
#   wasm32-wasip2 (rust-toolchain.toml adds the target) in the plugin workspace plugins/Cargo.toml, with its own
#   lock file, into target/plugins-build. No .wasm file is committed: tests and the release build them here.
#
# Each plugin folder holds .claude-plugin/plugin.json and zygo/plugin.toml. The script refuses a plugin whose two
# versions differ from the version of its Cargo.toml, or whose zygo/plugin.toml does not name it. A folder of
# target/plugins/ is written again from the start; a failed build leaves no folder for that plugin.
# Exit 0: each plugin built; 1: a build or a check failed; 2: usage.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC="$ROOT/plugins"
OUT="$ROOT/target/plugins"
BUILD="$ROOT/target/plugins-build"
TARGET=wasm32-wasip2

fail() {
    printf 'build-plugins: %s\n' "$1" >&2
    exit "${2:-1}"
}

# The value of the first line `<key> = "<value>"` of a TOML file (no table header before it).
toml_value() {
    sed -n "s/^$2 *= *\"\\([^\"]*\\)\".*/\\1/p" "$1" | head -n 1
}

# The value of the key `"<key>": "<value>"` of a JSON file, on one line.
json_value() {
    sed -n "s/^ *\"$2\" *: *\"\\([^\"]*\\)\".*/\\1/p" "$1" | head -n 1
}

if [ "$#" -eq 0 ]; then
    set --
    for d in "$SRC"/*/; do
        [ -f "$d/zygo/plugin.toml" ] && set -- "$@" "$(basename "$d")"
    done
    [ "$#" -gt 0 ] || fail "no plugin in $SRC"
fi
for name in "$@"; do
    case $name in
        '' | */* | .*) fail "bad plugin name: $name" 2 ;;
    esac
    [ -f "$SRC/$name/zygo/plugin.toml" ] || fail "no plugin $name (no $SRC/$name/zygo/plugin.toml)" 2
done

for name in "$@"; do
    dir="$SRC/$name"
    version=$(toml_value "$dir/Cargo.toml" version)
    [ "$(toml_value "$dir/zygo/plugin.toml" name)" = "$name" ] || fail "$name: zygo/plugin.toml does not name $name"
    [ "$(toml_value "$dir/zygo/plugin.toml" version)" = "$version" ] || fail "$name: zygo/plugin.toml version is not $version (Cargo.toml)"
    [ "$(json_value "$dir/.claude-plugin/plugin.json" name)" = "$name" ] || fail "$name: .claude-plugin/plugin.json does not name $name"
    [ "$(json_value "$dir/.claude-plugin/plugin.json" version)" = "$version" ] || fail "$name: .claude-plugin/plugin.json version is not $version (Cargo.toml)"
done

for name in "$@"; do
    dir="$SRC/$name"
    printf 'build-plugins: %s\n' "$name" >&2
    # A reproducible build (PP4): no path of this machine in the component.
    RUSTFLAGS="--remap-path-prefix=$ROOT=/zygo --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
        cargo build --manifest-path "$SRC/Cargo.toml" --locked --release --target "$TARGET" --target-dir "$BUILD" -p "$name" ||
        fail "$name: the build failed"
    wasm="$BUILD/$TARGET/release/$(printf '%s' "$name" | tr - _).wasm"
    [ -f "$wasm" ] || fail "$name: the build wrote no $wasm"
    rm -rf "$OUT/$name" "$OUT/$name.tmp"
    mkdir -p "$OUT/$name.tmp/.claude-plugin" "$OUT/$name.tmp/zygo"
    cp "$dir/.claude-plugin/plugin.json" "$OUT/$name.tmp/.claude-plugin/plugin.json"
    cp "$dir/zygo/plugin.toml" "$OUT/$name.tmp/zygo/plugin.toml"
    cp "$wasm" "$OUT/$name.tmp/zygo/plugin.wasm"
    mv "$OUT/$name.tmp" "$OUT/$name"
    printf 'build-plugins: %s -> %s\n' "$name" "$OUT/$name" >&2
done
