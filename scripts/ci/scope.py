#!/usr/bin/env python3
"""Selects the workspace crates that CI tests for a change.

Usage: scope.py <base-ref>          (changed files from `git -c core.quotePath=false diff -z --name-only --no-renames
                                     <base>...HEAD`, split on NUL, so a non-ASCII name is not C-quoted)
       scope.py --files <path>...   (changed files given on the command line)

Prints one line on stdout:
  all                   test the whole workspace
  none                  test no crate
  -p <crate> ...        test these crates

A change to a file in ALL_FILES or under ALL_PREFIXES selects `all`. Else a crate is selected when a changed file is
under its manifest directory, or when it reads a changed file from outside its directory (OUTSIDE_READS). Then every
workspace crate that depends on a selected crate (normal, dev or build dependency, transitively) is selected too.
Last, two crates are added alone (not their dependents), because only one of their tests reads these files:
  - zygo-core, when a changed file is in a crate that docs/conformance/*.toml cites as `test:` evidence, is another
    cited `crates/...` or `fixtures/...` path, or is in the fixtures folder of a client that has a grade file there
    (its conformance test; conformance_reads);
  - zygo (SCAN_CRATE), when a changed file is outside crates/ and outside docs/ (tests/forbidden_content.rs scans
    every tracked file).
A file under docs/ that no table names selects nothing.

Fixtures: no entry names the whole of fixtures/. Each folder fixtures/<folder> has its own OUTSIDE_READS entries, with
the crates that read that folder. So a file in a fixtures folder that no crate reads (a new capture folder, for
example) selects zygo alone, for the scan. A crate that starts to read a fixtures folder needs an entry for it;
scope_test.py fails until the entry is there.
"""

import argparse
import json
import os
import subprocess
import sys
import tomllib

# A change to one of these files, or to a file under one of these folders, can change every crate.
# .github/workflows/ci.yml is here so that a change to the workflow runs the test jobs it changes.
ALL_FILES = ("Cargo.lock", "Cargo.toml", ".github/workflows/ci.yml")
ALL_PREFIXES = ("rust-toolchain", ".cargo/")

# The files (or folders) outside a crate's own directory that the crate reads at build or test time:
# include_str!/include_bytes!, CARGO_MANIFEST_DIR joins, repository-root helpers and Cargo target paths.
# scope_test.py scans the crate sources and fails when a crate reads a path that this table does not cover.
# Known exception: tests/forbidden_content.rs (crate zygo) reads every tracked file with `git ls-files`; it is not
# listed per file. select() adds zygo alone (SCAN_CRATE) for a changed file outside crates/ and docs/; a change in
# crates/ runs the owner's tests, and a docs-only change runs no test, as before.
# zygo-core's conformance tests (tests/conformance.rs, conformance_tree) read docs/conformance/, docs/conformance.md,
# docs/conformance.json and the docs/premises.md and docs/live-checks.md headers; these are listed.
# The `crates/<crate>/...` paths that their evidence cites (the whole crates/<crate>/ folder for a cited test there),
# the `fixtures/...` files that it cites and the folder fixtures/<client> of each client are read from
# docs/conformance/*.toml at run time (conformance_reads), so that list does not go stale; they select zygo-core
# alone, without its dependents.
# Fixtures: there is no entry for `fixtures` itself. An entry is `fixtures/<folder>` or a path below it, and lists
# the crates that read a file there. Several crates read fixtures through a helper that joins a relative path to
# `fixtures/` (`fn fixture(rel: &str)`); the folders that they read are the first arguments of the calls of that
# helper, and scope_test.py resolves those calls. An entry for `fixtures` would select its crates, and through
# zygo-core's dependents almost every crate, for a capture that no crate reads. A folder without an entry
# (fixtures/tmux and fixtures/mail-sync: the sources name them in comments only) selects zygo alone, for the scan.
# Add a crate to `fixtures/<folder>` when it starts to read that folder; do not add an entry for `fixtures`.
OUTSIDE_READS = (
    (".gitattributes", ("zygo-hooks",)),
    ("crates/zygo-hooks/src/mail.rs", ("zygo-mail-sync",)),
    ("docs/conformance", ("zygo-core",)),
    ("docs/conformance.json", ("zygo-core",)),
    ("docs/conformance.md", ("zygo-core",)),
    ("docs/decisions/README.md", ("zygo-work",)),
    ("docs/live-checks.md", ("zygo-core",)),
    ("docs/passthrough.md", ("zygo-proxy",)),
    ("docs/premises.md", ("zygo-config", "zygo-core", "zygo-hooks")),
    ("docs/specs/2026-11-18-zygo-design.md", ("zygo-config",)),
    ("README.md", ("zygo-proxy",)),
    ("fixtures/act-lite", ("zygo", "zygo-launch", "zygo-plugins", "zygo-work")),
    ("fixtures/act101-marketplace", ("zygo-plugins",)),
    ("fixtures/claude-code", ("zygo", "zygo-hooks", "zygo-launch", "zygo-redact", "zygo-workspace")),
    ("fixtures/claude-code/hooks", ("zygo-work",)),
    ("fixtures/claude-code/q7", ("zygo-proxy",)),
    ("fixtures/claude-code/requests", ("zygo-proxy",)),
    ("fixtures/claude-code/sse", ("zygo-proxy",)),
    ("fixtures/codex", ("zygo-proxy",)),
    ("fixtures/opencode", ("zygo", "zygo-hooks", "zygo-launch", "zygo-workspace")),
    ("fixtures/shaping", ("zygo-hooks", "zygo-results")),
    # `#[path = "../../zygo/tests/common/mod.rs"]` (stub_member.rs) and `…/dead_port/mod.rs` (serve_client.rs).
    ("crates/zygo/tests/common", ("zygo-launch",)),
    ("crates/zygo/tests/dead_port", ("zygo-launch",)),
    ("scripts/fixtures/capture-shaping.sh", ("zygo-hooks",)),
    ("scripts/pin-builtin-marketplace.sh", ("zygo-plugins",)),
    ("tests/forbidden_content.rs", ("zygo",)),
)


