#!/bin/sh
# Publishes the zygo marketplace tree, tags it, and writes the pin file (MK§6.4, D17).
#
# Usage:
#   sh scripts/publish-marketplace.sh <tag>                    (binary release: tag is the zygo tag, e.g. v1.3.0)
#   sh scripts/publish-marketplace.sh --marketplace-only <tag> (independent marketplace release: e.g. marketplace-v1.3.1 or v1.3.1;
#                                                               does not tag the zygo binary repo or require a binary release)
# Reads the tree that scripts/build-marketplace.sh wrote (target/marketplace/). Then, in a clone of the marketplace
# repository:
#   - binary release: the tag exists and its commit holds the trailer `Zygo-Commit: <this zygo commit>`: nothing is
#     published; the tag is used (a later run of the same commit gives the same pin);
#   - binary release: the tag exists with another trailer: exit 1 with one line (the version was cut from another commit);
#   - marketplace-only: the tag is immutable (if it already exists with the same tree, exit 0; with another tree, exit 1);
#     no `Zygo-Commit` requirement and no collision with binary `v*` release tags when using `marketplace-v*`;
#   - no tag: the clone content becomes the tree. A commit `zygo <tag>` (or `marketplace <tag>` for --marketplace-only)
#     is made when the tree changed (or when the binary release head commit holds another trailer).
#     `main` is pushed with no force, then the tag.
# Then it clones the tag again, and writes the pin file (`pin_digests render <clone> <tag> <commit>` for binary releases,
# or `PIN_DIGESTS` / minimal ref+commit record for --marketplace-only).
# Environment:
#   ZYGO_MARKETPLACE_DEPLOY_KEY  the private SSH key (the text); unset: git uses its own credentials
#   ZYGO_MARKETPLACE_REMOTE      the remote URL; default git@github.com:act101-ai/zygo-marketplace.git
#   ZYGO_COMMIT                  the zygo commit (40 hex); default $GITHUB_SHA, then `git rev-parse HEAD`
# For tests:
#   MARKETPLACE_OUT      the tree folder in place of target/marketplace
#   MARKETPLACE_PIN_OUT  the pin file in place of marketplace-pin.toml in the repository root
#   PIN_DIGESTS          a command in place of `cargo run -p zygo-plugins --example pin_digests --`
# The pin file is written after all else, by one move: a failed run leaves none. Exit 0: published or reused; 1: failed.
set -eu
LC_ALL=C
ROOT=$(cd "$(dirname "$0")/.." && pwd)

fail() {
    printf 'publish-marketplace: %s\n' "$1" >&2
    exit 1
}

MARKETPLACE_ONLY=no
if [ "${1:-}" = "--marketplace-only" ]; then
    MARKETPLACE_ONLY=yes
    shift
fi
[ $# -eq 1 ] || fail "usage: publish-marketplace.sh [--marketplace-only] <tag>"
TAG=$1
case "$TAG" in
v[0-9]*) ;;
marketplace-v[0-9]*)
    MARKETPLACE_ONLY=yes
    ;;
*) fail "the tag $TAG does not start with v and a digit" ;;
esac
case "$TAG" in
*[!A-Za-z0-9._+-]*) fail "the tag $TAG holds a character that is not allowed" ;;
esac

