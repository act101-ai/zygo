#!/bin/sh
# Tests of scripts/publish-marketplace.sh (MK§9 slice MK-5) against a local bare repository in place of GitHub.
# The tree is a small stub; the pin tool is a stub that prints the ref and the commit it is given.
#   1. No tag: one commit `zygo <tag>` with the trailer, `main` and the tag pushed, the pin names the tag commit;
#      a second run gives the same pin and changes nothing.
#   2. The tag exists with the same trailer: nothing is published; the pin is the same.
#   3. The tag exists with another trailer: exit 1, one line, no pin file, nothing pushed.
#   4. An unchanged tree: no new commit when the head holds this trailer (main pushed, tag lost); an empty commit
#      with the trailer when the head holds another one; a second run after each gives the same pin.
#   5. A changed tree under a new tag: one new commit on top, no force.
#   6. Two runs of one commit at the same moment: the push of `main` is refused because the other run pushed first
#      (a hook of the remote refuses it and puts the other run's tag there): the run reads that tag, with the same
#      trailer it exits 0 with the pin, with another trailer it exits 1; the same when only the push of the tag is
#      refused (the existing tag fallback).
#   7. A bad tag and a missing tree are refused.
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
check() { # check <name> <command...>
	name=$1
	shift
	if "$@"; then ok "$name"; else bad "$name"; fi
}

A=$(printf 'a' | sha1sum | cut -d' ' -f1)
B=$(printf 'b' | sha1sum | cut -d' ' -f1)

cat >"$T/pin-stub" <<'STUB'
#!/bin/sh
# render <tree> <ref> <commit>
[ "$1" = render ] && [ -f "$2/.claude-plugin/marketplace.json" ] || exit 1
printf 'ref = "%s"\ncommit = "%s"\n' "$3" "$4"
STUB
chmod +x "$T/pin-stub"

mktree() { # mktree <dir> <content>
	mkdir -p "$1/.claude-plugin" "$1/plugins/x"
	printf '{"name":"zygo","plugins":[]}\n' >"$1/.claude-plugin/marketplace.json"
	printf '%s\n' "$2" >"$1/plugins/x/file"
	printf 'readme\n' >"$1/README.md"
}
newremote() { # newremote <name>: an empty bare repository
	git init -q --bare "$T/$1.git"
	printf '%s\n' "$T/$1.git"
}
run() { # run <remote> <tag> <zygo commit> <tree> <pin out>
	ZYGO_MARKETPLACE_REMOTE=$1 ZYGO_COMMIT=$3 MARKETPLACE_OUT=$4 MARKETPLACE_PIN_OUT=$5 PIN_DIGESTS="$T/pin-stub" \
		sh scripts/publish-marketplace.sh "$2" 2>"$T/err.log"
}
count() { git -C "$1" rev-list --count refs/heads/main; }
tagcommit() { git -C "$1" rev-parse "refs/tags/$2^{commit}"; }
trailer() { git -C "$1" log -1 --format='%(trailers:key=Zygo-Commit,valueonly)' "$2" | tr -d ' \n'; }
pincommit() { sed -n 's/^commit = "\(.*\)"/\1/p' "$1"; }

mktree "$T/tree1" one
mktree "$T/tree2" two

# 1. no tag
R=$(newremote r1)
if run "$R" v1.0.0 "$A" "$T/tree1" "$T/pin1.toml"; then ok "no tag: exit 0"; else
	cat "$T/err.log"
	bad "no tag: exit 0"
fi
check "no tag: one commit on main" [ "$(count "$R")" = 1 ]
check "no tag: subject is zygo v1.0.0" [ "$(git -C "$R" log -1 --format=%s refs/heads/main)" = "zygo v1.0.0" ]
check "no tag: the trailer names the zygo commit" [ "$(trailer "$R" refs/heads/main)" = "$A" ]
check "no tag: the tag names the main commit" [ "$(tagcommit "$R" v1.0.0)" = "$(git -C "$R" rev-parse refs/heads/main)" ]
check "no tag: the tree is the content" [ "$(git -C "$R" show refs/heads/main:plugins/x/file)" = one ]
check "no tag: the pin names the tag commit" [ "$(pincommit "$T/pin1.toml")" = "$(tagcommit "$R" v1.0.0)" ]
check "no tag: the pin names the ref" grep -q '^ref = "v1.0.0"$' "$T/pin1.toml"