CONFORMANCE_DIR = "docs/conformance"
CONFORMANCE_CRATE = "zygo-core"


def conformance_reads(root):
    """(path, ("zygo-core",)) entries for the `crates/...` and `fixtures/...` paths that docs/conformance/*.toml
    gives to zygo-core's conformance test.

    zygo-core's conformance test (tests/conformance, conformance_tree) checks each `test:crates/<crate>/<file>.rs::<fn>`
    evidence item: the file exists, the fn is a test, it is not ignored and a CI target compiles it. To decide that,
    it reads the crate's Cargo.toml (crate_manifest), the test target roots under tests/ and the `mod` tree of
    src/lib.rs or src/main.rs that reaches the file (reach), with their cfg and ignore attributes. So a `test:` item in
    `crates/<crate>/` gives the whole crate folder `crates/<crate>`. Any other string value that starts with
    `crates/` is taken as a path (up to `::`, if any) and matches that file only.
    The test reads each `fixture:fixtures/<path>` evidence file (it is a regular file, not a link, and not trivial),
    and checks that the folder fixtures/<client id> of each client has an entry (check item 9). The clients are
    `Agent::ALL`; the test fails when a client has no grade file `<client id>.toml` or a grade file names another
    client, so the `client` values of the grade files are the client ids. So a `fixture:` item gives that file, and
    a `.toml` file with a top-level `client` string gives the folder `fixtures/<client>`.
    select() takes these as `alone_reads`: they select zygo-core alone, not its dependents, because only zygo-core's
    conformance test reads them.
    """
    folder = os.path.join(root, CONFORMANCE_DIR)
    if not os.path.isdir(folder):
        return ()
    paths, prefixes = set(), set()

    def walk(v):
        if isinstance(v, dict):
            for x in v.values():
                walk(x)
        elif isinstance(v, list):
            for x in v:
                walk(x)
        elif isinstance(v, str):
            if v.startswith("fixture:fixtures/"):
                paths.add(v[len("fixture:"):])
                return
            s = v[len("test:"):] if v.startswith("test:") else v
            if not s.startswith("crates/"):
                return
            path = s.split("::", 1)[0]
            parts = path.split("/")
            if v.startswith("test:") and len(parts) > 2:
                prefixes.add("/".join(parts[:2]))
            else:
                paths.add(path)

    for name in sorted(os.listdir(folder)):
        if name.endswith(".toml"):
            with open(os.path.join(folder, name), "rb") as fh:
                doc = tomllib.load(fh)
            walk(doc)
            client = doc.get("client")
            if isinstance(client, str) and client and "/" not in client and client not in (".", ".."):
                prefixes.add("fixtures/" + client)
    paths = {p for p in paths if not any(under(p, d) for d in prefixes)} | prefixes
    return tuple((p, (CONFORMANCE_CRATE,)) for p in sorted(paths))