REMOTE=${ZYGO_MARKETPLACE_REMOTE:-git@github.com:act101-ai/zygo-marketplace.git}
TREE=${MARKETPLACE_OUT:-$ROOT/target/marketplace}
PIN_OUT=${MARKETPLACE_PIN_OUT:-$ROOT/marketplace-pin.toml}
if [ "$MARKETPLACE_ONLY" = yes ]; then
    ZCOMMIT=${ZYGO_COMMIT:-${GITHUB_SHA:-}}
    if [ -n "$ZCOMMIT" ]; then
        case "$ZCOMMIT" in
        *[!0-9a-f]*) fail "the zygo commit is not 40 hex characters" ;;
        esac
        [ ${#ZCOMMIT} -eq 40 ] || fail "the zygo commit is not 40 hex characters"
    fi
else
    ZCOMMIT=${ZYGO_COMMIT:-${GITHUB_SHA:-}}
    [ -n "$ZCOMMIT" ] || ZCOMMIT=$(git -C "$ROOT" rev-parse HEAD) || fail "no zygo commit"
    case "$ZCOMMIT" in
    *[!0-9a-f]* | "") fail "the zygo commit is not 40 hex characters" ;;
    esac
    [ ${#ZCOMMIT} -eq 40 ] || fail "the zygo commit is not 40 hex characters"
fi
[ -f "$TREE/.claude-plugin/marketplace.json" ] || fail "no tree in $TREE (run scripts/build-marketplace.sh)"

W=$(mktemp -d)
trap 'rm -rf "$W"' EXIT
if [ -n "${ZYGO_MARKETPLACE_DEPLOY_KEY:-}" ]; then
    (umask 077 && printf '%s\n' "$ZYGO_MARKETPLACE_DEPLOY_KEY" >"$W/key")
    # ssh trusts only the host keys that GitHub publishes (https://api.github.com/meta, ssh_keys), and refuses any other.
    cat >"$W/known_hosts" <<'KEYS'
github.com ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl
github.com ecdsa-sha2-nistp256 AAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlzdHAyNTYAAABBBEmKSENjQEezOmxkZMy7opKgwFB9nkt5YRrYMjNuG5N87uRgg6CLrbo5wAdT/y6v0mKV0U2w0WZ2YB/++Tpockg=
github.com ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgQCj7ndNxQowgcQnjshcLrqPEiiphnt+VTTvDP6mHBL9j1aNUkY4Ue1gvwnGLVlOhGeYrnZaMgRK6+PKCUXaDbC7qtbW8gIkhL7aGCsOr/C56SJMy/BCZfxd1nWzAOxSDPgVsmerOBYfNqltV9/hWCqBywINIR+5dIg6JTJ72pcEpEjcYgXkE2YEFXV1JHnsKgbLWNlhScqb2UmyRkQyytRLtL+38TGxkxCflmO+5Z8CSSNY7GidjMIZ7Q4zMjA2n1nGrlTDkzwDCsw+wqFPGQA179cnfGWOWRVruj16z6XyvxvjJwbz0wQZ75XK5tKSb7FNyeIEs4TT4jk+S4dhPeAUC5y+bDYirYgM4GC7uEnztnZyaVWQ7B381AK4Qdrwt51ZqExKbQpTUNn+EjqoTwvqNj4kqx5QUCI0ThS/YkOxJCXmPUWZbhjpCg56i+2aB6CmK2JGhn57K5mj0MNdBXA4/WnwH6XoPWJzK5Nyu2zB3nAZp+S5hpQs+p1vN1/wsjk=
KEYS
    GIT_SSH_COMMAND="ssh -i $W/key -o IdentitiesOnly=yes -o StrictHostKeyChecking=yes -o UserKnownHostsFile=$W/known_hosts -o GlobalKnownHostsFile=/dev/null"
    export GIT_SSH_COMMAND
fi
GIT_TERMINAL_PROMPT=0
export GIT_TERMINAL_PROMPT

CLONE=$W/clone
git clone -q "$REMOTE" "$CLONE" 2>"$W/err" || fail "cannot clone the marketplace repository: $(tail -n 1 "$W/err")"
g() { git -C "$CLONE" "$@"; }
g symbolic-ref HEAD refs/heads/main

# The zygo commit named by the trailer of the commit that a ref names (empty: none).
trailer_of() {
    g log -1 --format='%(trailers:key=Zygo-Commit,valueonly)' "$1" | tr -d ' \n'
}

# 0: the tag exists at the remote; 1: it does not. Another result stops the script.
remote_has_tag() {
    out=$(git -C "$CLONE" ls-remote --tags origin "refs/tags/$TAG") || fail "cannot read the tags of the marketplace repository"
    [ -n "$out" ]
}

# Compute the git tree hash of a directory without touching the remote.
tree_hash_of() {
    local_tmp="$W/tree-idx"
    rm -rf "$local_tmp"
    mkdir -p "$local_tmp"
    cp -R "$1"/. "$local_tmp"/
    rm -rf "$local_tmp/.git"
    git -C "$local_tmp" init -q
    git -C "$local_tmp" add -A
    git -C "$local_tmp" write-tree
    rm -rf "$local_tmp"
}

# The tag exists: fetch it and check its trailer (binary release) or tree immutability (marketplace-only).
use_tag() {
    g fetch -q origin "refs/tags/$TAG:refs/tags/$TAG" || fail "cannot fetch the tag $TAG"
    if [ "$MARKETPLACE_ONLY" = yes ]; then
        want_tree=$(tree_hash_of "$TREE") || fail "cannot compute tree hash"
        have_tree=$(g rev-parse "$TAG^{tree}") || fail "cannot read tree of tag $TAG"
        [ "$have_tree" = "$want_tree" ] ||
            fail "the tag $TAG already exists with different content (immutable marketplace release)"
        printf 'publish-marketplace: the tag %s exists with the same tree; nothing published\n' "$TAG" >&2
    else
        have=$(trailer_of "$TAG^{commit}")
        [ "$have" = "$ZCOMMIT" ] ||
            fail "the tag $TAG exists with Zygo-Commit '$have', not $ZCOMMIT: the version was cut from another commit"
        printf 'publish-marketplace: the tag %s exists for this commit; nothing published\n' "$TAG" >&2
    fi
}

if remote_has_tag; then
    use_tag
else
    # Replace the content of the clone with the tree.
    for e in "$CLONE"/* "$CLONE"/.[!.]* "$CLONE"/..?*; do
        [ -e "$e" ] || [ -L "$e" ] || continue
        [ "$(basename "$e")" != .git ] || continue
        rm -rf "$e"
    done
    cp -R "$TREE"/. "$CLONE"/
    g add -A
    commit=no
    if ! g rev-parse -q --verify HEAD >/dev/null; then
        commit=yes
    elif ! g diff --cached --quiet; then
        commit=yes
    elif [ "$MARKETPLACE_ONLY" = no ] && [ "$(trailer_of HEAD)" != "$ZCOMMIT" ]; then
        commit=yes
    fi
    if [ "$commit" = yes ]; then
        if [ "$MARKETPLACE_ONLY" = yes ]; then
            if [ -n "$ZCOMMIT" ]; then
                g -c user.name=zygo-release -c user.email=zygo-release@users.noreply.github.com \
                    commit -q --allow-empty -m "marketplace $TAG" -m "Marketplace-Release: $TAG" -m "Zygo-Commit: $ZCOMMIT" || fail "cannot commit"
            else
                g -c user.name=zygo-release -c user.email=zygo-release@users.noreply.github.com \
                    commit -q --allow-empty -m "marketplace $TAG" -m "Marketplace-Release: $TAG" || fail "cannot commit"
            fi
        else
            g -c user.name=zygo-release -c user.email=zygo-release@users.noreply.github.com \
                commit -q --allow-empty -m "zygo $TAG" -m "Zygo-Commit: $ZCOMMIT" || fail "cannot commit"
        fi
        if ! g push -q origin HEAD:refs/heads/main 2>"$W/err"; then
            # A run of the same commit may have pushed first (main is not a fast-forward now): when the remote
            # has the tag, its trailer decides (MK§6.10); otherwise the push failed for another reason.
            if remote_has_tag; then
                use_tag
                commit=tag
            else
                fail "cannot push main: $(tail -n 1 "$W/err")"
            fi
        fi
    fi
    if [ "$commit" != tag ]; then
        g tag "$TAG" HEAD || fail "cannot make the tag $TAG"
    fi
    if [ "$commit" != tag ] && ! g push -q origin "refs/tags/$TAG:refs/tags/$TAG" 2>"$W/err"; then
        # Another run may have pushed the tag first: then its trailer decides.
        if remote_has_tag; then
            g tag -d "$TAG" >/dev/null
            use_tag
        else
            fail "cannot push the tag $TAG: $(tail -n 1 "$W/err")"
        fi
    fi
fi

# The pin comes from a new clone of the tag, so that it names what GitHub serves.
PINCLONE=$W/pinclone
git clone -q --branch "$TAG" "$REMOTE" "$PINCLONE" 2>"$W/err" || fail "cannot clone the tag $TAG: $(tail -n 1 "$W/err")"
PINCOMMIT=$(git -C "$PINCLONE" rev-parse HEAD) || fail "no commit in the clone of the tag"
if [ -n "${PIN_DIGESTS:-}" ]; then
    $PIN_DIGESTS render "$PINCLONE" "$TAG" "$PINCOMMIT" >"$W/pin.toml" || fail "pin_digests failed"
elif [ "$MARKETPLACE_ONLY" = yes ]; then
    printf 'ref = "%s"\ncommit = "%s"\n' "$TAG" "$PINCOMMIT" >"$W/pin.toml"
else
    cargo run -q --locked --manifest-path "$ROOT/Cargo.toml" -p zygo-plugins --example pin_digests -- \
        render "$PINCLONE" "$TAG" "$PINCOMMIT" >"$W/pin.toml" || fail "pin_digests failed"
fi
[ -s "$W/pin.toml" ] || fail "the pin file is empty"
mv "$W/pin.toml" "$PIN_OUT"
printf 'publish-marketplace: %s %s\n' "$PIN_OUT" "$PINCOMMIT" >&2