# 2. the tag exists with the same trailer; the second run of case 1
if run "$R" v1.0.0 "$A" "$T/tree1" "$T/pin1b.toml"; then ok "same trailer: exit 0"; else
	cat "$T/err.log"
	bad "same trailer: exit 0"
fi
check "same trailer: no new commit" [ "$(count "$R")" = 1 ]
check "same trailer: the same pin" cmp -s "$T/pin1.toml" "$T/pin1b.toml"
# a changed tree with the tag present and the same trailer: still nothing published
if run "$R" v1.0.0 "$A" "$T/tree2" "$T/pin1c.toml"; then ok "same trailer, other tree: exit 0"; else bad "same trailer, other tree: exit 0"; fi
check "same trailer, other tree: nothing published" [ "$(git -C "$R" show refs/heads/main:plugins/x/file)" = one ]
check "same trailer, other tree: the same pin" cmp -s "$T/pin1.toml" "$T/pin1c.toml"

# 3. the tag exists with another trailer
before=$(git -C "$R" for-each-ref --format='%(refname) %(objectname)')
rm -f "$T/pin3.toml"
if run "$R" v1.0.0 "$B" "$T/tree1" "$T/pin3.toml"; then bad "other trailer: exit non-zero"; else ok "other trailer: exit non-zero"; fi
check "other trailer: one line" [ "$(wc -l <"$T/err.log" | tr -d ' ')" = 1 ]
check "other trailer: the line names the tag" grep -q 'v1.0.0' "$T/err.log"
check "other trailer: no pin file" [ ! -e "$T/pin3.toml" ]
check "other trailer: nothing pushed" [ "$(git -C "$R" for-each-ref --format='%(refname) %(objectname)')" = "$before" ]

# 4. an unchanged tree
#    a. the head holds this trailer and has no tag (main pushed, the run failed before the tag)
R4=$(newremote r4)
git clone -q "$R" "$T/seed" 2>/dev/null
git -C "$T/seed" push -q "$R4" refs/heads/main:refs/heads/main
check "unchanged tree (lost tag): the remote has no tag" [ -z "$(git -C "$R4" tag)" ]
if run "$R4" v1.0.0 "$A" "$T/tree1" "$T/pin4a.toml"; then ok "unchanged tree (lost tag): exit 0"; else
	cat "$T/err.log"
	bad "unchanged tree (lost tag): exit 0"
fi
check "unchanged tree (lost tag): no new commit" [ "$(count "$R4")" = 1 ]
check "unchanged tree (lost tag): the tag is pushed" [ "$(tagcommit "$R4" v1.0.0)" = "$(git -C "$R4" rev-parse refs/heads/main)" ]
check "unchanged tree (lost tag): the same pin as the first run" cmp -s "$T/pin1.toml" "$T/pin4a.toml"
run "$R4" v1.0.0 "$A" "$T/tree1" "$T/pin4a2.toml"
check "unchanged tree (lost tag): a second run gives the same pin" cmp -s "$T/pin4a.toml" "$T/pin4a2.toml"
#    b. the head holds another trailer: a new tag needs a commit that names this zygo commit
if run "$R4" v1.0.1 "$B" "$T/tree1" "$T/pin4b.toml"; then ok "unchanged tree (new version): exit 0"; else
	cat "$T/err.log"
	bad "unchanged tree (new version): exit 0"
fi
check "unchanged tree (new version): one empty commit" [ "$(count "$R4")" = 2 ]
check "unchanged tree (new version): the trailer names the new commit" [ "$(trailer "$R4" v1.0.1^{commit})" = "$B" ]
check "unchanged tree (new version): the tree did not change" [ "$(git -C "$R4" rev-parse v1.0.1^{tree})" = "$(git -C "$R4" rev-parse v1.0.0^{tree})" ]
run "$R4" v1.0.1 "$B" "$T/tree1" "$T/pin4b2.toml"
check "unchanged tree (new version): a second run gives the same pin" cmp -s "$T/pin4b.toml" "$T/pin4b2.toml"
check "unchanged tree (new version): the second run adds no commit" [ "$(count "$R4")" = 2 ]

# 5. a changed tree under a new tag
if run "$R" v1.1.0 "$B" "$T/tree2" "$T/pin5.toml"; then ok "changed tree: exit 0"; else
	cat "$T/err.log"
	bad "changed tree: exit 0"