def under(path, entry):
    """True when `path` is `entry` or is inside the folder `entry`."""
    return path == entry or path.startswith(entry.rstrip("/") + "/")


def is_all_trigger(path):
    return path in ALL_FILES or any(path.startswith(p) for p in ALL_PREFIXES)


def rel_posix(path, root):
    rel = os.path.relpath(path, root).replace(os.sep, "/")
    return "" if rel == "." else rel


def members_from_metadata(meta):
    """{name: {"dir": repo-relative manifest dir, "deps": set of member names}} from `cargo metadata` JSON."""
    root = meta["workspace_root"]
    ids = set(meta["workspace_members"])
    pkgs = [p for p in meta["packages"] if p["id"] in ids]
    dirs = {os.path.normcase(os.path.normpath(os.path.dirname(p["manifest_path"]))): p["name"] for p in pkgs}
    members = {}
    for p in pkgs:
        deps = set()
        for d in p["dependencies"]:
            if d.get("path"):
                dep = dirs.get(os.path.normcase(os.path.normpath(d["path"])))
                if dep and dep != p["name"]:
                    deps.add(dep)
        members[p["name"]] = {"dir": rel_posix(os.path.dirname(p["manifest_path"]), root), "deps": deps}
    return members


def owner(path, members):
    """The member whose manifest directory holds `path` (the deepest one), or None."""
    best = None
    for name, m in members.items():
        if m["dir"] and under(path, m["dir"]) and (best is None or len(m["dir"]) > len(members[best]["dir"])):
            best = name
    return best


def dependents_closure(selected, members):
    """`selected` plus every member that depends on one of them, transitively."""
    out = set(selected)
    changed = True
    while changed:
        changed = False
        for name, m in members.items():
            if name not in out and m["deps"] & out:
                out.add(name)
                changed = True
    return out


SCAN_CRATE = "zygo"


def select(files, members, outside_reads=OUTSIDE_READS, alone_reads=(), scan_crate=SCAN_CRATE):
    """"all", or the set of member names to test (empty for none). A file under an `outside_reads` entry selects its
    crates and their dependents; a file under an `alone_reads` entry selects its crates only, added after the
    dependents closure. A file outside crates/ and docs/ adds `scan_crate` alone, when it is a member."""
    selected, alone = set(), set()
    for f in files:
        f = f.replace("\\", "/")
        if is_all_trigger(f):
            return "all"
        if not under(f, "crates") and not under(f, "docs") and scan_crate in members:
            alone.add(scan_crate)
        o = owner(f, members)
        if o:
            selected.add(o)
        for entry, crates in outside_reads:
            if under(f, entry):
                selected.update(c for c in crates if c in members)
        for entry, crates in alone_reads:
            if under(f, entry):
                alone.update(c for c in crates if c in members)
    return dependents_closure(selected, members) | alone


def render(selection):
    if selection == "all":
        return "all"
    if not selection:
        return "none"
    return " ".join("-p " + n for n in sorted(selection))


def run(cmd, cwd):
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True).stdout


def split_z(data):
    """The names in NUL-separated `git … -z` output (bytes), decoded as UTF-8."""
    return [n for n in data.decode("utf-8", "surrogateescape").split("\0") if n]


def changed_files(base, root):
    """The files changed in `<base>...HEAD`, as git stores their names (no C-quoting)."""
    out = subprocess.run(["git", "-c", "core.quotePath=false", "diff", "-z", "--name-only", "--no-renames",
                          base + "...HEAD"], cwd=root, check=True, capture_output=True).stdout
    return split_z(out)


def main(argv):
    ap = argparse.ArgumentParser(description="Select the crates that CI tests for a change.")
    ap.add_argument("base", nargs="?", help="the base ref; the changed files are <base>...HEAD")
    ap.add_argument("--files", nargs="*", help="the changed files, in place of a git diff")
    args = ap.parse_args(argv)
    if args.files is None and not args.base:
        ap.error("give a base ref or --files")
    root = run(["git", "rev-parse", "--show-toplevel"], os.getcwd()).strip()
    if args.files is not None:
        files = args.files
    else:
        files = changed_files(args.base, root)
    meta = json.loads(run(["cargo", "metadata", "--format-version", "1", "--no-deps"], root))
    print(render(select(files, members_from_metadata(meta), OUTSIDE_READS, conformance_reads(root))))


if __name__ == "__main__":
    main(sys.argv[1:])