fi
check "changed tree: one commit on top" [ "$(count "$R")" = 2 ]
check "changed tree: the old tag stays" [ "$(trailer "$R" v1.0.0^{commit})" = "$A" ]
check "changed tree: the content is the new tree" [ "$(git -C "$R" show v1.1.0:plugins/x/file)" = two ]
check "changed tree: the pin names the new tag commit" [ "$(pincommit "$T/pin5.toml")" = "$(tagcommit "$R" v1.1.0)" ]
run "$R" v1.1.0 "$B" "$T/tree2" "$T/pin5b.toml"
check "changed tree: a second run gives the same pin" cmp -s "$T/pin5.toml" "$T/pin5b.toml"
check "changed tree: a file removed from the tree is removed from the clone" sh -c '
	rm -rf "$1/plugins/x" && mkdir -p "$1/plugins/y" && printf z >"$1/plugins/y/file"
	ZYGO_MARKETPLACE_REMOTE=$2 ZYGO_COMMIT=$3 MARKETPLACE_OUT=$1 MARKETPLACE_PIN_OUT=$4 PIN_DIGESTS=$5 \
		sh scripts/publish-marketplace.sh v1.2.0 2>/dev/null &&
	[ -z "$(git -C "$2" ls-tree -r --name-only v1.2.0 | grep "plugins/x")" ]' _ "$T/tree2" "$R" "$A" "$T/pin5c.toml" "$T/pin-stub"

# 6. the other run was first
#    The hook of the remote refuses the push of the ref $2 and, as the other run, puts the tag v7.0.0 of the remote $3 there.
mkhook() { # mkhook <remote> <ref> <other remote>
	cat >"$1/hooks/pre-receive" <<HOOK
#!/bin/sh
while read old new ref; do
	if [ "\$ref" = "$2" ]; then
		unset GIT_QUARANTINE_PATH GIT_OBJECT_DIRECTORY GIT_ALTERNATE_OBJECT_DIRECTORIES
		git fetch -q "$3" refs/tags/v7.0.0:refs/tags/v7.0.0
		exit 1
	fi
done
exit 0
HOOK
	chmod +x "$1/hooks/pre-receive"
}
RX=$(newremote rx)
run "$RX" v7.0.0 "$A" "$T/tree1" "$T/pin6x.toml"
RY=$(newremote ry)
run "$RY" v7.0.0 "$B" "$T/tree1" "$T/pin6y.toml"
for what in main tag; do
	if [ "$what" = main ]; then ref=refs/heads/main; else ref=refs/tags/v7.0.0; fi
	R7=$(newremote "r7$what")
	mkhook "$R7" "$ref" "$RX"
	if run "$R7" v7.0.0 "$A" "$T/tree1" "$T/pin7$what.toml"; then ok "push of $what refused, same trailer: exit 0"; else
		cat "$T/err.log"
		bad "push of $what refused, same trailer: exit 0"
	fi
	check "push of $what refused, same trailer: the pin names the tag commit" [ "$(pincommit "$T/pin7$what.toml")" = "$(tagcommit "$R7" v7.0.0)" ]
	check "push of $what refused, same trailer: the tag is the one of the other run" [ "$(tagcommit "$R7" v7.0.0)" = "$(tagcommit "$RX" v7.0.0)" ]
	check "push of $what refused, same trailer: the pin names the ref" grep -q '^ref = "v7.0.0"$' "$T/pin7$what.toml"
	R7=$(newremote "r7b$what")
	mkhook "$R7" "$ref" "$RY"
	rm -f "$T/pin7b$what.toml"
	if run "$R7" v7.0.0 "$A" "$T/tree1" "$T/pin7b$what.toml"; then bad "push of $what refused, other trailer: exit non-zero"; else ok "push of $what refused, other trailer: exit non-zero"; fi
	check "push of $what refused, other trailer: the line names the tag" grep -q 'v7.0.0' "$T/err.log"
	check "push of $what refused, other trailer: no pin file" [ ! -e "$T/pin7b$what.toml" ]
done
#    A refused push of main with no tag at the remote still fails.
R7=$(newremote r7n)
printf '#!/bin/sh\nexit 1\n' >"$R7/hooks/pre-receive"
chmod +x "$R7/hooks/pre-receive"
if run "$R7" v7.0.0 "$A" "$T/tree1" "$T/pin7n.toml"; then bad "push of main refused, no tag: exit non-zero"; else ok "push of main refused, no tag: exit non-zero"; fi
check "push of main refused, no tag: the line says so" grep -q 'cannot push main' "$T/err.log"
check "push of main refused, no tag: no pin file" [ ! -e "$T/pin7n.toml" ]

# 7. bad input
if sh scripts/publish-marketplace.sh 'main' 2>/dev/null; then bad "a tag that is not v<digit> is refused"; else ok "a tag that is not v<digit> is refused"; fi
if sh scripts/publish-marketplace.sh 'v1;rm' 2>/dev/null; then bad "a tag with a bad character is refused"; else ok "a tag with a bad character is refused"; fi
if sh scripts/publish-marketplace.sh 2>/dev/null; then bad "no tag is refused"; else ok "no tag is refused"; fi
R6=$(newremote r6)
if run "$R6" v2.0.0 "$A" "$T/none" "$T/pin6.toml"; then bad "a missing tree is refused"; else ok "a missing tree is refused"; fi
check "a missing tree: nothing pushed" [ -z "$(git -C "$R6" for-each-ref)" ]
if run "$T/absent.git" v2.0.0 "$A" "$T/tree1" "$T/pin6.toml"; then bad "an unreachable remote is refused"; else ok "an unreachable remote is refused"; fi
check "an unreachable remote: no pin file" [ ! -e "$T/pin6.toml" ]

# 8. independent marketplace-only release (D12): immutable tag without binary-tag collision or Zygo-Commit requirement
mktree "$T/tree8" two8
RM=$(newremote rm)
if run "$RM" v1.3.0 "$A" "$T/tree1" "$T/pin8_base.toml"; then ok "marketplace-only baseline v1.3.0: exit 0"; else
	cat "$T/err.log"
	bad "marketplace-only baseline v1.3.0: exit 0"
fi
base_v130=$(tagcommit "$RM" v1.3.0)
if ZYGO_MARKETPLACE_REMOTE="$RM" MARKETPLACE_OUT="$T/tree8" MARKETPLACE_PIN_OUT="$T/pin8_mp.toml" \
	sh scripts/publish-marketplace.sh --marketplace-only marketplace-v1.3.1 2>"$T/err.log"; then
	ok "marketplace-only marketplace-v1.3.1: exit 0"
else
	cat "$T/err.log"
	bad "marketplace-only marketplace-v1.3.1: exit 0"
fi
check "marketplace-only: baseline v1.3.0 unchanged" [ "$(tagcommit "$RM" v1.3.0)" = "$base_v130" ]
check "marketplace-only: no binary v1.3.1 tag created" [ -z "$(git -C "$RM" tag -l v1.3.1)" ]
check "marketplace-only: marketplace-v1.3.1 created" [ -n "$(git -C "$RM" tag -l marketplace-v1.3.1)" ]
check "marketplace-only: subject is marketplace marketplace-v1.3.1" [ "$(git -C "$RM" log -1 --format=%s marketplace-v1.3.1^{commit})" = "marketplace marketplace-v1.3.1" ]
check "marketplace-only: tree is tree8" [ "$(git -C "$RM" show marketplace-v1.3.1:plugins/x/file)" = two8 ]
# Re-running with same tree is idempotent.
if ZYGO_MARKETPLACE_REMOTE="$RM" MARKETPLACE_OUT="$T/tree8" MARKETPLACE_PIN_OUT="$T/pin8_mp2.toml" \
	sh scripts/publish-marketplace.sh --marketplace-only marketplace-v1.3.1 2>"$T/err.log"; then
	ok "marketplace-only same tree: exit 0"
else
	cat "$T/err.log"
	bad "marketplace-only same tree: exit 0"
fi
check "marketplace-only same tree: no new commit" [ "$(count "$RM")" = 2 ]
# Re-running with different tree is refused (immutable tag).
mktree "$T/tree3" three
rm -f "$T/pin8_mp3.toml"
if ZYGO_MARKETPLACE_REMOTE="$RM" MARKETPLACE_OUT="$T/tree3" MARKETPLACE_PIN_OUT="$T/pin8_mp3.toml" \
	sh scripts/publish-marketplace.sh --marketplace-only marketplace-v1.3.1 2>"$T/err.log"; then
	bad "marketplace-only different tree: exit non-zero"
else
	ok "marketplace-only different tree: exit non-zero"
fi
check "marketplace-only different tree: no pin file" [ ! -e "$T/pin8_mp3.toml" ]

if [ "$fails" -ne 0 ]; then
	echo "$fails failed"
	exit 1
fi
echo "all passed"
