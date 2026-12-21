#!/usr/bin/env python3
"""Tests for scope.py. Run: python3 scripts/ci/scope_test.py"""

import base64
import bisect
import contextlib
import functools
import hashlib
import io
import json
import os
import posixpath
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scope  # noqa: E402

ROOT = "/ws"


def pkg(name, deps=(), dev=()):
    """A `cargo metadata --no-deps` package for crates/<name> with path deps `deps` and dev path deps `dev`."""
    d = [{"name": n, "kind": None, "path": ROOT + "/crates/" + n} for n in deps]
    d += [{"name": n, "kind": "dev", "path": ROOT + "/crates/" + n} for n in dev]
    d.append({"name": "serde", "kind": None})  # a registry dependency: no path
    return {"id": name + " 0.1.0", "name": name, "manifest_path": ROOT + "/crates/" + name + "/Cargo.toml", "dependencies": d}


# core <- mid <- app ; core <- tool (dev dep) ; solo stands alone. app and tool have no dependents.
FIXTURE = {
    "workspace_root": ROOT,
    "workspace_members": ["core 0.1.0", "mid 0.1.0", "app 0.1.0", "tool 0.1.0", "solo 0.1.0"],
    "packages": [
        pkg("core"),
        pkg("mid", deps=["core"]),
        pkg("app", deps=["mid"], dev=["app"]),
        pkg("tool", dev=["core"]),
        pkg("solo"),
    ],
}
TABLE = (("docs/shared.md", ("mid",)), ("fixtures/solo", ("solo",)))


class ConformanceReads(unittest.TestCase):
    """zygo-core's conformance test reads each file that docs/conformance/*.toml cites as evidence."""

    def write(self, root, name, text):
        os.makedirs(os.path.join(root, "docs", "conformance"), exist_ok=True)
        with open(os.path.join(root, "docs", "conformance", name), "w", encoding="utf-8") as fh:
            fh.write(text)

    def test_reads_the_crates_paths_that_evidence_cites(self):
        with tempfile.TemporaryDirectory() as root:
            self.write(root, "a.toml", 'client = "a"\n[[cell]]\nevidence = ["test:crates/x/tests/t.rs::f", '
                                       '"fixture:fixtures/a/b.json", "premise:docs/premises.md#Q1"]\n'
                                       '[[cell]]\nevidence = ["test:crates/y/src/lib.rs::g"]\nnote = "crates/z/src/m.rs"\n')
            self.write(root, "b.toml", '[[cell]]\nevidence = ["test:crates/x/tests/sub/u.rs::h"]\n'
                                       'note = "crates/x/tests/common/mod.rs"\n')
            self.write(root, "notes.md", "test:crates/w/tests/u.rs::f\n")
            # A `test:` citation in crates/<c>/ gives the whole crate folder; other cited paths stay exact.
            # The grade file of client `a` gives the folder fixtures/a, which holds the cited fixtures/a/b.json.
            self.assertEqual(scope.conformance_reads(root), (
                ("crates/x", ("zygo-core",)),
                ("crates/y", ("zygo-core",)),
                ("crates/z/src/m.rs", ("zygo-core",)),
                ("fixtures/a", ("zygo-core",)),
            ))

    def test_reads_the_fixture_files_that_evidence_cites_and_each_client_folder(self):
        with tempfile.TemporaryDirectory() as root:
            # A file with no `client` (the registry) gives no folder; its `fixture:` citations stay exact.
            self.write(root, "capabilities.toml", '[[cell]]\nevidence = ["fixture:fixtures/other/x.json"]\n'
                                                  'note = "fixtures/other/not-evidence.json"\n')
            self.write(root, "b.toml", 'client = "b"\n[[cell]]\nevidence = ["fixture:fixtures/c/y.json"]\n')
            self.write(root, "bad.toml", 'client = "../x"\n')
            self.assertEqual(scope.conformance_reads(root), (
                ("fixtures/b", ("zygo-core",)),
                ("fixtures/c/y.json", ("zygo-core",)),
                ("fixtures/other/x.json", ("zygo-core",)),
            ))
    def test_cited_path_without_a_test_citation_stays_exact(self):
        with tempfile.TemporaryDirectory() as root:
            self.write(root, "a.toml", 'note = "crates/x/tests/t.rs"\n')
            self.assertEqual(scope.conformance_reads(root), (("crates/x/tests/t.rs", ("zygo-core",)),))

    def test_no_conformance_folder_reads_nothing(self):
        with tempfile.TemporaryDirectory() as root:
            self.assertEqual(scope.conformance_reads(root), ())


# ---- The outside-read table against the real crate sources ----

INCLUDE = re.compile(r'include(?:_str|_bytes)?!\(\s*"([^"]+)"')
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')
HELPER = re.compile(r'(?<![.\w])(?:\w+::)?(?:repo|root|repo_root|ws_root|workspace_root)\(\)')
ROOT_VAR = re.compile(r'\blet\s+(?:mut\s+)?(\w+)\s*=\s*&?\s*(?:\w+::)?(?:repo|root|repo_root|ws_root|workspace_root)\(\)\s*;')
TARGET_PATH = re.compile(r'^\s*path\s*=\s*"([^"]+)"')
# `#[path = "…"]`, and `#[cfg_attr(<condition>, path = "…")]`.
PATH_ATTR = re.compile(r'#!?\[\s*(?:cfg_attr\s*\(.*?,\s*)?path\s*=\s*"([^"]+)"')
FN = re.compile(r'\bfn\s+(\w+)\s*(?:<[^>]*>)?\(\s*(\w+)\s*:')
JOIN_IDENT = re.compile(r'\)?\s*\.join\(\s*&?\s*(\w+)\s*\)')
LITERAL_ARG = re.compile(r'\s*(?:&\s*)?(?:format!\(\s*)?"((?:[^"\\]|\\.)*)"')


def repo_root():
    return subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=os.path.dirname(os.path.abspath(__file__)),
                          check=True, capture_output=True, text=True).stdout.strip()


def cut(lit):
    """A path literal up to its first format placeholder, without a trailing slash."""
    return lit.split("{", 1)[0].rstrip("/")


def unit(f, g, cdir):
    """True when file `g` can be in the compilation unit of file `f` (both in the crate at `cdir`). `src/` is one unit.
    Each `tests/<name>.rs` is its own unit, with the files in the subfolders of `tests/` that it takes by `mod`; the
    scan does not follow `mod`, so each file in a subfolder of `tests/` counts for every `tests/<name>.rs`."""
    def place(x):
        parts = os.path.relpath(x, cdir).replace(os.sep, "/").split("/")
        return parts[0], len(parts) > 2
    (top_f, deep_f), (top_g, deep_g) = place(f), place(g)
    if top_f != top_g:
        return False
    return top_f != "tests" or deep_f or deep_g


def helper_args(texts, f, i, ident, base, cdir, root):
    """The paths, relative to `base`, that line `i` of file `f` reads when it joins the name `ident` to `base`; or
    None when the scan cannot tell (the caller then keeps the whole of `base`).

    A helper such as `fn fixture(rel: &str) { … .join("../../fixtures").join(rel) … }` reads a path that its callers
    give. When `ident` is the first parameter of the nearest `fn` above the line, the result holds the literal first
    argument of each call (`"…"`, `&format!("…")` or `format!("…")`, cut at the first placeholder) in `f` and in the
    other files of the compilation unit (unit); in a file that has its own `fn` of that name, only the calls with a
    path (`…::name(`). A method call (`.name(`) is not a call of the helper.
    When a call has an argument that is not a literal (`fx(f)` in a loop over an array of literals), or `ident` is not
    that parameter (a closure parameter), the argument is a value that the scan does not follow. Then the result also
    holds each string literal of that file which names an existing path under `base`; with no such literal the
    result is None. This last rule is a heuristic: it does not find a path that the file builds from parts, or that
    comes from another file. It applies only when `base` is the repository root or a top-level folder (`fixtures`),
    where the other choice is to select the crate for every file of the folder. Below that the result is None, so
    the whole base folder stays a read, as before. From the repository root, a literal without a `/` is not taken:
    a plain word such as "tools" is seldom a path, and it would name a whole top-level folder.
    """
    name = None
    for line in reversed(texts[f][:i + 1]):
        if re.search(r'\bfn\s+\w', line):
            m = FN.search(line)
            name = m.group(1) if m and m.group(2) == ident else None
            break
    args, loose = set(), {f} if name is None else set()
    if name is not None:
        for g, lines in texts.items():
            if g != f and not unit(f, g, cdir):
                continue
            text = "\n".join(lines)
            # Another file with its own `fn <name>` calls this one by a path only.
            own = g != f and re.search(r'\bfn\s+' + name + r'\b', text)
            pat = (r'::' if own else r'(?<![\w.])') + name + r'\('
            for m in re.finditer(pat, text):
                if re.search(r'\bfn\s+$', text[:m.start()]):
                    continue
                lit = LITERAL_ARG.match(text, m.end())
                if lit:
                    args.add(cut(lit.group(1)))
                else:
                    loose.add(g)
    at_root = os.path.normpath(base) == os.path.normpath(root)
    if loose and not at_root and os.path.dirname(os.path.normpath(base)) != os.path.normpath(root):
        return None
    for g in sorted(loose):
        named = set()
        for line in texts[g]:
            for lit in LITERAL.findall(line):
                c = cut(lit)
                if c and not c.startswith("/") and ".." not in c.split("/") and "\\" not in c \
                        and ("/" in c or not at_root) and os.path.exists(os.path.join(base, c)):
                    named.add(c)
        if not named:
            return None
        args |= named
    return args


def joined(texts, f, i, line, end, base, cdir, root):
    """The paths that `base` gives at offset `end` of `line` (line `i` of `f`): `base` itself, or, when the text there
    is `.join(<name>)` and helper_args gives the arguments, `base`/<argument> for each of them. The second value is
    False when a `.join(<name>)` is there and helper_args gives None."""
    m = JOIN_IDENT.match(line, end)
    if not m:
        return {base}, True
    args = helper_args(texts, f, i, m.group(1), base, cdir, root)
    if args is None:
        return {base}, False
    return {os.path.join(base, x) if x else base for x in args}, True


def in_test_folder(path, cdir):
    """True when `path` is in a top-level `tests`, `benches` or `examples` folder of the crate folder `cdir` (both
    repository paths). Only the tests of the crate compile and read these folders (scope.TEST_FOLDERS)."""
    if not cdir or not scope.under(path, cdir) or path == cdir:
        return False
    return path[len(cdir) + 1:].split("/")[0] in scope.TEST_FOLDERS


def library_paths(manifest):
    """The `path` of `[lib]` and of each `[[bin]]`, and `package.build`, of the Cargo.toml text: the files that are
    part of the crate also when cargo does not test it."""
    doc = tomllib.loads(manifest)
    build = doc.get("package", {}).get("build")
    paths = [doc.get("lib", {}).get("path")] + [b.get("path") for b in doc.get("bin", [])] + [build]
    return {p for p in paths if isinstance(p, str)}


def scan_sources(root, members):
    """(found, unresolved). `found` is {(crate, repo-relative path, repo-relative file that holds the read)}:
      - each path outside the crate's directory that its sources name;
      - each path in the crate's own `tests`, `benches` or `examples` folder that a file outside these folders names
        (`src/`, `build.rs`, or `Cargo.toml` as the path of `[lib]`, of a `[[bin]]` or of the build script). Such a
        file is part of the crate when another crate builds it, so it is not a test-only file.
    `unresolved` is a sorted list of "file:line" for each line that joins a name, not a literal, directly to the
    repository root, where helper_args does not know the arguments: the scan cannot tell what that line reads."""
    found, unresolved = set(), []
    for name, m in members.items():
        cdir = os.path.join(root, m["dir"])
        reads, base_is_root, rs = set(), False, []
        for d, subdirs, files in os.walk(cdir):
            subdirs[:] = [s for s in subdirs if s != "target"]
            rs += [os.path.join(d, f) for f in files if f.endswith(".rs")]
        manifest = os.path.join(cdir, "Cargo.toml")
        with open(manifest, encoding="utf-8") as fh:
            text = fh.read()
        # The path of `[lib]`, of a `[[bin]]` and of the build script: a read by a file outside the test folders.
        reads.update((os.path.join(cdir, lit), manifest) for lit in library_paths(text))
        # Each other `path = "…"` line (a `[[test]]`, `[[bench]]` or `[[example]]` target, a dependency table). The
        # check at the end drops a path in the crate's own folder: it names a test file of the crate.
        for line in text.splitlines():
            mt = TARGET_PATH.match(line)
            if mt and not scope.under(scope.rel_posix(os.path.normpath(os.path.join(cdir, mt.group(1))), root), m["dir"]):
                reads.add((os.path.join(cdir, mt.group(1)), manifest))
        texts = {}
        for f in rs:
            with open(f, encoding="utf-8") as fh:
                texts[f] = fh.read().splitlines()
        for f, lines in texts.items():
            for i, line in enumerate(lines):
                for lit in INCLUDE.findall(line):
                    reads.add((os.path.join(os.path.dirname(f), lit), f))
                # A file-level `#[path = "…"]` is relative to the file's folder. A `…/mod.rs` target loads its
                # submodules from its folder, so the folder is read.
                for lit in PATH_ATTR.findall(line):
                    p = os.path.join(os.path.dirname(f), lit)
                    reads.add((os.path.dirname(p) if os.path.basename(p) == "mod.rs" else p, f))
                if "CARGO_MANIFEST_DIR" in line:
                    for k, nxt in enumerate(lines[i:i + 3]):
                        for mt in LITERAL.finditer(nxt):
                            lit = mt.group(1)
                            if "../" in lit:
                                p = os.path.normpath(os.path.join(cdir, cut(lit[lit.index("../"):])))
                                is_root = p == os.path.normpath(root)
                                base_is_root |= is_root
                                # A literal with a placeholder is cut to a folder; a join after it adds nothing.
                                paths, known = {p}, True
                                if "{" not in lit:
                                    paths, known = joined(texts, f, i + k, nxt, mt.end(), p, cdir, root)
                                reads.update((x, f) for x in paths)
                                if is_root and not known:
                                    unresolved.append(f"{scope.rel_posix(f, root)}:{i + k + 1}")
        if base_is_root:  # a helper returns the repository root; read the literals joined to it
            for f, lines in texts.items():
                for i, line in enumerate(lines):
                    for hm in HELPER.finditer(line):
                        for mt in LITERAL.finditer(line):
                            lit = mt.group(1)
                            if cut(lit):
                                p = os.path.join(root, cut(lit))
                                if "{" in lit:
                                    reads.add((p, f))
                                else:
                                    reads.update((x, f) for x in joined(texts, f, i, line, mt.end(), p, cdir, root)[0])
                        # `repo().join(name)`: the callers of the enclosing fn give the path from the root.
                        paths, known = joined(texts, f, i, line, hm.end(), root, cdir, root)
                        reads.update((x, f) for x in paths)
                        if not known:
                            unresolved.append(f"{scope.rel_posix(f, root)}:{i + 1}")
                    # `let root = workspace_root();` then `root.join("crates")` in the same fn: the folder is read (a
                    # walk of it, for example). The fn ends at the next line that starts with `}`.
                    vm = ROOT_VAR.search(line)
                    if vm:
                        use = re.compile(r'\b' + vm.group(1) + r'\.join\(\s*"((?:[^"\\]|\\.)*)"')
                        for later in lines[i + 1:]:
                            if later.startswith("}"):
                                break
                            for mt in use.finditer(later):
                                if cut(mt.group(1)):
                                    reads.add((os.path.join(root, cut(mt.group(1))), f))
        for p, f in reads:
            rel, src = scope.rel_posix(os.path.normpath(p), root), scope.rel_posix(f, root)
            if not rel or rel.startswith("../") or rel == ".." or rel.split("/")[0] == "target":
                continue
            if not scope.under(rel, m["dir"]) or (in_test_folder(rel, m["dir"]) and not in_test_folder(src, m["dir"])):
                found.add((name, rel, src))
    return found, sorted(set(unresolved))


def scan(root, members):
    """(found, unresolved) of scan_sources, with `found` as {(crate, repo-relative path)}: each path outside the
    crate's directory that its sources name."""
    found, unresolved = scan_sources(root, members)
    return {(c, p) for c, p, _ in found if not scope.under(p, members[c]["dir"])}, unresolved


def outside_reads(root, members):
    """{(crate, repo-relative path)} for each path outside the crate's directory that its sources name."""
    return scan(root, members)[0]


SCANS = {}


def sourced_reads(root, members):
    """{(crate, repo-relative path, repo-relative file that holds the read)} (scan_sources). The scan of one root runs
    once in a test run; each caller gets its own copy."""
    key = (root, tuple(sorted((n, m["dir"]) for n, m in members.items())))
    if key not in SCANS:
        SCANS[key] = scan_sources(root, members)[0]
    return set(SCANS[key])


# The test files that name a folder which holds the test folders of other crates, and that read no file in them. The
# key is the file, the value the folder. The judgment covers one read only: the read of the folder itself, or of a
# member folder in it, that the scan reports for the file (it comes from `.join("crates").join(<name>)`). For that
# read, a file in the `tests/`, `benches/` or `examples/` of a crate that the reading crate needs has no table entry:
# the propagating inputs of the needed crate (its folder without these three) cover what the file reads. Each other
# read of the file (`include_str!`, `#[path]`, a longer path) goes through the guard as in each other file.
# OutsideReads.test_source_only_readers_read_no_test_folder checks each line of the file (source_only_faults): it
# fails when the file gets a path form that is not one of the judged forms, so that a person judges the new read.
#   crates/zygo/tests/definition_hooks.rs: lines 51, 93 and 233 join `crates`, a crate name and `Cargo.toml` or
#   `src`; each other path literal below `crates` is `crates/<crate>/src...`.
SOURCE_ONLY_READERS = {"crates/zygo/tests/definition_hooks.rs": "crates"}
SOURCE_ONLY_JOIN = re.compile(r'\.join\("crates"\)\.join\(\w+\)\.join\("(?:src|Cargo\.toml)"\)(?!\s*\.join\()')
SOURCE_ONLY_LITERAL = re.compile(r'crates/[a-z0-9-]+/src(?:/[^"]*)?')


def components(lit):
    """The path components of a string literal: split at `/` and `\\`, without the empty ones and `.`."""
    return [c for c in re.split(r'[/\\]+', lit) if c not in ("", ".")]


def source_only_faults(lines, folder, names=()):
    """A message for each line of a SOURCE_ONLY_READERS file with a path form that is not judged. `names` holds the
    folder names of the members. A line that starts with `//` is not read. The faults:
      - a literal with a component `tests`, `benches` or `examples`;
      - a literal `folder` that is not in `.join("<folder>").join(<name>).join("src")` or `….join("Cargo.toml")`, or a
        `.join(` after that chain;
      - a literal `folder/...` that is not `folder/<crate>/src...`, or that holds a `..`;
      - a literal with a `..` after a component `src` (`src/../x`);
      - a literal that starts with `..` components and then names `folder` or a member folder (`../zygo-hooks/x`)."""
    faults = []
    for i, line in enumerate(lines):
        if line.lstrip().startswith("//"):
            continue
        lits = LITERAL.findall(line)
        bare = sum(1 for lit in lits if lit.rstrip("/") == folder)
        bad = bare != len(SOURCE_ONLY_JOIN.findall(line))
        for lit in lits:
            comps = components(lit)
            rest = comps[next((k for k, c in enumerate(comps) if c != ".."), len(comps)):]
            if set(comps) & set(scope.TEST_FOLDERS):
                bad = True
            elif lit.startswith(folder + "/") and lit.rstrip("/") != folder:
                bad = bad or not SOURCE_ONLY_LITERAL.fullmatch(lit) or ".." in comps
            elif ".." in comps and ("src" in comps and ".." in comps[comps.index("src"):] or (
                    comps[0] == ".." and rest and (rest[0] == folder or rest[0] in names))):
                bad = True
        if bad:
            faults.append("line %d: %s" % (i + 1, line.strip()))
    return faults


# ---- The coarse guards. They read string literals and do not follow the code, and they err to a failure. ----

QUOTED = re.compile(r'"((?:[^"\\]|\\.)*)"|\'((?:[^\'\\]|\\.)*)\'|`([^`]*)`')

# The judged literals: {(file, literal): the reason}. A literal here names a test folder and is no read of it.
#   (no entry today)
JUDGED_LITERALS = {}

# The tracked symbolic links below a member folder that are judged: {path: the reason}. A link in `src/` to a file in
# `tests/` makes that file part of the crate, and no scan follows a link.
#   (no entry today)
JUDGED_LINKS = {}

# The files that hold a cargo call which names a package or a target: {file: the reason}. Such a call can build or run
# a target of another crate, or a test, bench or example target, and no scan reads the call.
JUDGED_CARGO_CALLS = {
    # `cargo build -p zygo-launch --bin stub-agent` (stub_agent): the source of that binary is
    # crates/zygo-launch/tests/stub_agent, which OUTSIDE_READS gives to zygo-launch and zygo (its own bin zygo-stub-agent).
    "crates/zygo/tests/common/mod.rs": "builds the stub-agent binary of zygo-launch; OUTSIDE_READS has its source",
    # Line 441 compares an error message of common/mod.rs with the text of that command; it runs no cargo.
    "crates/zygo-launch/tests/stub_member.rs": "an assertion on the text of the stub-agent build message; no call",
    # Line 637: the message that says how to write an expected file again, for the crate's own test `shaping`.
    "crates/zygo-hooks/tests/shaping.rs": "a hint text that names the crate's own test target; no call",
    # Line 40: the debug-build message that says how to run the crate's own test `shaping_latency` in release.
    "crates/zygo-hooks/tests/shaping_latency.rs": "a hint text that names the crate's own test target; no call",
    # Line 2806: the message that says how to write the V2 plugin golden again, for the crate's own test `opencode`.
    "crates/zygo-launch/tests/opencode.rs": "a hint text that names the crate's own test target; no call",
    # Line 391: `cargo test -p a --test t` in the text of a made-up work node; the test parses it and runs nothing.
    "crates/zygo-work/tests/sources.rs": "the acceptance line of a made-up work node, as test data; no call",
    # Line 549: `check_hint: Some("cargo test -p zygo-work --test collection")`, a field value that the test compares.
    "crates/zygo-work/tests/collection.rs": "the check hint of a made-up work unit, as test data; no call",
    # Line 1155: `NPX_ARG_OPTS` / `BUNX_ARG_OPTS` flag tables (`--package`, `-p`); parses command text and runs no cargo.
    "crates/zygo-results/src/shape/command.rs": "npx/bunx CLI flag table (--package, -p); parses command text and runs no cargo",
}
CARGO_TARGET_ARGS = ("--example", "--bin", "--test", "--bench", "--package", "--manifest-path")
# A cargo command in one literal, with a target argument, or with a package argument and its value.
CARGO_TARGET = re.compile(r'\bcargo\b.*?(?<![\w-])(?:--example|--bin|--test|--bench|--manifest-path)(?![\w-])')
PACKAGE_PAIR = re.compile(r'"(?:-p|--package)"\s*,\s*&?\s*"([^"]+)"')
CARGO_PACKAGE = re.compile(r'\bcargo\b.*?(?<![\w-])(?:-p|--package)(?:\s+|=)([A-Za-z0-9_-]+)')


@functools.lru_cache(maxsize=None)
def literals(path, line):
    """The string literals of one line of the file `path`. A Rust file: the text in double quotes, but not on a line
    that starts with `//`. A TOML file: the text in double and in single quotes, but not on a line that starts with
    `#`. Each other file: the text in double quotes, in single quotes and in backticks."""
    if path.endswith(".rs"):
        return [] if line.lstrip().startswith("//") else LITERAL.findall(line)
    if path.endswith(".toml"):
        return [] if line.lstrip().startswith("#") else [a or b for a, b, c in QUOTED.findall(line) if not c]
    return [a or b or c for a, b, c in QUOTED.findall(line)]


def crate_texts(root, members, tracked):
    """{repository path: lines} for each tracked file in a member folder that is UTF-8 text and no link. The files of
    a whole-tree crate are not in it: the input of that crate is the whole tree."""
    texts = {}
    for t in tracked:
        o = owner(t, members)
        full = os.path.join(root, t)
        if o is None or o in scope.WHOLE_TREE or os.path.islink(full) or not os.path.isfile(full):
            continue
        try:
            with open(full, encoding="utf-8") as fh:
                texts[t] = fh.read().splitlines()
        except UnicodeDecodeError:
            pass
    return texts


def path_words(lit):
    """The parts of a string literal that can be a path: the literal is cut at white space and at each of the
    characters `= : , ; ( ) < > | " ' and the backtick`, and a part counts when it holds a `/` or a `\\`, or when
    it is the whole literal. So `cargo:rerun-if-changed=tests/x` gives `tests/x`, `"tests"` gives `tests`, and the
    word `tests` in a sentence gives nothing."""
    words = [w for w in re.split(r'[\s=:,;()<>|"\'`]+', lit) if w]
    return [w for w in words if "/" in w or "\\" in w or w == lit]


def literal_faults(texts, members, tracked, propagating, alone, judged=None):
    """A message for each string literal of `texts` ({file: lines}, crate_texts) that names a test folder (a folder
    `tests`, `benches` or `examples` of a member, with a tracked file) which is no input of the crate of the file.

    A literal names a test folder when a path word of it (path_words) has a component `tests`, `benches` or
    `examples`, and the path up to that component is that folder from one of these bases: the folder of the file, the crate folder, the folder above
    the crate folder, the repository root. It also names the test folder of each member whose folder name is a
    component of a literal of the same line (`.join("zygo-hooks").join("tests")`), and of each member when a `{…}`
    placeholder stands before the component. The check does not follow the code: it does not know if the literal
    becomes a path, and so it errs to a failure.
      (i) A file outside the test folders of its crate: a literal that names a test folder of its own crate or of
          another crate fails, unless `propagating` gives the named path to the crate.
      (ii) A file in the test folders of its crate: a literal that names a test folder of another crate fails, unless
           `propagating` or `alone` gives the named path to the crate. Its own test folders are its alone input.
    `judged` is JUDGED_LITERALS: a (file, literal) pair in it gives no message."""
    judged = JUDGED_LITERALS if judged is None else judged
    folders, names = {}, {}
    for name, m in members.items():
        if m["dir"]:
            names[posixpath.basename(m["dir"])] = name
            for top in scope.TEST_FOLDERS:
                if any(scope.under(t, m["dir"] + "/" + top) for t in tracked):
                    folders[m["dir"] + "/" + top] = name
    faults = []
    for f in sorted(texts):
        crate = owner(f, members)
        if crate is None or crate in scope.WHOLE_TREE:
            continue
        cdir = members[crate]["dir"]
        test_file = in_test_folder(f, cdir)
        tables = tuple(propagating) + (tuple(alone) if test_file else ())
        bases = (posixpath.dirname(f), cdir, posixpath.dirname(cdir), "")
        for n, line in enumerate(texts[f]):
            words = [(lit, w) for lit in literals(f, line) for w in path_words(lit)]
            near = {names[c] for _, w in words for c in components(w) if c in names}
            for lit, word in words:
                comps = components(word)
                i = next((k for k, c in enumerate(comps) if c in scope.TEST_FOLDERS), None)
                if i is None:
                    continue
                hits = set()
                for base in bases:
                    d = posixpath.normpath(posixpath.join(base, *comps[:i + 1]))
                    if d in folders:
                        hits.add((d, posixpath.normpath(posixpath.join(base, *comps))))
                others = set(members) if any("{" in c for c in comps[:i]) else near
                for name in others:
                    d = members[name]["dir"] + "/" + comps[i]
                    if d in folders:
                        hits.add((d, posixpath.normpath(posixpath.join(d, *comps[i + 1:]))))
                for d, full in sorted(hits):
                    if (test_file and folders[d] == crate) or (f, lit) in judged:
                        continue
                    # A placeholder ends the known part of the path.
                    known = full.split("{", 1)[0].rstrip("/")
                    known = known if scope.under(known, d) else d
                    if any(crate in cs and scope.under(known, e) for e, cs in tables):
                        continue
                    faults.append("%s:%d: the literal \"%s\" names %s, which is no input of %s; add the path to %s, "
                                  "or judge it in JUDGED_LITERALS" % (f, n + 1, lit, d, crate,
                                                                      "ALONE_READS" if test_file else "OUTSIDE_READS"))
    return faults


def link_faults(index_lines, members, judged=None):
    """A message for each tracked symbolic link (mode 120000 in the `git ls-files -s` lines) in a member folder that is
    not in `judged` (JUDGED_LINKS)."""
    judged = JUDGED_LINKS if judged is None else judged
    faults = []
    for line in index_lines:
        meta, _, path = line.partition("\t")
        if meta.startswith("120000 ") and owner(path, members) is not None and path not in judged:
            faults.append("%s is a symbolic link in a crate folder; judge it in JUDGED_LINKS" % path)
    return faults


def cargo_call_faults(texts, members, judged=None):
    """A message for each file of `texts` that is not in `judged` (JUDGED_CARGO_CALLS) and holds a sign of a cargo
    call which names a package or a target:
      - a literal `--example`, `--bin`, `--test`, `--bench`, `--package` or `--manifest-path` (also `--bin=x`);
      - a literal `"-p"`, a comma and a literal that is the package name of a member (`"-p", "zygo-launch"`, also
        with the name on the next line). The `-p` of another program (`claude -p`, `tmux … -p`) gives no message;
      - a literal that holds `cargo` and then a target argument (`"cargo run --example y"`), or `-p` or `--package`
        with the package name of a member (`"cargo build -p zygo-launch"`). A command with `-p` and a name that is
        no member (`"cargo test -p demo"`, test data) gives no message."""
    judged = JUDGED_CARGO_CALLS if judged is None else judged
    faults = []
    for f in sorted(texts):
        if f in judged:
            continue
        lines = [literals(f, line) for line in texts[f]]
        # The text of the lines that have a literal: a comment line of a Rust or TOML file has none.
        code = [line if lits else "" for line, lits in zip(texts[f], lines)]
        for n, lits in enumerate(lines):
            if any(lit.split("=", 1)[0] in CARGO_TARGET_ARGS or CARGO_TARGET.search(lit)
                   or any(m in members for m in CARGO_PACKAGE.findall(lit)) for lit in lits) \
                    or any(m in members for m in PACKAGE_PAIR.findall("\n".join(code[n:n + 2]))):
                faults.append("%s:%d: a cargo call names a package or a target; judge it in JUDGED_CARGO_CALLS"
                              % (f, n + 1))
                break
    return faults


def reach(name, members):
    out, todo = set(), [name]
    while todo:
        n = todo.pop()
        if n not in out:
            out.add(n)
            todo += members[n]["deps"]
    return out


def owner(path, members):
    """The member whose manifest directory holds `path` (the deepest one), or None."""
    best = None
    for name, m in members.items():
        if m["dir"] and scope.under(path, m["dir"]) and (best is None or len(m["dir"]) > len(members[best]["dir"])):
            best = name
    return best


def uncovered(reads, propagating, alone, tracked, members, source_only=None):
    """A message for each (crate, path, source file) of `reads` with a tracked file under `path` that is no input of
    the crate for that read. `propagating` is the table of the reads that are inputs of the dependents too
    (scope.OUTSIDE_READS); `alone` is the table of the test-only reads (scope.ALONE_READS).

    A file is an input of the crate without a table entry when:
      - it is a global input;
      - its owner is the crate or a crate that the crate needs, and the file is not in the `tests/`, `benches/` or
        `examples/` of its owner (the propagating part of a crate folder);
      - its owner is the crate, and the read is in a test file of the crate (the whole crate folder is an alone input
        of the crate).
    Each other file needs an entry that names the crate: in `propagating` when the source file is outside the
    crate's `tests/`, `benches/` and `examples/`; in `propagating` or `alone` when the source file is in them. So:
      (a) a read outside the test folders that only `alone` covers gives a message;
      (b) a read of a file in the test folders of another crate gives a message when no table names it, also when the
          reading crate needs that crate;
      (c) a read of a file in the crate's own test folders by a file outside them gives a message when `propagating`
          does not name it.
    A whole-tree crate (scope.WHOLE_TREE) needs no entry. `source_only` is SOURCE_ONLY_READERS."""
    source_only = SOURCE_ONLY_READERS if source_only is None else source_only
    missing = []
    # The tracked files under `path`, in the order of `tracked`: a sorted index and a range search, not a scan of the
    # whole list for each read. The owner and the global-input test of a file do not depend on the read.
    index = sorted((t, i) for i, t in enumerate(tracked))
    keys = [t for t, _ in index]
    owners, globals_ = {}, {}

    def below(path):
        prefix = path.rstrip("/") + "/"
        lo, hi = bisect.bisect_left(keys, prefix), bisect.bisect_left(keys, prefix[:-1] + "0")
        exact = index[bisect.bisect_left(keys, path):bisect.bisect_right(keys, path)]
        return [tracked[i] for i in sorted(i for _, i in exact + index[lo:hi])]

    for crate, path, src in sorted(reads):
        if crate in scope.WHOLE_TREE:  # its input is the whole tree
            continue
        ok = reach(crate, members)
        test_file = in_test_folder(src, members[crate]["dir"])
        # The judgment of SOURCE_ONLY_READERS covers the read of the folder and of a member folder in it, and no
        # longer path.
        judged = test_file and src in source_only and scope.under(path, source_only[src]) and (
            path == source_only[src] or any(path == m["dir"] for m in members.values()))
        for t in below(path):
            if t not in globals_:
                globals_[t] = scope.is_global_input(t)
            if globals_[t]:
                continue
            if t not in owners:
                owners[t] = owner(t, members)
            o = owners[t]
            if o in ok:
                test_input = o not in scope.WHOLE_TREE and in_test_folder(t, members[o]["dir"])
                if not test_input or (test_file and (o == crate or judged)):
                    continue
            if any(crate in cs and scope.under(t, e) for e, cs in propagating):
                continue
            if test_file:
                if any(crate in cs and scope.under(t, e) for e, cs in alone):
                    continue
                missing.append(f"{crate} reads {path} ({t}) in {src}; add it to ALONE_READS")
            else:
                missing.append(f"{crate} reads {path} ({t}) in {src}, a file outside tests/, benches/ and examples/; "
                               "add it to OUTSIDE_READS")
            break
    return missing


class HelperArgs(unittest.TestCase):
    """The scan resolves the arguments of a helper that joins a relative path to a folder."""

    def scan(self, files, extra=()):
        """The reads of crate `c` (crates/c) in a temporary repository with `files` ({path in crates/c: text}) and
        the empty files `extra` (repository paths)."""
        with tempfile.TemporaryDirectory() as root:
            root = os.path.realpath(root)
            for rel, text in list(files.items()) + [("Cargo.toml", "")]:
                path = os.path.join(root, "crates", "c", rel)
                os.makedirs(os.path.dirname(path), exist_ok=True)
                with open(path, "w", encoding="utf-8") as fh:
                    fh.write(text)
            for rel in extra:
                os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
                open(os.path.join(root, rel), "w").close()
            found, unresolved = scan(root, {"c": {"dir": "crates/c", "deps": set()}})
            return sorted(p for _, p in found), unresolved

    HELPER_FN = ('fn fixture(rel: &str) -> String {\n'
                 '    read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(rel))\n}\n')

    def test_literal_arguments_give_the_paths(self):
        text = self.HELPER_FN + ('fn t() {\n    fixture("a/help.txt");\n    fixture(&format!("b/q6/{name}.json"));\n'
                                 '    fixture(\n        "c/x.json",\n    );\n}\n')
        self.assertEqual(self.scan({"tests/t.rs": text}),
                         (["fixtures/a/help.txt", "fixtures/b/q6", "fixtures/c/x.json"], []))

    def test_a_helper_without_a_call_reads_nothing(self):
        self.assertEqual(self.scan({"tests/t.rs": self.HELPER_FN}), ([], []))

    def test_a_placeholder_first_gives_the_whole_folder(self):
        text = self.HELPER_FN + 'fn t() { fixture(&format!("{agent}/help.txt")); }\n'
        self.assertEqual(self.scan({"tests/t.rs": text}), (["fixtures"], []))

    def test_an_argument_that_is_not_a_literal_takes_the_literals_of_the_file_that_exist(self):
        text = self.HELPER_FN + ('fn t() {\n    for f in ["a/help.txt", "b/gone.txt", "env"] { fixture(f); }\n'
                                 '    fixture("c/x.json");\n}\n')
        self.assertEqual(self.scan({"tests/t.rs": text}, ["fixtures/a/help.txt"]),
                         (["fixtures/a/help.txt", "fixtures/c/x.json"], []))
        # No literal of the file names a path in fixtures/: the whole folder is the read.
        self.assertEqual(self.scan({"tests/t.rs": text}), (["fixtures"], []))

    def test_a_join_of_a_name_that_is_not_the_first_parameter(self):
        text = ('fn load(n: u8, rel: &str) -> String {\n'
                '    read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(rel))\n}\n'
                'fn t() { load(1, "a/help.txt"); }\n')
        self.assertEqual(self.scan({"tests/t.rs": text}, ["fixtures/a/help.txt"]), (["fixtures/a/help.txt"], []))
        self.assertEqual(self.scan({"tests/t.rs": text}), (["fixtures"], []))

    def test_below_a_top_level_folder_an_unknown_argument_keeps_the_folder(self):
        text = ('fn fixture(rel: &str) -> String {\n'
                '    read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/a").join(rel))\n}\n'
                'fn t() { for f in ["help.txt"] { fixture(f); } }\n')
        self.assertEqual(self.scan({"tests/t.rs": text}, ["fixtures/a/help.txt"]), (["fixtures/a"], []))
        # With literal arguments only, the paths are exact below a folder too.
        text = text.replace('for f in ["help.txt"] { fixture(f); }', 'fixture("help.txt");')
        self.assertEqual(self.scan({"tests/t.rs": text}), (["fixtures/a/help.txt"], []))

    def test_calls_in_the_compilation_unit(self):
        other = 'fn fixture(n: u8) {}\nfn t() { fixture(3); crate::fixture(4); }\n'
        sub = 'use super::*;\nfn t() { super::fixture("b/x.json"); fixture("b/y.json"); }\n'
        own = 'fn fixture(n: u8) {}\nfn t() { fixture(3); x.fixture(4); super::fixture("b/z.json"); }\n'
        text = self.HELPER_FN + 'mod sub;\nfn t() { fixture("a/help.txt"); }\n'
        # tests/other.rs is another test target: its `fixture` is another fn. A file in a subfolder of tests/ can be
        # a module of t.rs.
        files = {"tests/t.rs": text, "tests/other.rs": other, "tests/sub/mod.rs": sub, "tests/sub/own.rs": own}
        self.assertEqual(self.scan(files), (["fixtures/a/help.txt", "fixtures/b/x.json", "fixtures/b/y.json",
                                             "fixtures/b/z.json"], []))

    def test_the_nearest_fn_is_the_helper(self):
        # `rel` is a parameter of `outer`, but the line is in `inner`, which has no such parameter.
        text = ('fn outer(rel: &str) {}\nfn inner(&self) -> String {\n'
                '    read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(rel))\n}\n'
                'fn t() { outer("a/help.txt"); }\n')
        self.assertEqual(self.scan({"tests/t.rs": text}), (["fixtures"], []))

    def test_root_helper_with_a_path_parameter(self):
        text = ('fn repo() -> PathBuf {\n    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")\n}\n'
                'fn fixture(p: &str) -> Vec<u8> {\n    std::fs::read(repo().join(p)).unwrap()\n}\n'
                'fn inner(rel: &str) -> Vec<u8> {\n    std::fs::read(repo().join("fixtures").join(rel)).unwrap()\n}\n'
                'fn t() { fixture("fixtures/a/help.txt"); inner("b/x.json"); }\n')
        self.assertEqual(self.scan({"tests/t.rs": text}), (["fixtures/a/help.txt", "fixtures/b/x.json"], []))

    def test_root_join_of_an_unknown_name_is_reported(self):
        text = ('fn repo() -> PathBuf {\n    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")\n}\n'
                'fn t() { for f in LIST { read(repo().join(f)); } }\n')
        self.assertEqual(self.scan({"tests/t.rs": text}), ([], ["crates/c/tests/t.rs:4"]))
        # A literal of the file with a `/` that names an existing path is taken; a plain word ("docs") is not.
        text += 'const LIST: [&str; 2] = ["docs/a.md", "docs"];\n'
        self.assertEqual(self.scan({"tests/t.rs": text}, ["docs/a.md", "docs/b.md"]), (["docs/a.md"], []))


class Guard(unittest.TestCase):
    """The guard on a made-up tree: crate `a`, and crate `b` that needs `a`."""

    MEMBERS = {"a": {"dir": "crates/a", "deps": set()}, "b": {"dir": "crates/b", "deps": {"a"}}}
    BASE = {"crates/a/Cargo.toml": "", "crates/a/src/lib.rs": "", "crates/b/Cargo.toml": "", "crates/b/src/lib.rs": "",
            "crates/a/tests/common/mod.rs": "", "crates/a/tests/t.rs": "", "crates/a/tests/data.txt": "",
            "crates/a/benches/b.rs": "", "crates/a/examples/e.rs": "", "docs/x.md": ""}

    def check(self, files, propagating=(), alone=()):
        """(the messages of the guard, the reads of the scan) for BASE with `files` ({repository path: text})."""
        files = dict(self.BASE, **files)
        with tempfile.TemporaryDirectory() as root:
            root = os.path.realpath(root)
            for rel, text in files.items():
                os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
                with open(os.path.join(root, rel), "w", encoding="utf-8") as fh:
                    fh.write(text)
            reads, unresolved = scan_sources(root, self.MEMBERS)
        self.assertEqual(unresolved, [])
        return uncovered(reads, propagating, alone, sorted(files), self.MEMBERS, source_only={}), reads

    def test_no_read_gives_no_message(self):
        self.assertEqual(self.check({}), ([], set()))
        # A test file that reads its own crate, and a test target of the crate in its own tests/, need no entry.
        files = {"crates/a/tests/t.rs": 'const D: &str = include_str!("data.txt");\n#[path = "common/mod.rs"]\nmod c;\n',
                 "crates/a/Cargo.toml": '[[test]]\nname = "t"\npath = "tests/t.rs"\n[[bench]]\nname = "b"\n'
                                        'path = "benches/b.rs"\n[[example]]\nname = "e"\npath = "examples/e.rs"\n'}
        self.assertEqual(self.check(files), ([], set()))
        # A read of the propagating part of a crate that the crate needs has no entry.
        files = {"crates/b/tests/t.rs": 'const S: &str = include_str!("../../a/src/lib.rs");\n'}
        self.assertEqual(self.check(files)[0], [])

    def test_guard_a_read_outside_the_test_folders_needs_a_propagating_entry(self):
        def at(src):
            return 'const D: &str = include_str!("%sdocs/x.md");\n' % ("../" * src.count("/"))

        for src in ("crates/a/src/lib.rs", "crates/a/build.rs", "crates/a/src/bin/tool.rs"):
            read = at(src)
            missing, reads = self.check({src: read}, alone=(("docs/x.md", ("a",)),))
            self.assertEqual(reads, {("a", "docs/x.md", src)})
            self.assertEqual(missing, [f"a reads docs/x.md (docs/x.md) in {src}, a file outside tests/, benches/ and "
                                       "examples/; add it to OUTSIDE_READS"])
            self.assertEqual(self.check({src: read}, propagating=(("docs/x.md", ("a",)),))[0], [])
            # An entry for another crate does not cover the read.
            self.assertEqual(len(self.check({src: read}, propagating=(("docs/x.md", ("b",)),))[0]), 1)
        # A `#[cfg(test)]` module in src/ is in src/: the read stays propagating.
        text = '#[cfg(test)]\nmod tests {\n    const D: &str = include_str!("../../../docs/x.md");\n}\n'
        self.assertEqual(len(self.check({"crates/a/src/lib.rs": text}, alone=(("docs/x.md", ("a",)),))[0]), 1)
        # The path of a target in Cargo.toml that leaves the crate.
        toml = '[[test]]\nname = "x"\npath = "../../docs/x.md"\n'
        missing, reads = self.check({"crates/a/Cargo.toml": toml}, alone=(("docs/x.md", ("a",)),))
        self.assertEqual(reads, {("a", "docs/x.md", "crates/a/Cargo.toml")})
        self.assertEqual(len(missing), 1)
        # The same read in a test file, a bench or an example: the alone entry covers it; no entry does not.
        for src in ("crates/a/tests/t.rs", "crates/a/tests/sub/m.rs", "crates/a/benches/b.rs", "crates/a/examples/e.rs"):
            deep = at(src)
            self.assertEqual(self.check({src: deep}, alone=(("docs/x.md", ("a",)),))[0], [], src)
            self.assertEqual(self.check({src: deep})[0], [f"a reads docs/x.md (docs/x.md) in {src}; add it to ALONE_READS"])

    def test_guard_b_a_test_folder_of_another_crate_needs_an_entry(self):
        # `b` needs `a`, so the propagating part of crates/a is an input of `b`. The test folders of `a` are not.
        cases = {
            "#[path]": ("crates/b/tests/t.rs", '#[path = "../../a/tests/common/mod.rs"]\nmod common;\n',
                        "crates/a/tests/common"),
            "#[path] in src": ("crates/b/src/lib.rs", '#[cfg(test)]\n#[path = "../../a/tests/common/mod.rs"]\nmod c;\n',
                               "crates/a/tests/common"),
            "include!": ("crates/b/tests/t.rs", 'include!("../../a/tests/t.rs");\n', None),
            "include_str!": ("crates/b/tests/t.rs", 'const D: &str = include_str!("../../a/tests/data.txt");\n',
                             "crates/a/tests/data.txt"),
            "include_bytes!": ("crates/b/benches/x.rs", 'const D: &[u8] = include_bytes!("../../a/benches/b.rs");\n',
                               "crates/a/benches/b.rs"),
            "[[test]] path": ("crates/b/Cargo.toml", '[[test]]\nname = "t"\npath = "../a/tests/t.rs"\n',
                              "crates/a/tests/t.rs"),
            "[[bench]] path": ("crates/b/Cargo.toml", '[[bench]]\nname = "t"\npath = "../a/benches/b.rs"\n',
                               "crates/a/benches/b.rs"),
            "[[example]] path": ("crates/b/Cargo.toml", '[[example]]\nname = "t"\npath = "../a/examples/e.rs"\n',
                                 "crates/a/examples/e.rs"),
            "[lib] path": ("crates/b/Cargo.toml", '[lib]\npath = "../a/tests/t.rs"\n', "crates/a/tests/t.rs"),
            "manifest dir": ("crates/b/tests/t.rs",
                             'fn f() { read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../a/tests/data.txt")); }\n',
                             "crates/a/tests/data.txt"),
        }
        for label, (src, text, path) in cases.items():
            if path is None:  # `include!` of a Rust file: the scan has no pattern for it
                continue
            missing, reads = self.check({src: text})
            self.assertEqual(reads, {("b", path, src)}, label)
            self.assertEqual(len(missing), 1, label)
            self.assertTrue(missing[0].startswith(f"b reads {path} "), label)
            # An entry for `b` covers it: alone for a test file, propagating for a file outside the test folders.
            test_file = in_test_folder(src, "crates/b")
            self.assertEqual(self.check({src: text}, propagating=((path, ("b",)),))[0], [], label)
            self.assertEqual(self.check({src: text}, alone=((path, ("b",)),))[0] == [], test_file, label)
            # An entry for `a` does not.
            self.assertEqual(len(self.check({src: text}, propagating=((path, ("a",)),))[0]), 1, label)

    def coarse(self, files, propagating=(), alone=(), judged=None):
        """The messages of literal_faults for BASE with `files` ({repository path: text})."""
        files = dict(self.BASE, **files)
        texts = {f: text.splitlines() for f, text in files.items()}
        return literal_faults(texts, self.MEMBERS, sorted(files), propagating, alone, judged={} if judged is None else judged)

    def test_literal_in_a_file_outside_the_test_folders_that_names_a_test_folder(self):
        # (i) A file of `a` outside its test folders. The scan does not read the first forms; the literal guard does.
        own = {
            "include!": 'include!("../tests/t.rs");\n',
            "include_str!(concat!())": 'const D: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data.txt"));\n',
            "manifest dir join": 'fn f() { read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data.txt")); }\n',
            "manifest dir join, two steps": 'fn f() { read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join(n)); }\n',
            "cfg_attr path": '#[cfg_attr(unix, path = "../tests/common/mod.rs")]\nmod c;\n',
            "#[path]": '#[path = "../tests/common/mod.rs"]\nmod c;\n',
            "format!": 'fn f(n: &str) { read(format!("{}/tests/{n}.txt", env!("CARGO_MANIFEST_DIR"))); }\n',
            "benches": 'const D: &str = include_str!("../benches/b.rs");\n',
            "examples": 'fn f() { run(Path::new("examples/e.rs")); }\n',
        }
        for label, text in own.items():
            for src in ("crates/a/src/lib.rs", "crates/a/src/x.rs"):
                faults = self.coarse({src: text})
                self.assertTrue(faults and all(f.startswith(src + ":") for f in faults), label)
                self.assertTrue(all("OUTSIDE_READS" in f for f in faults), label)
                # An alone entry does not cover a read outside the test folders; a propagating entry does.
                for top in scope.TEST_FOLDERS:
                    alone = (("crates/a/" + top, ("a",)),)
                    self.assertTrue(self.coarse({src: text}, alone=alone), label)
                table = tuple(("crates/a/" + top, ("a",)) for top in scope.TEST_FOLDERS)
                self.assertEqual(self.coarse({src: text}, propagating=table), [], label)
                self.assertTrue(self.coarse({src: text}, propagating=tuple((e, ("b",)) for e, _ in table)), label)
        # The same in build.rs, in Cargo.toml and in another text file of the crate.
        for src, text in (("crates/a/build.rs", 'fn main() { println!("cargo:rerun-if-changed=tests/data.txt"); }\n'),
                          ("crates/a/Cargo.toml", '[[bin]]\nname = "s"\npath = "tests/t.rs"\n'),
                          ("crates/a/Cargo.toml", "[lib]\npath = 'tests/t.rs'\n"),
                          ("crates/a/data/list.json", '{"file": "../tests/data.txt"}\n'),
                          ("crates/a/src/gen.js", "const p = `../tests/data.txt`;\n")):
            self.assertEqual(len(self.coarse({src: text})), 1, src)
        # A test folder of another crate, from a file outside the test folders.
        for text in ('const D: &str = include_str!("../../a/tests/data.txt");\n',
                     'fn f() { read(root().join("crates/a/tests/data.txt")); }\n',
                     'fn f() { read(root().join("crates").join("a").join("tests")); }\n'):
            faults = self.coarse({"crates/b/src/lib.rs": text})
            self.assertEqual(len(faults), 1, text)
            self.assertIn("names crates/a/tests, which is no input of b", faults[0])
            self.assertTrue(self.coarse({"crates/b/src/lib.rs": text}, alone=(("crates/a/tests", ("b",)),)), text)
            self.assertEqual(self.coarse({"crates/b/src/lib.rs": text}, propagating=(("crates/a/tests", ("b",)),)), [])
        # No fault: a comment, a word that is no path component, a test folder that no crate has, a judged literal.
        ok = ('// include!("../tests/t.rs");\n', 'const M: &str = "run the tests of the crate";\n',
              'const M: &str = "tests_of/x";\n', 'fn f() { write(tmp.join("crates/zzz/tests/t.rs")); }\n',
              'fn f() { matches!(p, "src" | "docs"); }\n')
        for text in ok:
            self.assertEqual(self.coarse({"crates/a/src/lib.rs": text}), [], text)
        text = 'const D: &str = "tests/data.txt";\n'
        self.assertEqual(self.coarse({"crates/a/src/lib.rs": text}, judged={("crates/a/src/lib.rs", "tests/data.txt"): "r"}), [])
        self.assertEqual(len(self.coarse({"crates/a/src/lib.rs": text}, judged={("crates/a/src/x.rs", "tests/data.txt"): "r"})), 1)

    def test_literal_in_a_test_file_that_names_a_test_folder_of_another_crate(self):
        # (ii) A test file of `b`. `b` needs `a`; the test folders of `a` are no input of `b`.
        cross = {
            "parent join": 'fn f() { read(dir().parent().unwrap().join("a/tests/golden")); }\n',
            "PathBuf::from": 'fn f() { read(PathBuf::from("../a/tests/golden/x")); }\n',
            "a root helper with another name": 'fn f() { read(top().join("crates/a/tests/data.txt")); }\n',
            "a root helper, joins": 'fn f() { read(top().join("crates").join("a").join("tests").join(n)); }\n',
            "#[path]": '#[path = "../../a/tests/common/mod.rs"]\nmod common;\n',
            "include!": 'include!("../../a/tests/t.rs");\n',
            "a placeholder for the crate": 'fn f(c: &str) { read(top().join(format!("crates/{c}/tests/t.rs"))); }\n',
            "benches": 'fn f() { read(top().join("crates/a/benches/b.rs")); }\n',
            "examples": 'fn f() { read(PathBuf::from("../a/examples")); }\n',
        }
        for label, text in cross.items():
            for src in ("crates/b/tests/t.rs", "crates/b/tests/sub/m.rs", "crates/b/benches/x.rs"):
                faults = self.coarse({src: text})
                self.assertEqual(len(faults), 1, label)
                self.assertTrue(faults[0].startswith(src + ":") and "ALONE_READS" in faults[0], label)
                top = next(t for t in scope.TEST_FOLDERS if "crates/a/" + t in faults[0])
                # An entry for `b` covers it, in the one table or the other; an entry for `a` does not.
                self.assertEqual(self.coarse({src: text}, alone=(("crates/a/" + top, ("b",)),)), [], label)
                self.assertEqual(self.coarse({src: text}, propagating=(("crates/a/" + top, ("b",)),)), [], label)
                self.assertEqual(len(self.coarse({src: text}, alone=(("crates/a/" + top, ("a",)),))), 1, label)
        # An entry for a part of the folder covers a literal that names that part, and no other part.
        text = 'fn f() { read(top().join("crates/a/tests/common/mod.rs")); }\n'
        self.assertEqual(self.coarse({"crates/b/tests/t.rs": text}, alone=(("crates/a/tests/common", ("b",)),)), [])
        self.assertEqual(len(self.coarse({"crates/b/tests/t.rs": text}, alone=(("crates/a/tests/data.txt", ("b",)),))), 1)
        # No fault: a test file names the test folders of its own crate, in each form.
        for text in ('const D: &str = include_str!("data.txt");\n', 'fn f() { read(dir().join("tests/data.txt")); }\n',
                     'fn f() { read(top().join("crates/a/tests/data.txt")); }\n',
                     '#[path = "../tests/common/mod.rs"]\nmod c;\n'):
            self.assertEqual(self.coarse({"crates/a/tests/t.rs": text}), [], text)

    def test_scan_reads_include_and_cfg_attr_path(self):
        # (v) `include!` and `#[cfg_attr(…, path = "…")]` are reads of the scan, as `include_str!` and `#[path]` are.
        for text, path in (('include!("../../../docs/x.md");\n', "docs/x.md"),
                           ('#[cfg_attr(unix, path = "../../../docs/x.md")]\nmod m;\n', "docs/x.md"),
                           ('#[cfg_attr(all(unix, not(test)), path = "../../../docs/x.md")]\nmod m;\n', "docs/x.md"),
                           ('#![cfg_attr(windows, path = "../../../docs/x.md")]\n', "docs/x.md"),
                           ('#[cfg_attr(unix, path = "../tests/common/mod.rs")]\nmod c;\n', "crates/a/tests/common"),
                           ('include!("../tests/t.rs");\n', "crates/a/tests/t.rs")):
            missing, reads = self.check({"crates/a/src/lib.rs": text})
            self.assertEqual(reads, {("a", path, "crates/a/src/lib.rs")}, text)
            self.assertEqual(len(missing), 1, text)
            self.assertTrue(missing[0].endswith("add it to OUTSIDE_READS"), text)

    def test_a_link_in_a_crate_folder_is_a_fault(self):
        # (iii) `src/l.rs -> ../tests/t.rs` makes a test file part of the crate. No scan follows a link.
        index = ["100644 %s 0\tcrates/a/src/lib.rs" % ("a" * 40), "120000 %s 0\tcrates/a/src/l.rs" % ("b" * 40),
                 "120000 %s 0\tcrates/b/tests/data" % ("c" * 40), "120000 %s 0\tdocs/link.md" % ("d" * 40),
                 "100755 %s 0\tcrates/a/run.sh" % ("e" * 40)]
        self.assertEqual(link_faults(index, self.MEMBERS, judged={}),
                         ["crates/a/src/l.rs is a symbolic link in a crate folder; judge it in JUDGED_LINKS",
                          "crates/b/tests/data is a symbolic link in a crate folder; judge it in JUDGED_LINKS"])
        self.assertEqual(len(link_faults(index, self.MEMBERS, judged={"crates/a/src/l.rs": "r"})), 1)
        # A real link in a real repository has the mode that the guard reads.
        with tempfile.TemporaryDirectory() as d:
            os.makedirs(os.path.join(d, "crates/a/src"))
            os.makedirs(os.path.join(d, "crates/a/tests"))
            open(os.path.join(d, "crates/a/tests/t.rs"), "w").close()
            os.symlink("../tests/t.rs", os.path.join(d, "crates/a/src/l.rs"))
            subprocess.run(["git", "init", "-q"], cwd=d, check=True)
            subprocess.run(["git", "add", "-A"], cwd=d, check=True)
            index = subprocess.run(["git", "ls-files", "-s"], cwd=d, check=True, capture_output=True,
                                   text=True).stdout.splitlines()
            self.assertEqual(len(link_faults(index, self.MEMBERS, judged={})), 1)
            # crate_texts does not read through the link.
            self.assertEqual(sorted(crate_texts(d, self.MEMBERS, ["crates/a/src/l.rs", "crates/a/tests/t.rs"])),
                             ["crates/a/tests/t.rs"])

    def test_a_cargo_call_that_names_a_package_or_a_target_is_a_fault(self):
        # (iv) A test that builds or runs a target of a crate. No scan reads the call.
        calls = ('fn f() { Command::new(cargo()).args(["run", "-p", "a", "--example", "e"]).status(); }\n',
                 'fn f() { Command::new(cargo()).args(["build", "-p", "a"]).status(); }\n',
                 'fn f() {\n    let args = [\n        "test",\n        "-p",\n        "a",\n    ];\n}\n',
                 'fn f() { c.arg("--package").arg("zzz"); }\n', 'fn f() { c.args(["--package", "a"]); }\n',
                 'fn f() { c.arg("--example").arg(name); }\n', 'fn f() { c.arg("--bin=stub"); }\n',
                 'fn f() { c.args(["test", "--test", "t"]); }\n', 'fn f() { c.args(["bench", "--bench", "b"]); }\n',
                 'fn f() { c.arg("--manifest-path").arg(p); }\n',
                 'fn f() { sh("cargo run -p a --example e"); }\n', 'fn f() { sh("cargo build -p a"); }\n',
                 'fn f() { sh("cargo build --package=a"); }\n', 'fn f() { sh("cargo test --test t"); }\n',
                 'fn f() { sh("cd x && cargo run --quiet --bin stub"); }\n')
        for text in calls:
            for src in ("crates/b/tests/t.rs", "crates/b/src/lib.rs", "crates/b/tests/run.sh.txt"):
                if not src.endswith(".rs") and '"' not in text.replace('\\"', ""):
                    continue
                texts = {src: text.splitlines()}
                faults = cargo_call_faults(texts, self.MEMBERS, judged={})
                self.assertEqual(len(faults), 1, text)
                self.assertTrue(faults[0].startswith(src + ":") and "JUDGED_CARGO_CALLS" in faults[0], text)
                self.assertEqual(cargo_call_faults(texts, self.MEMBERS, judged={src: "r"}), [], text)
                self.assertEqual(len(cargo_call_faults(texts, self.MEMBERS, judged={"crates/b/x.rs": "r"})), 1, text)
        # No fault: the `-p` of another program, a command text with a package that is no member, a comment.
        ok = ('fn f() { claude(&["--model", "opus", "-p", "hi"]); }\n', 'fn f() { tmux(&["display-message", "-p", "-t", t]); }\n',
              'const CHECK: &str = "cargo test -p demo";\n', 'const M: &str = "cargo test --workspace --locked";\n',
              '// Command::new(cargo()).args(["run", "-p", "a", "--example", "e"])\n',
              'fn f() { assert_eq!(v, vec!["-p".to_string()]);\n    go("a");\n}\n')
        for text in ok:
            self.assertEqual(cargo_call_faults({"crates/b/tests/t.rs": text.splitlines()}, self.MEMBERS, judged={}), [], text)

    def test_the_judgment_of_a_source_only_reader_covers_the_folder_read_only(self):
        # `b` needs `a`. tests/t.rs of `b` is a judged file for the folder `crates`: the read of `crates` and of
        # `crates/a` needs no entry for the test folders of `a`. Each other read of the file needs one.
        judged = {"crates/b/tests/t.rs": "crates"}
        tracked = sorted(self.BASE)
        src = "crates/b/tests/t.rs"
        for path in ("crates", "crates/a"):
            self.assertEqual(uncovered({("b", path, src)}, (), (), tracked, self.MEMBERS, source_only=judged), [])
            self.assertEqual(len(uncovered({("b", path, src)}, (), (), tracked, self.MEMBERS, source_only={})), 1)
            # The judgment is for that file, and for a test file.
            for other in ("crates/b/tests/u.rs", "crates/b/src/lib.rs"):
                self.assertEqual(len(uncovered({("b", path, other)}, (), (), tracked, self.MEMBERS, source_only=judged)), 1)
        for path in ("crates/a/tests", "crates/a/tests/common", "crates/a/tests/t.rs", "crates/a/benches",
                     "crates/a/examples/e.rs"):
            missing = uncovered({("b", path, src)}, (), (), tracked, self.MEMBERS, source_only=judged)
            self.assertEqual(len(missing), 1, path)
            self.assertTrue(missing[0].startswith("b reads %s " % path), path)
        # The scan gives these longer paths for the read forms of the file, with the judgment in place.
        for text, path in (('const A: &str = include_str!("../../a/tests/data.txt");\n', "crates/a/tests/data.txt"),
                           ('#[path = "../../a/tests/common/mod.rs"] mod m;\n', "crates/a/tests/common"),
                           ('fn g() { read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../a/tests/data.txt")); }\n',
                            "crates/a/tests/data.txt")):
            files = dict(self.BASE, **{src: text})
            with tempfile.TemporaryDirectory() as root:
                root = os.path.realpath(root)
                for rel, body in files.items():
                    os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
                    with open(os.path.join(root, rel), "w", encoding="utf-8") as fh:
                        fh.write(body)
                reads, _ = scan_sources(root, self.MEMBERS)
            self.assertEqual(reads, {("b", path, src)}, text)
            self.assertEqual(len(uncovered(reads, (), (), sorted(files), self.MEMBERS, source_only=judged)), 1, text)

    def test_guard_c_a_file_outside_the_test_folders_that_reads_them_needs_a_propagating_entry(self):
        cases = {
            "[[bin]] path": ("crates/a/Cargo.toml", '[[bin]]\nname = "stub"\npath = "tests/t.rs"\n', "crates/a/tests/t.rs"),
            "[lib] path": ("crates/a/Cargo.toml", '[lib]\npath = "tests/t.rs"\n', "crates/a/tests/t.rs"),
            "build": ("crates/a/Cargo.toml", '[package]\nname = "a"\nbuild = "tests/t.rs"\n', "crates/a/tests/t.rs"),
            "#[path] in src": ("crates/a/src/lib.rs", '#[cfg(test)]\n#[path = "../tests/common/mod.rs"]\nmod c;\n',
                               "crates/a/tests/common"),
            "include_str! in src": ("crates/a/src/lib.rs", 'const D: &str = include_str!("../tests/data.txt");\n',
                                    "crates/a/tests/data.txt"),
        }
        for label, (src, text, path) in cases.items():
            missing, reads = self.check({src: text})
            self.assertEqual(reads, {("a", path, src)}, label)
            self.assertEqual(len(missing), 1, label)
            self.assertTrue(missing[0].endswith("add it to OUTSIDE_READS"), label)
            self.assertEqual(len(self.check({src: text}, alone=((path, ("a",)),))[0]), 1, label)
            self.assertEqual(self.check({src: text}, propagating=((path, ("a",)),))[0], [], label)


class OutsideReads(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = repo_root()
        meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=cls.root,
                              check=True, capture_output=True, text=True).stdout
        cls.members = scope.members_from_metadata(json.loads(meta))
        cls.tracked = subprocess.run(["git", "ls-files"], cwd=cls.root, check=True, capture_output=True,
                                     text=True).stdout.splitlines()
        # The files of the real tree are read once for the class. The tests only read these lines.
        cls.texts = crate_texts(cls.root, cls.members, cls.tracked)
        cls.scanned = scan(cls.root, cls.members)

    def test_scan_finds_path_attributes_that_leave_the_crate(self):
        reads = self.scanned[0]
        self.assertIn(("zygo-launch", "crates/zygo/tests/common"), reads)
        self.assertIn(("zygo-launch", "crates/zygo/tests/dead_port"), reads)

    def test_table_covers_every_outside_read(self):
        reads = sourced_reads(self.root, self.members)
        self.assertTrue(any(p == "docs/premises.md" for _, p, _ in reads), "the scan finds no known read")
        # An alone input covers a read in a test file: it is an input of the crate that reads it. A read in a file
        # outside the test folders needs a propagating entry (guard (a)); a file in the test folders of a crate needs
        # an entry for each other crate that reads it (guard (b)).
        self.assertEqual(uncovered(reads, scope.OUTSIDE_READS, scope.ALONE_READS, self.tracked, self.members), [])

    def test_a_read_outside_the_test_folders_needs_a_propagating_entry(self):
        # Guard (a). The real tree: crates/zygo-hooks/src/prompt.rs reads a fixtures/claude-code file. With the
        # entry of zygo-hooks moved from OUTSIDE_READS to ALONE_READS, the guard fails.
        reads = sourced_reads(self.root, self.members)
        self.assertIn(("zygo-hooks", "fixtures/claude-code/hooks/UserPromptSubmit-main.json",
                       "crates/zygo-hooks/src/prompt.rs"), reads)
        moved = tuple((e, tuple(c for c in cs if (e, c) != ("fixtures/claude-code", "zygo-hooks")))
                      for e, cs in scope.OUTSIDE_READS)
        alone = scope.ALONE_READS + (("fixtures/claude-code", ("zygo-hooks",)),)
        missing = uncovered(reads, moved, alone, self.tracked, self.members)
        self.assertEqual(len(missing), 1, missing)
        self.assertTrue(missing[0].startswith("zygo-hooks reads fixtures/claude-code/hooks/UserPromptSubmit-main.json"))
        self.assertTrue(missing[0].endswith("add it to OUTSIDE_READS"), missing)
        # The same for each pair of OUTSIDE_READS: a pair that the scan does not need in that table is a pair that
        # could be an alone input, and the comment above the table gives the read that keeps it there.
        for entry, crates in scope.OUTSIDE_READS:
            for c in crates:
                table = tuple((e, tuple(x for x in cs if (e, x) != (entry, c))) for e, cs in scope.OUTSIDE_READS)
                missing = uncovered(reads, table, scope.ALONE_READS + ((entry, (c,)),), self.tracked, self.members)
                self.assertTrue(any(m.startswith(c + " reads ") and m.endswith("add it to OUTSIDE_READS")
                                    for m in missing), (entry, c))

    def test_a_test_folder_of_another_crate_needs_an_entry(self):
        # Guard (b). The real tree: the tests of zygo-launch take crates/zygo/tests/common and .../dead_port by
        # `#[path]`. Without the entries the guard fails.
        reads = sourced_reads(self.root, self.members)
        for entry in ("crates/zygo/tests/common", "crates/zygo/tests/dead_port"):
            alone = tuple((e, cs) for e, cs in scope.ALONE_READS if (e, cs) != (entry, ("zygo-launch",)))
            self.assertEqual(len(alone), len(scope.ALONE_READS) - 1)
            missing = uncovered(reads, scope.OUTSIDE_READS, alone, self.tracked, self.members)
            self.assertEqual(len(missing), 1, missing)
            self.assertTrue(missing[0].startswith("zygo-launch reads " + entry + " "), missing)
        # Guard (c). crates/zygo-launch/Cargo.toml gives a file in tests/ as the path of a `[[bin]]`, and
        # crates/zygo/src/cmd takes crates/zygo/tests/dead_port by `#[path]`. An alone entry does not cover them.
        for entry, crates in (("crates/zygo-launch/tests/stub_agent", ("zygo", "zygo-launch")),
                              ("crates/zygo-launch/tests/stub_hook", ("zygo-launch",)),
                              ("crates/zygo/tests/dead_port", ("zygo",))):
            self.assertIn((entry, crates), scope.OUTSIDE_READS)
            table = tuple(x for x in scope.OUTSIDE_READS if x != (entry, crates))
            missing = uncovered(reads, table, scope.ALONE_READS + ((entry, crates),), self.tracked, self.members)
            self.assertTrue(missing and all(any(m.startswith(c + " reads " + entry) for c in crates) for m in missing),
                            missing)
            self.assertTrue(all(m.endswith("add it to OUTSIDE_READS") for m in missing), missing)

    def test_source_only_readers_read_no_test_folder(self):
        for src, folder in SOURCE_ONLY_READERS.items():
            with open(os.path.join(self.root, src), encoding="utf-8") as fh:
                lines = fh.read().splitlines()
            names = {posixpath.basename(m["dir"]) for m in self.members.values() if m["dir"]}
            self.assertTrue(any(SOURCE_ONLY_JOIN.search(line) for line in lines), src)
            self.assertEqual(source_only_faults(lines, folder, names), [], src)
            # Each of these lines, added to the file, makes the test folder of another crate an input of zygo. Each
            # is a fault of the file.
            more = ['const A: &str = include_str!("../../zygo-hooks/tests/hooks_basic.rs");',
                    '#[path = "../../zygo-hooks/tests/common/mod.rs"] mod m;',
                    'fn f() { read(&ws_root().join("crates/zygo-launch/src/../tests/claude_code.rs")); }',
                    'fn g() { read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../zygo-hooks/tests/golden")); }',
                    'fn h(c: &str) { rs_files(&ws_root().join("crates").join(c).join("src").join("../tests")); }',
                    'fn i(c: &str) { rs_files(&ws_root().join("crates").join(c).join("src").join("..").join(c)); }',
                    'fn j(c: &str) { rs_files(&ws_root().join("crates").join(c).join("src").join(c)); }',
                    'fn k() { read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../zygo-hooks")); }',
                    'fn l() { read(&ws_root().join("crates/zygo-launch/src/..")); }',
                    'fn m(c: &str) { rs_files(&ws_root().join("crates").join(c).join("benches")); }',
                    'fn n() { read(&ws_root().join("crates/zygo-proxy/examples/responses_encode.rs")); }']
            for line in more:
                self.assertEqual(source_only_faults(lines + [line], folder, names),
                                 ["line %d: %s" % (len(lines) + 1, line)], line)
        # Without the judgment, the read of `crates` by that file needs an entry for the test folders of each crate
        # that zygo needs.
        reads = sourced_reads(self.root, self.members)
        missing = uncovered(reads, scope.OUTSIDE_READS, scope.ALONE_READS, self.tracked, self.members, source_only={})
        own = [m for m in missing if m.startswith("zygo reads crates")]
        self.assertTrue(own, missing)
        self.assertTrue(all(" in crates/zygo/tests/definition_hooks.rs; add it to ALONE_READS" in m for m in own), own)
        ok = ['    let t = read(&ws_root().join("crates").join(name).join("Cargo.toml"));',
              '    v.push(ws_root().join("crates/zygo-launch/src/serve_client.rs"));',
              '// a comment: ws_root().join("crates").join(name).join("tests")',
              '    let src = ws_root().join("crates/zygo-config/src");']
        self.assertEqual(source_only_faults(ok, "crates"), [])
        # The judgment covers the read of the folder and of a member folder in it, and no longer path: a read of a
        # file in the test folder of a crate that zygo needs, in that same file, gives a message.
        src = "crates/zygo/tests/definition_hooks.rs"
        for path in ("crates/zygo-hooks/tests/common", "crates/zygo-hooks/tests", "crates/zygo-proxy/examples",
                     "crates/zygo-launch/tests/claude_code.rs"):
            self.assertTrue(any(scope.under(t, path) for t in self.tracked), path)
            missing = uncovered(reads | {("zygo", path, src)}, scope.OUTSIDE_READS, scope.ALONE_READS, self.tracked,
                                self.members)
            self.assertEqual(len(missing), 1, path)
            self.assertTrue(missing[0].startswith("zygo reads %s (" % path) and src in missing[0], missing)
        self.assertEqual(uncovered(reads | {("zygo", "crates/zygo-hooks", src)}, scope.OUTSIDE_READS, scope.ALONE_READS,
                                   self.tracked, self.members), [])

    def test_literals_of_the_real_tree_name_no_test_folder_without_an_entry(self):
        texts = self.texts
        self.assertGreater(len(texts), 300)
        self.assertEqual(literal_faults(texts, self.members, self.tracked, scope.OUTSIDE_READS, scope.ALONE_READS), [])
        # The guard is not empty: without the tables it gives the known reads, and without the judged list each
        # judged literal.
        bare = literal_faults(texts, self.members, self.tracked, (), ())
        for start in ("crates/zygo-launch/Cargo.toml:45:", "crates/zygo-launch/Cargo.toml:52:",
                      "crates/zygo/src/cmd/compact.rs:116:", "crates/zygo/src/cmd/up.rs:139:",
                      "crates/zygo-launch/tests/stub_member.rs:2:", "crates/zygo-launch/tests/serve_client.rs:32:"):
            self.assertTrue(any(m.startswith(start) for m in bare), start)
        open_list = literal_faults(texts, self.members, self.tracked, scope.OUTSIDE_READS, scope.ALONE_READS, judged={})
        self.assertEqual({m.split(":")[0] for m in open_list}, {f for f, _ in JUDGED_LITERALS})
        for (f, lit), reason in JUDGED_LITERALS.items():
            self.assertTrue(any(m.startswith(f + ":") and ('"%s"' % lit) in m for m in open_list), (f, lit))
            self.assertTrue(reason)

    def test_no_link_is_in_a_crate_folder(self):
        index = subprocess.run(["git", "ls-files", "-s"], cwd=self.root, check=True, capture_output=True,
                               text=True).stdout.splitlines()
        self.assertGreater(len(index), 300)
        self.assertEqual(link_faults(index, self.members), [])
        self.assertEqual(JUDGED_LINKS, {})

    def test_cargo_calls_of_the_real_tree_are_judged(self):
        texts = self.texts
        self.assertEqual(cargo_call_faults(texts, self.members), [])
        # Each judged file still holds a call, and the guard finds the known call.
        found = {m.split(":")[0] for m in cargo_call_faults(texts, self.members, judged={})}
        self.assertEqual(found, set(JUDGED_CARGO_CALLS))
        self.assertIn("crates/zygo/tests/common/mod.rs", found)
        # The source of the binary that this call builds is a propagating input of zygo-launch.
        self.assertIn(("crates/zygo-launch/tests/stub_agent", ("zygo", "zygo-launch")), scope.OUTSIDE_READS)
        bad = ['    walk(&ws_root().join("crates").join(name).join("tests"));',
               '    walk(&ws_root().join("crates").join(name));',
               '    walk(&ws_root().join("crates"));',
               '    read(&ws_root().join("crates/zygo-launch/tests/launcher.rs"));',
               '    read(&ws_root().join("crates/zygo-launch"));',
               '    a(ws_root().join("crates").join(n).join("src")); b(ws_root().join("crates"));']
        self.assertEqual([f.split(":")[0] for f in source_only_faults(bad, "crates")], ["line %d" % n for n in range(1, 7)])

    def test_scan_finds_a_walk_below_a_root_folder(self):
        # crates/zygo-core/tests/client_boundary.rs: `let root = workspace_root();` then `root.join("crates")`, and a
        # walk of each crates/*/src. The scan gives the folder that is joined to the root.
        self.assertIn(("zygo-core", "crates"), self.scanned[0])

    def test_each_crate_source_folder_is_an_input_of_zygo_core(self):
        for name, m in sorted(self.members.items()):
            if scope.under(m["dir"], "crates"):
                self.assertIn("zygo-core", self.changed(m["dir"] + "/src/lib.rs"), name)
        # It is an alone input: a crate that depends on zygo-core and not on zygo-usage does not get it.
        self.assertNotIn("zygo-config", self.changed("crates/zygo-usage/src/lib.rs"))

    def test_scan_resolves_the_fixture_helpers(self):
        reads, unresolved = self.scanned
        # No line joins an unknown name to the repository root.
        self.assertEqual(unresolved, [])
        # `fn fixture(rel)` / `fn fx(rel)` / `fn help_words_changed(rel)` join `rel` to fixtures/: the scan gives the
        # arguments of the calls, not the whole of fixtures/.
        for pair in [("zygo", "fixtures/opencode/help/opencode.txt"),
                     ("zygo-launch", "fixtures/claude-code/live/a20-tools.json"),
                     ("zygo-redact", "fixtures/claude-code/q6"), ("zygo-workspace", "fixtures/opencode/help"),
                     ("zygo-hooks", "fixtures/claude-code/live/p-n24-1-exit.json")]:
            self.assertIn(pair, reads)
        self.assertEqual(sorted(c for c, p in reads if p == "fixtures"), [])

    def test_a_fixture_folder_that_a_crate_reads_needs_an_entry_for_that_crate(self):
        reads = sourced_reads(self.root, self.members)
        # Without its crate, each `fixtures/...` entry leaves a read that the scan reports.
        both = scope.OUTSIDE_READS + scope.ALONE_READS
        seen = 0
        for entry, crates in both:
            if not scope.under(entry, "fixtures"):
                continue
            for c in crates:
                seen += 1
                tables = [tuple((e, tuple(x for x in cs if e != entry or x != c)) for e, cs in t)
                          for t in (scope.OUTSIDE_READS, scope.ALONE_READS)]
                missing = uncovered(reads, tables[0], tables[1], self.tracked, self.members)
                self.assertTrue(any(m.startswith(c + " reads fixtures/") for m in missing), (entry, c))
        self.assertGreater(seen, 15)
        # A read of a new folder by a crate that has no entry for it is reported.
        f = "fixtures/opencode/help/opencode.txt"
        more = reads | {("zygo-redact", f, "crates/zygo-redact/tests/t.rs")}
        self.assertEqual(uncovered(more, scope.OUTSIDE_READS, scope.ALONE_READS, self.tracked, self.members),
                         [f"zygo-redact reads {f} ({f}) in crates/zygo-redact/tests/t.rs; add it to ALONE_READS"])
        # zygo-workspace has an alone entry for that folder. A read in its `src/` needs a propagating entry.
        more = reads | {("zygo-workspace", f, "crates/zygo-workspace/src/lib.rs")}
        self.assertEqual(uncovered(more, scope.OUTSIDE_READS, scope.ALONE_READS, self.tracked, self.members),
                         [f"zygo-workspace reads {f} ({f}) in crates/zygo-workspace/src/lib.rs, a file outside tests/, "
                          "benches/ and examples/; add it to OUTSIDE_READS"])

    def test_no_entry_names_the_whole_fixtures_folder(self):
        for entry, _ in scope.OUTSIDE_READS + scope.ALONE_READS:
            self.assertFalse(scope.under("fixtures", entry), entry)

    def changed(self, *files):
        """The units whose hash changes when `files` change. A changed file changes the object id of each input path
        that holds it, and the root tree id. The tables and the member graph are the real ones."""
        cls = type(self)
        if "inputs" not in cls.__dict__:  # the real inputs and the entries of the tracked files: one for the class
            cls.inputs = scope.real_inputs(self.root, self.members)
            cls.paths = scope.input_paths(cls.inputs)
            cls.base_tops = {m["dir"]: {t[len(m["dir"]) + 1:].split("/")[0] for t in self.tracked
                                        if scope.under(t, m["dir"]) and t != m["dir"]}
                             for m in self.members.values() if m["dir"]}
        inputs, paths = cls.inputs, cls.paths
        before = {p: "a" for p in paths}
        after = {p: "b" if any(scope.under(f, p) for f in files) else "a" for p in paths}
        # The top-level entries of each member folder: those of the tracked files, and those of `files`.
        tops = {d: names | {f[len(d) + 1:].split("/")[0] for f in files if scope.under(f, d) and f != d}
                for d, names in cls.base_tops.items()}
        e0 = {d: {n: "a" for n in names} for d, names in tops.items()}
        e1 = {d: {n: "b" if any(scope.under(f, d + "/" + n) for f in files) else "a" for n in names}
              for d, names in tops.items()}
        h0 = scope.unit_hashes(self.members, inputs, before, "t0", entries=e0)
        h1 = scope.unit_hashes(self.members, inputs, after, "t1", entries=e1)
        return {u for u in h0 if h0[u] != h1[u]}

    def dependents(self, crate):
        """`crate` and each member that needs it."""
        return {n for n in self.members if crate in scope.closure(n, self.members)}

    def test_test_folder_of_a_crate_changes_that_crate_and_not_its_dependents(self):
        # zygo-core: each other crate but zygo-test-edits needs it. zygo-scan is the whole-tree crate.
        self.assertGreater(len(self.dependents("zygo-core")), 10)
        # zygo-core reads the whole of crates/ alone (client_boundary.rs), so it is in each set of a path under crates/.
        # zygo-workspace reads only the folders of its dependents (tests/mux.rs), so it is not in these sets.
        self.assertEqual(self.changed("crates/zygo-core/tests/ids.rs"), {"zygo-core", "zygo-scan"})
        self.assertEqual(self.changed("crates/zygo-core/benches/b.rs"), {"zygo-core", "zygo-scan"})
        self.assertEqual(self.changed("crates/zygo-core/src/lib.rs"), self.dependents("zygo-core") | {"zygo-scan"})
        self.assertEqual(self.changed("crates/zygo-core/Cargo.toml"), self.dependents("zygo-core") | {"zygo-scan"})
        self.assertEqual(self.changed("crates/zygo-core/build.rs"), self.dependents("zygo-core") | {"zygo-scan"})
        # A folder that is not tests/, benches/ or examples/ propagates: src/builtin.rs takes data/ by include_str!.
        self.assertEqual(self.changed("crates/zygo-config/data/catalog.toml"),
                         self.dependents("zygo-config") | {"zygo-core", "zygo-scan"})
        # zygo-core (client_boundary.rs) reads the whole of crates/ alone, and zygo-workspace (tests/mux.rs) reads the
        # folders of the crates that depend on it: zygo-mcp, zygo-hooks, zygo-launch and zygo.
        self.assertEqual(self.changed("crates/zygo-launch/tests/stub_launch.rs"),
                         {"zygo-launch", "zygo-core", "zygo-workspace", "zygo-scan"})
        self.assertEqual(self.changed("crates/zygo-proxy/examples/responses_encode.rs"),
                         {"zygo-proxy", "zygo-core", "zygo-scan"})
        # zygo-workspace depends on zygo-proxy, so a change of its sources still plans zygo-workspace: that is the
        # closure, not the read of tests/mux.rs. A change of a test of zygo-proxy does not.
        self.assertNotIn("zygo-workspace", self.changed("crates/zygo-proxy/tests/claude_kind.rs"))
        self.assertIn("zygo-workspace", self.changed("crates/zygo-proxy/src/lib.rs"))
        self.assertEqual(self.changed("crates/zygo/tests/cli_surface.rs"),
                         {"zygo", "zygo-core", "zygo-workspace", "zygo-scan"})
        # The tests of zygo-launch compile crates/zygo/tests/common and .../dead_port (`#[path]`).
        self.assertEqual(self.changed("crates/zygo/tests/common/mod.rs"),
                         {"zygo", "zygo-launch", "zygo-core", "zygo-workspace", "zygo-scan"})
        # A file in tests/ that is the source of a `[[bin]]`: zygo needs zygo-launch and its tests run that binary.
        self.assertEqual(self.changed("crates/zygo-launch/tests/stub_agent/stub.rs"),
                         {"zygo-launch", "zygo", "zygo-core", "zygo-workspace", "zygo-scan"})

    def test_test_only_outside_read_changes_its_crate_and_not_the_dependents(self):
        # Only crates/zygo-config/tests/builtin.rs reads this spec file. `premises` reads it too.
        self.assertGreater(len(self.dependents("zygo-config")), 10)
        self.assertEqual(self.changed("docs/specs/2026-11-18-zygo-design.md"), {"zygo-config", "zygo-scan", "premises"})
        self.assertEqual(self.changed("docs/passthrough.md"), {"zygo-proxy", "zygo-scan"})
        self.assertEqual(self.changed("README.md"), {"zygo-proxy", "zygo-scan"})
        # The tests of zygo-results and zygo-hooks read fixtures/shaping: alone reads. The tests of the plugin
        # zygo-shaping read it too (PLUGIN_READS, PH-20).
        self.assertEqual(self.changed("fixtures/shaping/gotest/panic/stdout"),
                         {"zygo-results", "zygo-hooks", "plugin-zygo-shaping", "zygo-scan", "premises"})
        # src/prompt.rs of zygo-hooks reads fixtures/claude-code: propagating for zygo-hooks. The tests of zygo-redact
        # and zygo-workspace read it: alone. zygo-mcp needs these two and not zygo-hooks.
        got = self.changed("fixtures/claude-code/help.txt")
        self.assertLessEqual(self.dependents("zygo-hooks") | {"zygo-redact", "zygo-workspace"}, got)
        self.assertNotIn("zygo-mcp", got)
        self.assertNotIn("zygo-proxy", got)

    def test_file_that_no_table_names_changes_the_scan_alone(self):
        self.assertEqual(self.changed("docs/x.md"), {"zygo-scan"})
        self.assertEqual(self.changed(".gitignore"), {"zygo-scan"})
        self.assertEqual(self.changed("scripts/install.sh"), {"zygo-scan", "install"})
        # The mechanism input (ci.yml) changes each unit.
        every = set(self.members) | {"install", "premises"} | {scope.PLUGIN_PREFIX + p for p in scope.plugins_of(repo_root())}
        self.assertEqual(self.changed(".github/workflows/ci.yml"), every)
        # A file of the CI scripts is no input of a unit (C-G3): it changes the scan alone, which reads each file.
        self.assertEqual(self.changed("scripts/ci/scope.py"), {"zygo-scan"})
        self.assertEqual(self.changed("scripts/ci/workflow_test.py"), {"zygo-scan"})
        # A build input changes each crate unit, and no other unit.
        self.assertEqual(self.changed("Cargo.lock"), set(self.members))

    def test_cited_crate_is_an_input_of_zygo_core_alone(self):
        # docs/conformance/*.toml cites tests of zygo-hooks, so each file of that crate is an input of zygo-core's
        # conformance test. It is no input of the dependents of zygo-core: zygo-proxy and zygo-workspace depend on
        # zygo-core but not on zygo-hooks. zygo-workspace is in the set because zygo-hooks depends on it and
        # tests/mux.rs reads the folder of each dependent.
        self.assertEqual(self.changed("crates/zygo-hooks/src/token.rs"),
                         {"zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-workspace", "zygo-scan"})

    def test_module_boundary_exception_list_plans_zygo_core(self):
        # crates/zygo-core/tests/module_boundary.rs reads docs/conformance/module-boundary-exceptions.toml (HC§6.11):
        # a change of the list plans zygo-core (and the scan of each file), and no dependent of zygo-core.
        list = "docs/conformance/module-boundary-exceptions.toml"
        self.assertTrue(os.path.isfile(os.path.join(self.root, list)), list)
        self.assertEqual(self.changed(list), {"zygo-core", "zygo-scan"})
        # conformance_reads reads the list as it reads boundary-exceptions.toml, with no error: each `file` value is
        # under an entry of zygo-core alone (the file, or the folder of a crate that a grade file cites).
        reads = dict(scope.conformance_reads(self.root))
        with open(os.path.join(self.root, list), "rb") as fh:
            files = [e["file"] for e in tomllib.load(fh)["exception"]]
        # 11 until D44 removed the help.rs site (FM-12), 10 until FM-13 removed cmd/mod.rs, 9 until SL-2 removed the
        # four status line style sites, 5 until SL-7 added crates/zygo/src/cmd/statusline.rs, 6 until L§6.12 added
        # crates/zygo-hooks/src/session_start.rs, 7 until the lead quick edit withdrawal removed that site again
        self.assertEqual(len(files), 8)
        for f in files:
            self.assertTrue(any(scope.under(f, p) and c == ("zygo-core",) for p, c in reads.items()), f)

    def test_marketplace_source_and_its_scripts_are_inputs_of_zygo_plugins(self):
        # MK-1 (D15, D16): the marketplace source and the script that writes the tree.
        # The tests of zygo-plugins read them (alone): the dependents of zygo-plugins do not get them.
        for f in ["marketplace/marketplace.head.json", "marketplace/README.md", "scripts/build-marketplace.sh"]:
            self.assertEqual(self.changed(f) - {"premises"}, {"zygo-plugins", "zygo-scan"}, f)
        self.assertEqual(self.changed("scripts/test-build-marketplace.sh") - {"premises"}, {"zygo-scan"})

    def test_publish_script_is_an_input_of_zygo_plugins_and_its_test_of_the_scan_only(self):
        # MK-5: the script calls the pin tool example of zygo-plugins (`pin_digests render`); its test reads the
        # script and no crate reads the test.
        self.assertEqual(self.changed("scripts/publish-marketplace.sh") - {"premises"}, {"zygo-plugins", "zygo-scan"})
        self.assertEqual(self.changed("scripts/test-publish-marketplace.sh") - {"premises"}, {"zygo-scan"})
        self.assertEqual(self.changed("scripts/accept/MK-5.sh") - {"premises"}, {"zygo-scan"})

    def test_fixture_folder_that_no_crate_reads_changes_the_scan_and_premises_only(self):
        # A new top-level folder, a capture folder whose name starts with the name of a read folder, and the folder
        # that the sources name in comments only, and the plugin host premise records (fixtures/plugin-host: only
        # scripts/premises and check-premises.sh read them). `premises` takes the whole of fixtures/.
        for f in ["fixtures/zzz-new/x", "fixtures/claude-code-next/a/b.json",
                  "fixtures/new-file.txt", "fixtures/mail-sync/sp1.txt", "fixtures/plugin-host/ph1/result.json"]:
            self.assertEqual(self.changed(f), {"zygo-scan", "premises"}, f)
        # fixtures/zygo-marketplace is an alone input of zygo-config (MK-6: tests/release_pin.rs reads the MK-P1 record).
        self.assertEqual(self.changed("fixtures/zygo-marketplace/MK-P1.json"), {"zygo-config", "zygo-scan", "premises"})
        # fixtures/tmux is an alone input of zygo-launch (a literal of its tests/premise.rs names it).
        self.assertEqual(self.changed("fixtures/tmux/pw15.txt"), {"zygo-launch", "zygo-scan", "premises"})
        pr = ["fixtures/mail-sync/sp1.txt", "scripts/premises/run-opencode.sh", "docs/roadmap/x.md"]
        self.assertEqual(self.changed(*pr), {"zygo-scan", "premises"})

    def test_fixture_folder_changes_the_crates_that_read_it(self):
        # (a tracked file, the crates that read its folder, crates that do not and that nothing there changes)
        cases = [
            # zygo-proxy reads no file there, but it reaches zygo-work (a propagating reader) through zygo-plugin-host,
            # zygo-results and its dev-dependency zygo-mcp, so the folder changes its hash too.
            ("fixtures/act-lite/languages.json", {"zygo", "zygo-launch", "zygo-plugins", "zygo-work"},
             {"zygo-core", "zygo-config", "zygo-redact", "zygo-usage"}),
            ("fixtures/claude-code/help.txt",
             {"zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-redact", "zygo-workspace"},
             {"zygo-config", "zygo-plugins", "zygo-usage", "zygo-work"}),
            ("fixtures/claude-code/hooks/PreCompact-main.json",
             {"zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-redact", "zygo-work", "zygo-workspace"},
             {"zygo-config", "zygo-plugins", "zygo-usage"}),
            ("fixtures/claude-code/q7/q7-claude.json", {"zygo-launch", "zygo-proxy"}, {"zygo-config"}),
            ("fixtures/claude-code/requests/smoke.json", {"zygo-proxy", "zygo-redact"}, {"zygo-config"}),
            # Only the tests of zygo-proxy read fixtures/claude-code/sse and fixtures/codex: the crates that need
            # zygo-proxy (zygo-mcp through zygo-workspace, for example) do not get them from it.
            ("fixtures/claude-code/sse/README.md", {"zygo-proxy"},
             {"zygo-config", "zygo-mcp", "zygo-results", "zygo-work"}),
            ("fixtures/codex/help.txt", {"zygo-proxy"},
             {"zygo-core", "zygo-config", "zygo-plugins", "zygo-redact", "zygo-usage", "zygo-work", "zygo-hooks",
              "zygo-workspace", "zygo-launch", "zygo"}),
            # Only tests read fixtures/codex-login: the crates that need zygo-config or zygo-proxy do not get it.
            ("fixtures/codex-login/result.json", {"zygo", "zygo-config", "zygo-proxy"},
             {"zygo-core", "zygo-plugins", "zygo-redact", "zygo-usage", "zygo-work", "zygo-hooks", "zygo-workspace",
              "zygo-launch", "zygo-mcp"}),
            ("fixtures/opencode/help/opencode.txt", {"zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-workspace"},
             {"zygo-config", "zygo-plugins", "zygo-proxy", "zygo-redact", "zygo-usage", "zygo-work"}),
            # A unit test in crates/zygo-launch/src reads it, so zygo (which needs zygo-launch) gets it too.
            ("fixtures/opencode/result.json", {"zygo", "zygo-launch"}, {"zygo-config", "zygo-proxy"}),
            ("fixtures/shaping/clean/c/stdout", {"zygo-hooks", "zygo-results"},
             {"zygo-core", "zygo-config", "zygo-proxy", "zygo-redact", "zygo-work", "zygo-workspace"}),
            ("fixtures/agy/mail.json", {"zygo-launch", "zygo-core"},
             {"zygo-config", "zygo-proxy", "zygo-redact", "zygo-usage", "zygo-work"}),
        ]
        folders = set()
        for f, readers, not_changed in cases:
            folders.add(f.split("/")[1])
            got = self.changed(f)
            self.assertLessEqual(readers | {"zygo-scan", "premises"}, got, f)
            self.assertEqual(not_changed & got, set(), f)
        # Each tracked top-level folder of fixtures/ has a case here or in the test of the unread folders.
        tracked = {t.split("/")[1] for t in self.tracked if t.startswith("fixtures/") and t.count("/") > 1}
        self.assertEqual(tracked - folders, {"tmux", "mail-sync", "plugin-host", "zygo-marketplace"})

    def test_conformance_reads_each_client_fixtures_folder(self):
        # zygo-core's conformance test checks fixtures/<client id> for each client of `Agent::ALL` (the `id` of each
        # descriptor in crates/zygo-core/src/client/). conformance_reads takes the ids from the grade files.
        ids = set()
        folder = os.path.join(self.root, "crates", "zygo-core", "src", "client")
        for name in sorted(os.listdir(folder)):
            if name.endswith(".rs"):
                with open(os.path.join(folder, name), encoding="utf-8") as fh:
                    ids.update(re.findall(r'^\s*id:\s*"([^"]+)"', fh.read(), re.M))
        self.assertIn("claude-code", ids)
        reads = scope.conformance_reads(self.root)
        for i in sorted(ids):
            self.assertIn(("fixtures/" + i, ("zygo-core",)), reads)
            self.assertIn("zygo-core", self.changed("fixtures/" + i + "/new.json"))

    def test_table_names_existing_paths_and_crates(self):
        for entry, crates in scope.OUTSIDE_READS + scope.ALONE_READS:
            self.assertTrue(any(scope.under(t, entry) for t in self.tracked), entry)
            for c in crates:
                self.assertIn(c, self.members, entry)
        # A (path, crate) pair is in one table only.
        pairs = [(e, c) for e, cs in scope.OUTSIDE_READS + scope.ALONE_READS for c in cs]
        self.assertEqual(len(pairs), len(set(pairs)))


# ---- Unit hashes, the record read and the plan (spec C§11.1) ----

# The fixture graph with one more crate: `zygo` holds the input file of `install` and a path that `core` reads alone.
C11_FIXTURE = dict(FIXTURE, workspace_members=FIXTURE["workspace_members"] + ["zygo 0.1.0"],
                   packages=FIXTURE["packages"] + [pkg("zygo")])
ALONE = (("crates/zygo", ("core",)),)
UPDATE_RS = "crates/zygo/src/cmd/update.rs"


def fixture_ids(**changed):
    """A fixture table of object ids: {path: id}. `.cargo` is not in it: that path is absent."""
    ids = {"crates/" + n: "dir-" + n for n in ("core", "mid", "app", "tool", "solo", "zygo")}
    ids.update({"docs/shared.md": "o1", "fixtures/solo": "o2", ".github/workflows/ci.yml": "m1", "scripts/ci": "m2",
                "Cargo.toml": "b1", "Cargo.lock": "b2", "rust-toolchain.toml": "b3", ".gitattributes": "b4",
                "docs/work/prog/nodes": "p0"})
    for i, path in enumerate(scope.INSTALL_INPUTS + scope.PREMISES_INPUTS):
        ids[path] = "f%d" % i
    ids.update(changed)
    return ids


def fixture_entries(**changed):
    """A fixture table of the top-level entries of each crate folder: {folder: {entry name: id}}. A key of `changed`
    is `<crate>/<entry name>`."""
    entries = {"crates/" + n: {e: e + "-" + n for e in ("Cargo.toml", "src", "tests", "benches", "examples", "data")}
               for n in ("core", "mid", "app", "tool", "solo", "zygo")}
    for key, value in changed.items():
        crate, name = key.split("/", 1)
        entries["crates/" + crate][name] = value
    return entries


def make_remote(folder, records=(), branch="main"):
    """A repository on the disk that stands in for GitHub: one commit, the branch and one ref for each record name.
    Returns (URL, commit)."""
    def git(*a):
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], cwd=folder, check=True,
                              capture_output=True, text=True).stdout.strip()
    git("init", "-q", "-b", "trunk")
    git("commit", "-q", "--allow-empty", "-m", "evidence")
    commit = git("rev-parse", "HEAD")
    if branch:
        git("update-ref", "refs/heads/" + branch, commit)
    for system, unit, digest in records:
        git("update-ref", "refs/ci/pass/%s/%s/%s/r" % (system, unit, digest), commit)
    return "file://" + folder.replace(os.sep, "/"), commit


class Spy:
    """Runs the real git and keeps each call. `edit` can change the arguments; `result` can replace the result."""

    def __init__(self, edit=None, result=None):
        self.calls, self.edit, self.result = [], edit, result

    def __call__(self, args, cwd, env):
        self.calls.append((list(args), dict(env)))
        if self.result is not None and args[0] == "fetch":
            return self.result
        return scope.git_call(self.edit(args) if self.edit else args, cwd, env)

    def fetches(self):
        return [args for args, _ in self.calls if args[0] == "fetch"]


def quiet(fn, *args, **kwargs):
    """(result, printed text) of one call."""
    text = io.StringIO()
    with contextlib.redirect_stdout(text):
        result = fn(*args, **kwargs)
    return result, text.getvalue()


def real_members(root):
    meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=root, check=True,
                          capture_output=True, text=True).stdout
    return scope.members_from_metadata(json.loads(meta))


class Ids(unittest.TestCase):
    """The object ids of the input paths, from a real repository on the disk."""

    def test_nested_paths_each_get_their_own_id(self):
        with tempfile.TemporaryDirectory() as d:
            def git(*a):
                return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *a], cwd=d,
                                      check=True, capture_output=True, text=True).stdout.strip()
            git("init", "-q", "-b", "main")
            for path in ("a/b/c.txt", "a/b/deep/e.txt", "a/d.txt", "f.txt", "name with space/g.txt"):
                os.makedirs(os.path.dirname(os.path.join(d, path)) or d, exist_ok=True)
                with open(os.path.join(d, path), "w") as fh:
                    fh.write(path + "\n")
            git("add", "-A")
            git("commit", "-q", "-m", "c")
            # A folder, a folder below it, a file below that, and paths that do not exist.
            paths = ["a", "a/b", "a/b/c.txt", "a/b/deep", "a/d.txt", "f.txt", "name with space", "missing",
                     "a/missing", "a/b/c.txt/below-a-file"]
            ids, root_tree = scope.object_ids(d, paths)
            self.assertEqual(root_tree, git("rev-parse", "HEAD^{tree}"))
            want = {p: git("rev-parse", "HEAD:" + p) for p in paths[:7]}
            self.assertEqual(ids, want)
            self.assertEqual(len(set(ids.values())), 7)
            self.assertEqual(scope.labelled(ids, ["a", "missing"]), {"a": want["a"], "missing": "absent"})
            # The same ids for a tree in place of a commit, and with the paths in a different order.
            self.assertEqual(scope.object_ids(d, list(reversed(paths)), root_tree), (want, root_tree))
            # A change to a file below `a/b` changes the id of `a` and of `a/b`, and not of `a/d.txt`.
            with open(os.path.join(d, "a/b/c.txt"), "w") as fh:
                fh.write("changed\n")
            git("commit", "-q", "-a", "-m", "c2")
            after, _ = scope.object_ids(d, paths)
            self.assertEqual({p for p in want if after[p] != want[p]}, {"a", "a/b", "a/b/c.txt"})

    def test_top_entries_of_the_member_folders(self):
        with tempfile.TemporaryDirectory() as d:
            def git(*a):
                return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *a], cwd=d,
                                      check=True, capture_output=True, text=True).stdout.strip()
            git("init", "-q", "-b", "main")
            files = ("crates/a/Cargo.toml", "crates/a/src/lib.rs", "crates/a/tests/t.rs", "crates/a/tests/sub/u.rs",
                     "crates/a/name with space/x", "crates/a-b/Cargo.toml", "crates/a-b/benches/b.rs",
                     "tools/t/Cargo.toml", "tools/t/inner/Cargo.toml", "tools/t/inner/src/lib.rs", "scan/Cargo.toml",
                     "Cargo.toml", "crates/a.txt")
            for path in files:
                os.makedirs(os.path.dirname(os.path.join(d, path)) or d, exist_ok=True)
                with open(os.path.join(d, path), "w") as fh:
                    fh.write(path + "\n")
            git("add", "-A")
            git("commit", "-q", "-m", "c")
            members = {"a": {"dir": "crates/a"}, "a-b": {"dir": "crates/a-b"}, "gone": {"dir": "crates/gone"},
                       "outer": {"dir": "tools/t"}, "inner": {"dir": "tools/t/inner"}, "top": {"dir": ""},
                       "zygo-scan": {"dir": "scan"}}
            calls = []

            def run(cmd, cwd, text=None):
                calls.append(cmd)
                return scope.run(cmd, cwd, text)

            entries = scope.top_entries(d, members, run_cmd=run)
            self.assertEqual(len(calls), 1)
            # No entry list for the root member, the whole-tree crate, and a folder that holds another member or is
            # in one: these propagate as a whole. A folder that the revision does not hold has no entry.
            self.assertEqual(sorted(entries), ["crates/a", "crates/a-b", "crates/gone"])
            self.assertEqual(entries["crates/gone"], {})
            self.assertEqual(sorted(entries["crates/a"]), ["Cargo.toml", "name with space", "src", "tests"])
            self.assertEqual(sorted(entries["crates/a-b"]), ["Cargo.toml", "benches"])
            # The value of an entry is its mode and its object id.
            for folder in ("crates/a", "crates/a-b"):
                for name, value in entries[folder].items():
                    mode = "040000" if name in ("src", "tests", "benches", "name with space") else "100644"
                    self.assertEqual(value, mode + " " + git("rev-parse", "HEAD:%s/%s" % (folder, name)))
            # The ids are of the revision, not of the work tree; a tree in place of a commit gives the same.
            with open(os.path.join(d, "crates/a/src/lib.rs"), "w") as fh:
                fh.write("not committed\n")
            with open(os.path.join(d, "crates/a/build.rs"), "w") as fh:
                fh.write("not tracked\n")
            self.assertEqual(scope.top_entries(d, members), entries)
            self.assertEqual(scope.top_entries(d, members, git("rev-parse", "HEAD^{tree}")), entries)
            git("add", "-A")
            git("commit", "-q", "-m", "c2")
            after = scope.top_entries(d, members)
            self.assertEqual(sorted(after["crates/a"]), ["Cargo.toml", "build.rs", "name with space", "src", "tests"])
            self.assertEqual({n for n in entries["crates/a"] if after["crates/a"][n] != entries["crates/a"][n]}, {"src"})
            self.assertEqual(scope.top_entries(d, members, "HEAD~1"), entries)
            self.assertEqual(scope.top_entries(d, {"top": {"dir": ""}}, run_cmd=run), {})
            self.assertEqual(len(calls), 1)

    def test_top_entries_hold_the_mode(self):
        # A change of the mode only (chmod +x, or a file replaced by a link with the same blob) changes no object id
        # of the entry. The entry value holds the mode, so the hash of the dependents changes.
        with tempfile.TemporaryDirectory() as d:
            def git(*a):
                return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid", *a], cwd=d,
                                      check=True, capture_output=True, text=True).stdout.strip()
            git("init", "-q", "-b", "main")
            for path, text in (("crates/a/gen.sh", "echo\n"), ("crates/a/link", "gen.sh"), ("crates/a/src/lib.rs", "")):
                os.makedirs(os.path.dirname(os.path.join(d, path)), exist_ok=True)
                with open(os.path.join(d, path), "w") as fh:
                    fh.write(text)
            git("add", "-A")
            git("commit", "-q", "-m", "c")
            members = {"a": {"dir": "crates/a", "deps": set()}, "b": {"dir": "crates/b", "deps": {"a"}}}
            before = scope.top_entries(d, members)
            blobs = {n: git("rev-parse", "HEAD:crates/a/" + n) for n in ("gen.sh", "link")}
            git("update-index", "--cacheinfo", "100755," + blobs["gen.sh"] + ",crates/a/gen.sh")
            git("update-index", "--cacheinfo", "120000," + blobs["link"] + ",crates/a/link")
            git("commit", "-q", "-m", "modes")
            after = scope.top_entries(d, members)
            self.assertEqual({n: git("rev-parse", "HEAD:crates/a/" + n) for n in blobs}, blobs)
            self.assertEqual(before["crates/a"]["gen.sh"], "100644 " + blobs["gen.sh"])
            self.assertEqual(after["crates/a"]["gen.sh"], "100755 " + blobs["gen.sh"])
            self.assertEqual(after["crates/a"]["link"], "120000 " + blobs["link"])
            self.assertEqual(after["crates/a"]["src"], before["crates/a"]["src"])
            # Each of the two mode changes alone changes the hash of `a` and of `b`, which needs `a`.
            inputs = scope.unit_inputs(members, (), (), (), ())
            ids = {"crates/a": "x", "crates/b": "y"}
            base = scope.unit_hashes(members, inputs, ids, "t", (), entries=before)
            for name in ("gen.sh", "link"):
                one = {"crates/a": dict(before["crates/a"], **{name: after["crates/a"][name]}), "crates/b": {}}
                new = scope.unit_hashes(members, inputs, ids, "t", (), entries=one)
                self.assertEqual({u for u in ("a", "b") if base[u] != new[u]}, {"a", "b"}, name)

    def test_top_entries_stop_on_output_that_is_not_an_entry_list(self):
        members = {"a": {"dir": "crates/a"}}
        oid = "a" * 40
        good = "100644 blob %s\tcrates/a/Cargo.toml\0" % oid + "040000 tree %s\tcrates/a/src\0" % oid
        self.assertEqual(scope.top_entries("/", members, run_cmd=lambda cmd, cwd, text=None: good),
                         {"crates/a": {"Cargo.toml": "100644 " + oid, "src": "040000 " + oid}})
        bad = {
            "an entry of a folder that was not asked for": "100644 blob %s\tcrates/other/x\0" % oid,
            "an entry below a folder of the list": "100644 blob %s\tcrates/a/src/lib.rs\0" % oid,
            "the folder itself": "040000 tree %s\tcrates/a\0" % oid,
            "no name": "100644 blob %s\tcrates/a/\0" % oid,
            "no object id": "100644 blob missing\tcrates/a/x\0",
            "two fields": "100644 %s\tcrates/a/x\0" % oid,
            "no tab": "100644 blob %s crates/a/x\0" % oid,
            "a mode that is not a mode": "rw-r--r-- blob %s\tcrates/a/x\0" % oid,
            "text that is no list": "fatal: not a tree object\n\0",
        }
        for label, out in bad.items():
            with self.assertRaises(SystemExit, msg=label) as caught:
                scope.top_entries("/", members, run_cmd=lambda cmd, cwd, text=None: good + out)
            self.assertNotIn(caught.exception.code, (0, None), label)

    def test_top_entries_leave_out_a_folder_name_that_git_can_read_as_more_than_a_name(self):
        # Such a folder gets no entry list (its whole folder propagates), and its name is not an argument of git.
        names = ["crates/a*", "crates/a?", "crates/[ab]", "crates/a]", "crates/a:b", "crates/a\\b", "crates/a\nb",
                 "crates/a\tb", "crates/a\x01b", "-crates", "--help"]
        members = {"m%d" % i: {"dir": d} for i, d in enumerate(names)}
        members["ok"] = {"dir": "crates/ok"}
        calls = []

        def run(cmd, cwd, text=None):
            calls.append(cmd)
            return ""

        self.assertEqual(scope.top_entries("/", members, run_cmd=run), {"crates/ok": {}})
        self.assertEqual(len(calls), 1)
        self.assertEqual(calls[0][calls[0].index("--") + 1:], ["crates/ok/"])
        for d in names:
            calls.clear()
            self.assertEqual(scope.top_entries("/", {"m": {"dir": d}}, run_cmd=run), {}, d)
            self.assertEqual(calls, [], d)

    def test_a_failed_ls_tree_is_an_error(self):
        # A non-zero exit of git gives an error, never a hash.
        with tempfile.TemporaryDirectory() as d:
            subprocess.run(["git", "init", "-q", "-b", "main"], cwd=d, check=True)
            members = {"a": {"dir": "crates/a", "deps": set()}}
            with self.assertRaises(subprocess.CalledProcessError) as caught:
                scope.top_entries(d, members, "no-such-revision")
            self.assertNotEqual(caught.exception.returncode, 0)

        def run(cmd, cwd, text=None):
            if "ls-tree" in cmd:
                raise subprocess.CalledProcessError(128, cmd)
            return scope.run(cmd, cwd, text)

        root = repo_root()
        with self.assertRaises(subprocess.CalledProcessError):
            scope.real_hashes(root, real_members(root), run)


class C11(unittest.TestCase):
    def setUp(self):
        self.members = scope.members_from_metadata(C11_FIXTURE)
        self.crates = set(self.members)

    def hashes(self, ids=None, root="t1", members=None, table=TABLE, alone=ALONE, whole=(), entries=None):
        members = self.members if members is None else members
        inputs = scope.unit_inputs(members, ("rust-toolchain.toml",), ("prog",), table, alone)
        return scope.unit_hashes(members, inputs, fixture_ids() if ids is None else ids, root, whole, entries=entries)

    def entry_changed(self, crate, name, **kwargs):
        """The units whose hash changes when the top-level entry `name` of crates/<crate> changes. The object id of
        the crate folder changes with it."""
        base = self.hashes(entries=fixture_entries(), **kwargs)
        new = self.hashes(ids=fixture_ids(**{"crates/" + crate: "x"}), entries=fixture_entries(**{crate + "/" + name: "x"}),
                          **kwargs)
        return {u for u in base if base[u] != new[u]}

    def plugin_hashes(self, ids):
        """The hashes of the fixture with the plugins `p1` and `p2` (PH§6.10)."""
        inputs = scope.unit_inputs(self.members, ("rust-toolchain.toml",), ("prog",), TABLE,
                                   ALONE + (("plugins", ("app",)),), plugins=("p1", "p2"))
        return scope.unit_hashes(self.members, inputs, ids, "t1", ())

    def test_each_plugin_is_a_unit_of_its_folder_and_the_plugin_workspace(self):
        base = self.plugin_hashes(fixture_ids())
        self.assertEqual(set(base) - self.crates - set(scope.RESERVED), {"plugin-p1", "plugin-p2"})
        self.assertEqual(scope.record_names({"plugin-p1": "h"}), [("ubuntu", "plugin-p1", "h")])

        def changed(**ids):
            new = self.plugin_hashes(fixture_ids(**ids))
            return {u for u in base if base[u] != new[u]}
        # Its own folder: that plugin, and the crate whose tests read plugins/ (an alone input). Not the other plugin.
        self.assertEqual(changed(**{"plugins/p1": "x"}), {"plugin-p1"})
        self.assertEqual(changed(**{"plugins": "x", "plugins/p1": "x"}), {"plugin-p1", "app"})
        # The plugin workspace, the guest bindings, the host interface and the build script: each plugin.
        for path in scope.PLUGIN_INPUTS:
            self.assertTrue({"plugin-p1", "plugin-p2"} <= changed(**{path: "x"}), path)
        self.assertEqual(changed(**{"plugins/zygo-plugin-api": "x"}), {"plugin-p1", "plugin-p2"})
        # The workflow: each unit. The toolchain file: each crate and each plugin.
        self.assertEqual(changed(**{".github/workflows/ci.yml": "x"}), set(base))
        self.assertEqual(changed(**{"rust-toolchain.toml": "x"}), set(base) - set(scope.RESERVED))
        # A crate source does not change a plugin.
        self.assertFalse(changed(**{"crates/core": "x"}) & {"plugin-p1", "plugin-p2"})

    def test_plugins_of_the_work_tree(self):
        with tempfile.TemporaryDirectory() as root:
            self.assertEqual(scope.plugins_of(root), ())
            for name, manifest in (("b-plugin", True), ("a-plugin", True), ("api", False), ("Bad_name", True)):
                os.makedirs(os.path.join(root, "plugins", name, "zygo"))
                if manifest:
                    open(os.path.join(root, "plugins", name, "zygo", "plugin.toml"), "w").close()
            self.assertEqual(scope.plugins_of(root), ("a-plugin", "b-plugin"))
        self.assertIn("zygo-compact", scope.plugins_of(repo_root()))
        self.assertNotIn("zygo-plugin-api", scope.plugins_of(repo_root()))

    def test_test_folders_of_a_crate_are_alone_inputs(self):
        self.assertEqual(scope.TEST_FOLDERS, ("tests", "benches", "examples"))
        # core <- mid <- app ; core <- tool. A change under crates/<crate>/tests changes that crate and no dependent.
        for name in scope.TEST_FOLDERS:
            self.assertEqual(self.entry_changed("core", name), {"core"}, name)
            self.assertEqual(self.entry_changed("mid", name), {"mid"}, name)
            self.assertEqual(self.entry_changed("solo", name), {"solo"}, name)
            # `core` has the alone input crates/zygo: the whole folder.
            self.assertEqual(self.entry_changed("zygo", name), {"zygo", "core"}, name)

    def test_other_entries_of_a_crate_folder_propagate(self):
        # src, Cargo.toml, a data folder, and an entry that the base tree does not hold (build.rs).
        for name in ("src", "Cargo.toml", "data", "build.rs", "fixtures", "test", "tests.rs"):
            self.assertEqual(self.entry_changed("core", name), {"core", "mid", "app", "tool"}, name)
            self.assertEqual(self.entry_changed("mid", name), {"mid", "app"}, name)
            self.assertEqual(self.entry_changed("solo", name), {"solo"}, name)
        # An entry that goes away changes the dependents too.
        base = self.hashes(entries=fixture_entries())
        gone = fixture_entries()
        del gone["crates/core"]["data"]
        new = self.hashes(ids=fixture_ids(**{"crates/core": "x"}), entries=gone)
        self.assertEqual({u for u in base if base[u] != new[u]}, {"core", "mid", "app", "tool"})

    def test_outside_reads_of_the_two_classes(self):
        # docs/shared.md is a propagating read of `mid`; docs/only.md is a test-only read of `mid`.
        alone = ALONE + (("docs/only.md", ("mid",)),)
        ids = fixture_ids(**{"docs/only.md": "o3"})
        base = self.hashes(ids=ids, alone=alone, entries=fixture_entries())
        new = self.hashes(ids=dict(ids, **{"docs/only.md": "x"}), alone=alone, entries=fixture_entries())
        self.assertEqual({u for u in base if base[u] != new[u]}, {"mid"})
        new = self.hashes(ids=dict(ids, **{"docs/shared.md": "x"}), alone=alone, entries=fixture_entries())
        self.assertEqual({u for u in base if base[u] != new[u]}, {"mid", "app"})
        # A propagating read that names a path in the crate's own tests/ (the source of a `[[bin]]`, for example).
        table = TABLE + (("crates/core/tests/stub", ("core",)),)
        ids = fixture_ids(**{"crates/core/tests/stub": "s1"})
        base = self.hashes(ids=ids, table=table, entries=fixture_entries())
        new = self.hashes(ids=dict(ids, **{"crates/core": "x", "crates/core/tests/stub": "x"}), table=table,
                          entries=fixture_entries(**{"core/tests": "x"}))
        self.assertEqual({u for u in base if base[u] != new[u]}, {"core", "mid", "app", "tool"})

    def test_a_folder_without_entries_propagates_as_a_whole(self):
        # No table of entries, or no entry list for the folder of `core`: the whole folder is a propagating input.
        self.assertEqual(self.changed(ids=fixture_ids(**{"crates/core": "x"})), {"core", "mid", "app", "tool"})
        part = fixture_entries()
        del part["crates/core"]
        base = self.hashes(entries=part)
        new = self.hashes(ids=fixture_ids(**{"crates/core": "x"}), entries=part)
        self.assertEqual({u for u in base if base[u] != new[u]}, {"core", "mid", "app", "tool"})
        # `mid` has an entry list: its test folder stays alone.
        new = self.hashes(ids=fixture_ids(**{"crates/mid": "x"}), entries=dict(part, **{"crates/mid": dict(
            part["crates/mid"], tests="x")}))
        self.assertEqual({u for u in base if base[u] != new[u]}, {"mid"})
        # A whole-tree crate that another crate needs keeps its whole folder as the input of that crate.
        self.assertEqual(self.entry_changed("core", "tests", whole=("core",)), {"mid", "app", "tool"})
        # A member in the root folder: its directory is the root tree, which propagates as a whole.
        meta = dict(C11_FIXTURE, workspace_members=C11_FIXTURE["workspace_members"] + ["top 0.1.0", "leaf 0.1.0"],
                    packages=C11_FIXTURE["packages"] + [
                        {"id": "top 0.1.0", "name": "top", "manifest_path": ROOT + "/Cargo.toml", "dependencies": []},
                        {"id": "leaf 0.1.0", "name": "leaf", "manifest_path": ROOT + "/crates/leaf/Cargo.toml",
                         "dependencies": [{"name": "top", "kind": None, "path": ROOT}]}])
        members = scope.members_from_metadata(meta)
        self.assertEqual(members["top"]["dir"], "")
        base = self.hashes(members=members, entries=fixture_entries())
        new = self.hashes(members=members, entries=fixture_entries(), root="t2")
        self.assertEqual({u for u in base if base[u] != new[u]}, {"top", "leaf"})

    def test_ci_scripts_are_no_input_of_a_unit(self):
        # Only the workflow that runs the legs can change the result of a leg (C-G3). The files in scripts/ci cannot;
        # the scope-test job runs their tests on each run.
        self.assertEqual(scope.MECHANISM_INPUTS, (".github/workflows/ci.yml",))
        self.assertEqual(self.changed(ids=fixture_ids(**{"scripts/ci": "x"})), set())
        self.assertEqual(self.changed(ids=fixture_ids(**{".github/workflows/ci.yml": "x"})),
                         self.crates | {"install", "premises"})

    def legacy(self, ids, whole=()):
        inputs = scope.unit_inputs(self.members, ("rust-toolchain.toml",), ("prog",), TABLE, ALONE)
        return scope.legacy_hashes(self.members, inputs, ids, "t1", whole)

    def test_legacy_hash_is_the_hash_of_the_old_input_set(self):
        ids = fixture_ids(**{".github/workflows/ci.yml": scope.LEGACY_CI_ID, "scripts/ci": "now"})
        # The old code: scripts/ci was a mechanism input; its id is the id at LEGACY_COMMIT.
        inputs = scope.unit_inputs(self.members, ("rust-toolchain.toml",), ("prog",), TABLE, ALONE)
        old = scope.unit_hashes(self.members, dict(inputs, mechanism=[".github/workflows/ci.yml", "scripts/ci"]),
                                dict(ids, **{"scripts/ci": scope.LEGACY_SCRIPTS_CI_ID}), "t1", ())
        self.assertEqual(self.legacy(ids), old)
        # The legacy hash differs from the hash of the new input set, and does not depend on scripts/ci of HEAD.
        new = self.hashes(ids=ids)
        self.assertEqual({u for u in new if new[u] == old[u]}, set())
        self.assertEqual(self.legacy(fixture_ids(**{".github/workflows/ci.yml": scope.LEGACY_CI_ID,
                                                    "scripts/ci": "other"})), old)

    def test_legacy_hash_needs_the_ci_workflow_of_the_legacy_commit(self):
        # An old record does not cover a different workflow: no legacy hash.
        self.assertEqual(self.legacy(fixture_ids()), {})
        self.assertEqual(self.legacy(fixture_ids(**{".github/workflows/ci.yml": scope.LEGACY_CI_ID + "0"})), {})

    def test_legacy_names_skip_equal_hashes(self):
        ids = fixture_ids(**{".github/workflows/ci.yml": scope.LEGACY_CI_ID})
        hashes = self.hashes(ids=ids, whole=("solo",))
        legacy = self.legacy(ids, whole=("solo",))
        names = scope.record_names(hashes)
        old = scope.legacy_names(names, legacy)
        # The whole-tree crate has no mechanism input, so its legacy hash is its hash: no second name.
        self.assertEqual(set(old), {n for n in names if n[1] != "solo"})
        self.assertEqual(old[("ubuntu", "core", hashes["core"])], ("ubuntu", "core", legacy["core"]))
        self.assertEqual(scope.legacy_names(names, {}), {})

    def test_record_of_the_legacy_hash_counts(self):
        ids = fixture_ids(**{".github/workflows/ci.yml": scope.LEGACY_CI_ID})
        hashes = self.hashes(ids=ids)
        names = scope.record_names(hashes)
        old = scope.legacy_names(names, self.legacy(ids))
        # core has a record of its new hash, mid a record of its legacy hash, each other unit no record.
        core = ("ubuntu", "core", hashes["core"])
        mid = ("ubuntu", "mid", hashes["mid"])
        with tempfile.TemporaryDirectory() as folder:
            remote, commit = make_remote(folder, records=[core, old[mid]])
            read = sorted(set(names) | set(old.values()))
            records, _ = quiet(scope.read_records, remote, read, "main", wait=0)
            merged, via = scope.with_legacy(names, old, records)
            self.assertEqual(merged, {core: commit, mid: commit})
            self.assertEqual(via, {mid})
            plan = scope.make_plan(names, merged)
            self.assertEqual([c["name"] for c in plan["ubuntu-latest"]["crates"]], sorted(self.crates - {"core", "mid"}))
            table = scope.table(names, merged, via)
            self.assertEqual(table.count("recorded at " + commit), 2)
            self.assertEqual(table.count("recorded at " + commit + " (legacy hash)"), 1)
        # A failed read stays a failed read.
        self.assertEqual(scope.with_legacy(names, old, None), (None, set()))

    def test_schema_is_not_the_first_one(self):
        # The split of the inputs changed each crate hash; SCHEMA 2 makes the records of SCHEMA 1 not match.
        self.assertGreaterEqual(scope.SCHEMA, 2)

    def changed(self, **kwargs):
        base, new = self.hashes(), self.hashes(**kwargs)
        self.assertEqual(set(base), self.crates | {"install", "premises"})
        return {u for u in base if base[u] != new[u]}

    def names(self):
        return scope.record_names(self.hashes())

    def all_units(self, plan):
        self.assertEqual(list(plan), ["ubuntu-latest", "macos-latest", "windows-latest"])
        hashes = self.hashes()
        self.assertEqual(plan["ubuntu-latest"]["crates"], [{"name": n, "hash": hashes[n]} for n in sorted(self.crates)])
        for value, system, premises in (("ubuntu-latest", "ubuntu", True), ("macos-latest", "macos", True),
                                        ("windows-latest", "windows", False)):
            self.assertEqual(plan[value]["system"], system)
            self.assertEqual(plan[value]["install"], hashes["install"])
            self.assertEqual(plan[value]["premises"], hashes["premises"] if premises else None)
        # The crate units run on Linux only.
        self.assertEqual(plan["macos-latest"]["crates"], [])
        self.assertEqual(plan["windows-latest"]["crates"], [])
        self.assertEqual(scope.plan_lists(plan), (["ubuntu-latest"],
                                                  ["ubuntu-latest", "macos-latest", "windows-latest"],
                                                  ["ubuntu-latest", "macos-latest"]))

    def test_item_01(self):
        for digest in self.hashes().values():
            self.assertRegex(digest, "^[0-9a-f]{64}$")
        self.assertEqual(self.changed(ids=fixture_ids(**{"crates/core": "x"})), {"core", "mid", "app", "tool"})
        self.assertEqual(self.changed(ids=fixture_ids(**{"crates/mid": "x"})), {"mid", "app"})
        self.assertEqual(self.changed(ids=fixture_ids(**{"crates/solo": "x"})), {"solo"})
        # The two exceptions: `core` has an alone input below crates/zygo, and the changed file is the input of install.
        self.assertEqual(self.changed(ids=fixture_ids(**{"crates/zygo": "x"})), {"zygo", "core"})
        self.assertEqual(self.changed(ids=fixture_ids(**{"crates/zygo": "x", UPDATE_RS: "x"})),
                         {"zygo", "core", "install"})

    def test_item_02(self):
        self.assertEqual(self.changed(ids=fixture_ids(**{"docs/shared.md": "x"})), {"mid", "app"})
        self.assertEqual(self.changed(ids=fixture_ids(**{"fixtures/solo": "x"})), {"solo"})

    def test_item_03(self):
        for path in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml", ".gitattributes", ".cargo"):
            self.assertEqual(self.changed(ids=fixture_ids(**{path: "x"})), self.crates, path)
        self.assertEqual(self.changed(ids=fixture_ids(**{".github/workflows/ci.yml": "x"})),
                         self.crates | {"install", "premises"})
        inputs = scope.unit_inputs(self.members, (), ("prog",), TABLE, ALONE)
        base = scope.unit_hashes(self.members, inputs, fixture_ids(), "t1", ())
        new = scope.unit_hashes(self.members, inputs, fixture_ids(), "t1", (), schema=scope.SCHEMA + 1)
        self.assertEqual({u for u in base if base[u] != new[u]}, set(base))
        # The inputs of install and of premises change that unit only.
        self.assertEqual(self.changed(ids=fixture_ids(**{"scripts/install.sh": "x"})), {"install"})
        self.assertEqual(self.changed(ids=fixture_ids(**{"fixtures": "x"})), {"premises"})
        self.assertEqual(self.changed(ids=fixture_ids(**{"docs/work/prog/nodes": "x"})), {"premises"})

    def test_item_04(self):
        alone = (("docs/only.md", ("core",)),)
        base = self.hashes(ids=fixture_ids(**{"docs/only.md": "a"}), alone=alone)
        new = self.hashes(ids=fixture_ids(**{"docs/only.md": "b"}), alone=alone)
        self.assertEqual({u for u in base if base[u] != new[u]}, {"core"})

    def test_item_05(self):
        self.assertEqual(self.hashes(), self.hashes())
        self.assertEqual(self.changed(), set())
        self.assertEqual(self.names(), self.names())

    def test_item_06(self):
        cycle = scope.members_from_metadata({
            "workspace_root": ROOT, "workspace_members": ["a 0.1.0", "b 0.1.0", "c 0.1.0"],
            "packages": [pkg("a", deps=["b"]), pkg("b", dev=["a"]), pkg("c")]})
        ids = {"crates/a": "1", "crates/b": "2", "crates/c": "3"}
        base = self.hashes(ids=ids, members=cycle)
        self.assertEqual(set(base), {"a", "b", "c", "install", "premises"})
        # `a` and `b` have the same closure, thus the same propagating inputs. Each has its own folder as an alone
        # input, so the two hashes are different.
        self.assertNotEqual(base["a"], base["b"])
        self.assertNotEqual(base["a"], base["c"])
        new = self.hashes(ids=dict(ids, **{"crates/b": "x"}), members=cycle)
        self.assertEqual({u for u in base if base[u] != new[u]}, {"a", "b"})
        # With the top-level entries: the source of `b` changes the two; the tests of `b` change `b` only.
        entries = {"crates/" + n: {"src": "s", "tests": "t"} for n in "abc"}
        base = self.hashes(ids=ids, members=cycle, entries=entries)
        for name, want in (("src", {"a", "b"}), ("tests", {"b"})):
            new = self.hashes(ids=dict(ids, **{"crates/b": "x"}), members=cycle,
                              entries=dict(entries, **{"crates/b": dict(entries["crates/b"], **{name: "x"})}))
            self.assertEqual({u for u in base if base[u] != new[u]}, want, name)

    def test_item_07(self):
        self.assertEqual(self.changed(root="t2"), set())
        base, new = self.hashes(whole=("solo",)), self.hashes(root="t2", whole=("solo",))
        self.assertEqual({u for u in base if base[u] != new[u]}, {"solo"})
        # The hash of a whole-tree crate holds the root tree id and SCHEMA, and no other input.
        self.assertEqual(self.hashes(ids={}, whole=("solo",))["solo"], base["solo"])
        self.assertEqual(scope.WHOLE_TREE, ("zygo-scan",))

    def test_item_08(self):
        self.assertEqual(scope.labelled({"a": "1"}, ["a", "b"]), {"a": "1", "b": "absent"})
        # `.cargo` is not in the fixture table. The hash is the hash of the table that gives it the id `absent`.
        self.assertEqual(self.changed(ids=fixture_ids(**{".cargo": "absent"})), set())
        self.assertEqual(self.changed(ids=fixture_ids(**{".cargo": "x"})), self.crates)
        ids = fixture_ids()
        del ids["scripts/install.ps1"]
        self.assertEqual(self.changed(ids=ids), {"install"})
        self.assertEqual(self.changed(ids=dict(ids, **{"scripts/install.ps1": "absent"})), {"install"})

    def test_item_09(self):
        names = self.names()
        hashes = self.hashes()
        # Each crate on ubuntu only; install on the three systems; premises on ubuntu and macos.
        self.assertEqual(sorted(names), sorted(
            [("ubuntu", n, hashes[n]) for n in self.crates]
            + [(s, "install", hashes["install"]) for s in ("ubuntu", "macos", "windows")]
            + [(s, "premises", hashes["premises"]) for s in ("ubuntu", "macos")]))
        with tempfile.TemporaryDirectory() as folder:
            remote, _ = make_remote(folder)
            spy = Spy()
            records, text = quiet(scope.read_records, remote, names, "main", wait=0, git=spy)
            # A good read with the sentinel and no record ref: one fetch, no record, no warning.
            self.assertEqual(records, {})
            self.assertNotIn("::warning::", text)
            self.assertEqual(text.count("record read request"), 1)
            self.assertIn("git fetch", text)
            self.assertEqual(len(spy.fetches()), 1)
            fetch = spy.fetches()[0]
            self.assertEqual(fetch[:5], ["fetch", "--depth=1", "--filter=tree:0", "--no-tags", remote])
            self.assertEqual(fetch[5:], ["refs/ci/pass/%s/%s/%s/*:refs/got/%d/*" % (s, u, h, n)
                                         for n, (s, u, h) in enumerate(names)]
                             + ["refs/heads/main:refs/got/sentinel"])
            self.assertEqual(len(fetch[5:]), len(self.crates) + 3 + 2 + 1)
            self.assertNotIn("ls-remote", [args[0] for args, _ in spy.calls])
            self.all_units(scope.make_plan(names, records))
        with tempfile.TemporaryDirectory() as folder:
            # No refspec matches (the fetch here has no sentinel refspec): the real git exits with status 1 and
            # prints no message.
            remote, _ = make_remote(folder)
            spy = Spy(edit=lambda args: [a for a in args if not a.endswith(":refs/got/sentinel")])
            first = spy(scope.fetch_args(remote, names, "main"), folder, dict(os.environ))
            self.assertEqual((first.returncode, first.stdout, first.stderr), (1, "", ""))
            del spy.calls[:]
            waits = []
            records, text = quiet(scope.read_records, remote, names, "main", wait=7, git=spy, sleep=waits.append)
            self.assertIsNone(records)
            self.assertEqual(len(spy.fetches()), 3)
            self.assertEqual(waits, [7, 7])
            self.assertEqual(text.count("record read request"), 3)
            plan, text = quiet(scope.plan_from_read, names, records)
            self.assertEqual(text.count("::warning::"), 1)
            self.all_units(plan)
        with tempfile.TemporaryDirectory() as folder:
            # The default branch does not exist on the remote: the fetch stops with an error. A failed read.
            remote, _ = make_remote(folder, records=names, branch=None)
            spy = Spy()
            records, text = quiet(scope.read_records, remote, names, "main", wait=0, git=spy)
            self.assertIsNone(records)
            self.assertEqual(len(spy.fetches()), 3)
            self.all_units(quiet(scope.plan_from_read, names, records)[0])
        # With no remote the read is a failed read, and no git process starts.
        spy = Spy()
        records, text = quiet(scope.read_records, "", names, "main", wait=0, git=spy)
        self.assertIsNone(records)
        self.assertEqual(spy.calls, [])

    def test_missing_sentinel_is_a_failed_read(self):
        names = self.names()
        with tempfile.TemporaryDirectory() as folder:
            remote, _ = make_remote(folder, records=names)
            # The fetch without the sentinel refspec: exit status 0, each record ref, no sentinel ref.
            spy = Spy(edit=lambda args: [a for a in args if not a.endswith(":refs/got/sentinel")])
            records, text = quiet(scope.read_records, remote, names, "main", wait=0, git=spy)
            self.assertEqual(len(spy.fetches()), 3)
            self.assertIsNone(records)
            self.assertEqual(text.count("exit status 0 of the fetch, no sentinel ref"), 3)
            plan, text = quiet(scope.plan_from_read, names, records)
            self.assertEqual(text.count("::warning::"), 1)
            self.all_units(plan)

    def test_all_recorded_gives_empty_lists(self):
        names = self.names()
        with tempfile.TemporaryDirectory() as folder:
            remote, commit = make_remote(folder, records=names)
            records, text = quiet(scope.read_records, remote, names, "main", wait=0)
            self.assertEqual(records, {name: commit for name in names})
            plan, text = quiet(scope.plan_from_read, names, records)
            self.assertNotIn("::warning::", text)
            for value in ("ubuntu-latest", "macos-latest", "windows-latest"):
                self.assertEqual(plan[value]["crates"], [])
                self.assertIsNone(plan[value]["install"])
                self.assertIsNone(plan[value]["premises"])
            self.assertEqual(scope.plan_lists(plan), ([], [], []))
            # The form that the `if` of each job compares with.
            self.assertEqual([json.dumps(v, separators=(",", ":")) for v in scope.plan_lists(plan)], ["[]"] * 3)
            table = scope.table(names, records)
            self.assertEqual(table.count("recorded at " + commit), len(names))
            self.assertNotIn("| run |", table)

    def test_some_recorded_gives_the_other_units(self):
        names = self.names()
        hashes = self.hashes()
        there = [n for n in names if n[1] in ("core", "premises") or n[:2] == ("macos", "install")]
        # A record of a different hash and a record of a different system do not count.
        other = [("ubuntu", "mid", "0" * 64), ("windows", "mid", hashes["mid"])]
        with tempfile.TemporaryDirectory() as folder:
            remote, commit = make_remote(folder, records=there + other)
            records, _ = quiet(scope.read_records, remote, names, "main", wait=0)
            self.assertEqual(records, {name: commit for name in there})
            plan = scope.make_plan(names, records)
            self.assertEqual([c["name"] for c in plan["ubuntu-latest"]["crates"]], sorted(self.crates - {"core"}))
            self.assertEqual([plan[v]["install"] for v in plan], [hashes["install"], None, hashes["install"]])
            self.assertEqual([plan[v]["premises"] for v in plan], [None, None, None])
            self.assertEqual(scope.plan_lists(plan), (["ubuntu-latest"], ["ubuntu-latest", "windows-latest"], []))

    def test_labels_keep_input_sets_apart(self):
        # The same object id at two different paths.
        a = self.hashes(ids=fixture_ids(**{"docs/a.md": "same"}), table=(("docs/a.md", ("mid",)),))
        b = self.hashes(ids=fixture_ids(**{"docs/b.md": "same"}), table=(("docs/b.md", ("mid",)),))
        self.assertNotEqual(a["mid"], b["mid"])
        self.assertEqual(a["solo"], b["solo"])
        # A path whose name is a crate name: `tool` reads the path `solo`, or `tool` needs the crate `solo`.
        ids = fixture_ids(solo="dir-solo")
        path = self.hashes(ids=ids, table=(("solo", ("tool",)),))
        meta = dict(C11_FIXTURE, packages=[pkg("tool", deps=["solo"], dev=["core"]) if p["name"] == "tool" else p
                                           for p in C11_FIXTURE["packages"]])
        crate = self.hashes(ids=ids, table=(), members=scope.members_from_metadata(meta))
        self.assertNotEqual(path["tool"], crate["tool"])
        # The same paths and ids give install and premises different hashes: the unit name is in the text.
        self.assertNotEqual(scope.digest({"unit": "install", "inputs": {}}), scope.digest({"unit": "premises", "inputs": {}}))
        self.assertEqual(scope.digest({"b": 1, "a": "ü"}), hashlib.sha256('{"a":"ü","b":1}'.encode("utf-8")).hexdigest())

    def test_token_is_not_in_a_url_or_the_output(self):
        names = self.names()
        word = "word-" + "q" * 24
        basic = base64.b64encode(("x-access-token:" + word).encode()).decode()
        old = os.environ.get("GH_TOKEN")
        os.environ["GH_TOKEN"] = word
        try:
            with tempfile.TemporaryDirectory() as folder:
                remote, _ = make_remote(folder)
                spy = Spy()
                records, text = quiet(scope.read_records, remote, names, "main", word, wait=0, git=spy)
                self.assertEqual(records, {})
                # A failed fetch whose message holds the token and its header form.
                bad = subprocess.CompletedProcess([], 128, "", "fatal: %s and %s in https://%s@host/x" % (word, basic, word))
                fail = Spy(result=bad)
                records, more = quiet(scope.read_records, remote, names, "main", word, wait=0, git=fail)
                self.assertIsNone(records)
                self.assertIn("fatal: *** and *** in https://***@host/x", more)
        finally:
            if old is None:
                del os.environ["GH_TOKEN"]
            else:
                os.environ["GH_TOKEN"] = old
        self.assertEqual(len(spy.calls), 3)
        for args, env in spy.calls + fail.calls:
            for arg in args:
                self.assertNotIn(word, arg)
                self.assertNotIn(basic, arg)
            self.assertNotIn("GH_TOKEN", env)
            self.assertEqual(env["GIT_CONFIG_COUNT"], "1")
            self.assertEqual(env["GIT_CONFIG_KEY_0"], "http.extraheader")
            self.assertEqual(env["GIT_CONFIG_VALUE_0"], "AUTHORIZATION: basic " + basic)
        for out in (text, more):
            self.assertNotIn(word, out)
            self.assertNotIn(basic, out)
        # An empty token sets no header.
        with tempfile.TemporaryDirectory() as folder:
            remote, _ = make_remote(folder)
            spy = Spy()
            quiet(scope.read_records, remote, names, "main", "", wait=0, git=spy)
            for _, env in spy.calls:
                self.assertEqual(env.get("GIT_CONFIG_VALUE_0"), os.environ.get("GIT_CONFIG_VALUE_0"))

    def test_item_10(self):
        for name in ("install", "premises", "plugin-x", "Upper", "under_score", "a/b", "a b", ""):
            members = dict(self.members, **{name: {"dir": "crates/x", "deps": set()}})
            with self.assertRaises(SystemExit, msg=name) as caught:
                scope.check_names(members)
            self.assertNotIn(caught.exception.code, (0, None), name)
        scope.check_names(self.members)
        scope.check_names({"a-1": {}, "zygo-scan": {}})

    def test_item_11(self):
        root = repo_root()
        paths = scope.unit_inputs({}, (), scope.programs(root), (), ())["premises"]
        with open(os.path.join(root, "docs", "premises.md"), encoding="utf-8") as fh:
            text = fh.read()
        cited = premises_cited(text)
        self.assertTrue(cited, "docs/premises.md cites no path")
        self.assertEqual([p for p in cited if not any(scope.under(p, e) for e in paths)], [])
        fixture = ("| P1 | evidence `fixtures/a/b.json`, `docs/premises.md`, `scripts/other/x.sh` and `crates/x/y.rs` |\n"
                   "Text outside a table: `docs/not/read.md`\n")
        self.assertEqual(premises_cited(fixture), ["docs/premises.md", "fixtures/a/b.json", "scripts/other/x.sh"])
        self.assertEqual([p for p in premises_cited(fixture) if not any(scope.under(p, e) for e in paths)],
                         ["scripts/other/x.sh"])

    def test_real_tree_gives_a_hash_for_each_unit(self):
        root = repo_root()
        members = scope.members_from_metadata(json.loads(subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=root, check=True, capture_output=True,
            text=True).stdout))
        calls = []

        def run(cmd, cwd, text=None):
            calls.append([c for c in cmd[:3] if not c.startswith("--")])
            return scope.run(cmd, cwd, text)

        hashes = scope.real_hashes(root, members, run)
        # The number of git processes is constant: one for the ids of the input paths, one for the top-level entries
        # of the member folders.
        self.assertEqual(calls, [["git", "cat-file"], ["git", "ls-tree"]])
        plugins = {scope.PLUGIN_PREFIX + p for p in scope.plugins_of(root)}
        self.assertIn("plugin-zygo-compact", plugins)
        self.assertEqual(set(hashes), set(members) | {"install", "premises"} | plugins)
        self.assertEqual(len(scope.record_names(hashes)), len(members) + 3 + 2 + len(plugins))
        self.assertGreater(len(set(hashes.values())), len(members) // 2)

    def test_each_input_path_of_the_real_tree_has_an_id(self):
        root = repo_root()
        members = real_members(root)
        paths = scope.input_paths(scope.real_inputs(root, members))
        ids, root_tree = scope.object_ids(root, paths)
        self.assertRegex(root_tree, "^[0-9a-f]{40,64}$")
        tracked = subprocess.run(["git", "ls-files"], cwd=root, check=True, capture_output=True,
                                 text=True).stdout.splitlines()
        # The table holds a folder and also a path below it (crates/zygo and crates/zygo/tests/common, for example).
        self.assertTrue([p for p in paths if any(q != p and scope.under(q, p) for q in paths)])
        there = [p for p in paths if any(scope.under(t, p) for t in tracked)]
        self.assertGreater(len(there), 40)
        self.assertEqual([p for p in there if p not in ids], [])
        for p in there:
            want = subprocess.run(["git", "rev-parse", "HEAD:" + p], cwd=root, check=True, capture_output=True,
                                  text=True).stdout.strip()
            self.assertEqual(ids[p], want, p)
        # A path with no object has no id; it hashes as `absent`.
        self.assertEqual([p for p in paths if p in ids and p not in there], [])

    def test_changed_file_changes_the_units_that_must_run(self):
        # The hashes of the real tree with one changed file. The changed tree is made with a temporary index and a
        # temporary object folder, so the checkout does not change.
        root = repo_root()
        members = real_members(root)
        base = scope.real_hashes(root, members)
        every = set(base)
        objects = subprocess.run(["git", "rev-parse", "--path-format=absolute", "--git-path", "objects"], cwd=root,
                                 check=True, capture_output=True, text=True).stdout.strip()
        with tempfile.TemporaryDirectory() as tmp:
            os.mkdir(os.path.join(tmp, "objects"))
            env = dict(os.environ, GIT_INDEX_FILE=os.path.join(tmp, "index"),
                       GIT_OBJECT_DIRECTORY=os.path.join(tmp, "objects"), GIT_ALTERNATE_OBJECT_DIRECTORIES=objects)

            def run(cmd, cwd, text=None):
                return subprocess.run(cmd, cwd=cwd, env=env, check=True, capture_output=True, text=True,
                                      input=text).stdout

            def changed(path, mode=None):
                run(["git", "read-tree", "HEAD"], root)
                if mode:  # the same blob with another mode
                    blob = run(["git", "rev-parse", "HEAD:" + path], root).strip()
                else:
                    blob = run(["git", "hash-object", "-w", "--stdin"], root, "a change of " + path + "\n").strip()
                run(["git", "update-index", "--add", "--cacheinfo", (mode or "100644") + "," + blob + "," + path], root)
                tree = run(["git", "write-tree"], root).strip()
                hashes = scope.real_hashes(root, members, run, tree)
                return {u for u in every if hashes[u] != base[u]}

            # (the changed file, units that must run, units that must not run)
            cases = [
                ("crates/zygo/src/main.rs", {"zygo", "zygo-core", "zygo-scan"}, {"zygo-proxy", "premises", "install"}),
                ("crates/zygo-hooks/src/lib.rs", {"zygo-hooks", "zygo", "zygo-launch", "zygo-core", "zygo-scan"},
                 {"zygo-proxy", "zygo-config", "premises"}),
                ("crates/zygo-usage/src/lib.rs", {"zygo-usage", "zygo", "zygo-core", "zygo-scan"}, {"zygo-config"}),
                ("fixtures/claude-code/help.txt",
                 {"premises", "zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-redact", "zygo-workspace",
                  "zygo-scan"}, {"zygo-config", "zygo-usage", "install"}),
                ("fixtures/tmux/a-new-capture.txt", {"premises", "zygo-launch", "zygo-scan"},
                 every - {"premises", "zygo-launch", "zygo-scan"}),
                ("docs/specs/2026-11-20-workspaces-design.md", {"premises", "zygo-scan"}, {"install"}),
                ("docs/specs/2026-11-18-zygo-design.md", {"premises", "zygo-config", "zygo-scan"}, {"install"}),
                # A spec file that no premise script reads.
                ("docs/specs/2026-11-29-ci-result-cascade-design.md", {"zygo-scan"}, every - {"zygo-scan"}),
                ("scripts/install.sh", {"install", "zygo-scan"}, every - {"install", "zygo-scan"}),
                # A file of the CI scripts changes the scan alone (C-G3); ci.yml changes each unit.
                ("scripts/ci/scope.py", {"zygo-scan"}, every - {"zygo-scan"}),
                ("scripts/ci/workflow_test.py", {"zygo-scan"}, every - {"zygo-scan"}),
                (".github/workflows/ci.yml", every, set()),
            ]
            for path, must, must_not in cases:
                got = changed(path)
                self.assertEqual(must - got, set(), path)
                self.assertEqual(must_not & got, set(), path)
            # The split of a crate folder. zygo-scan is the whole-tree crate: each change runs it.
            core = {n for n in members if "zygo-core" in scope.closure(n, members)}
            self.assertGreater(len(core), 10)
            exact = [
                # A test file of zygo-core: zygo-core alone, and no crate that needs it.
                ("crates/zygo-core/tests/client.rs", {"zygo-core", "zygo-scan"}),
                ("crates/zygo-core/tests/a-new-test.rs", {"zygo-core", "zygo-scan"}),
                ("crates/zygo-core/src/lib.rs", core | {"zygo-scan"}),
                ("crates/zygo-core/Cargo.toml", core | {"zygo-scan"}),
                ("crates/zygo-core/build.rs", core | {"zygo-scan"}),
                # zygo-core (tests/client_boundary.rs) reads the whole of crates/ alone; zygo-workspace (tests/mux.rs)
                # reads the folders of its dependents.
                ("crates/zygo-launch/tests/stub_launch.rs", {"zygo-launch", "zygo-core", "zygo-workspace", "zygo-scan"}),
                ("crates/zygo/tests/cli_surface.rs", {"zygo", "zygo-core", "zygo-workspace", "zygo-scan"}),
                # Only a test of zygo-config reads this spec file: no crate that needs zygo-config runs.
                ("docs/specs/2026-11-18-zygo-design.md", {"zygo-config", "zygo-scan", "premises"}),
            ]
            for path, want in exact:
                self.assertEqual(changed(path), want, path)
            # A change of the mode only: the same units as a change of the content.
            self.assertEqual(changed("crates/zygo-core/Cargo.toml", "100755"), core | {"zygo-scan"})
            self.assertEqual(changed("crates/zygo-core/tests/client.rs", "100755"), {"zygo-core", "zygo-scan"})
            # The checkout has no change: the index and the objects of the test are in the temporary folder.
            self.assertTrue(os.listdir(os.path.join(tmp, "objects")))

    def test_premises_inputs_name_the_spec_files_that_the_scripts_read(self):
        # Each docs/specs/ file that a premise script names is an input of `premises`, and no other spec file is.
        root = repo_root()
        files = [os.path.join(root, "scripts", "check-premises.sh"), os.path.join(root, "scripts", "test-check-premises.sh")]
        for folder, _, names in os.walk(os.path.join(root, "scripts", "premises")):
            files += [os.path.join(folder, n) for n in names]
        named, whole = set(), []
        for f in sorted(files):
            with open(f, encoding="utf-8", errors="replace") as fh:
                text = fh.read()
            named.update(re.findall(r"docs/specs/[A-Za-z0-9._-]+\.md", text))
            # A script that reads the folder as a whole: a pattern after the folder name, or a `find` of it.
            if re.search(r"docs/specs/?[\"']?/?[*?\[]|find [^\n|;]*docs/specs", text):
                whole.append(scope.rel_posix(f, root))
        self.assertEqual(whole, [])
        self.assertIn("docs/specs/2026-11-18-zygo-design.md", named)
        specs = sorted(p for p in scope.PREMISES_INPUTS if scope.under(p, "docs/specs"))
        self.assertEqual(specs, sorted(named))
        for p in specs:
            self.assertTrue(os.path.isfile(os.path.join(root, p)), p)

    def test_plan_command_with_no_repository_plans_each_unit(self):
        script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "scope.py")
        with tempfile.TemporaryDirectory() as folder:
            env = {k: v for k, v in os.environ.items() if k not in ("GH_TOKEN", "GITHUB_TOKEN", "GITHUB_REPOSITORY")}
            env["GITHUB_OUTPUT"] = os.path.join(folder, "output")
            env["GITHUB_STEP_SUMMARY"] = os.path.join(folder, "summary")
            done = subprocess.run([sys.executable, script, "plan"], cwd=repo_root(), env=env, capture_output=True,
                                  text=True)
            self.assertEqual(done.returncode, 0, done.stderr)
            self.assertEqual(done.stdout.count("::warning::"), 1)
            self.assertNotIn("record read request", done.stdout)
            rows = [line for line in done.stdout.splitlines() if line.startswith("| ") and line.endswith("| run |")]
            with open(env["GITHUB_OUTPUT"], encoding="utf-8") as fh:
                lines = fh.read().splitlines()
            self.assertEqual([line.split("=", 1)[0] for line in lines],
                             ["plan", "test_os", "check_os", "install_os", "premises_os", "default_set", "test_shards"])
            out = {line.split("=", 1)[0]: json.loads(line.split("=", 1)[1]) for line in lines}
            crates = out["plan"]["ubuntu-latest"]["crates"]
            self.assertEqual(len(rows), len(crates) + 3 + 2)
            self.assertIn("zygo-scan", [c["name"] for c in crates])
            self.assertIn("plugin-zygo-compact", [c["name"] for c in crates])
            self.assertEqual(out["default_set"], list(scope.DEFAULT_SET_CRATES))
            self.assertEqual(out["test_os"], ["ubuntu-latest"])
            self.assertEqual(out["check_os"], ["ubuntu-latest", "macos-latest", "windows-latest"])
            self.assertEqual(out["test_shards"], scope.test_shards(crates))
            self.assertEqual(len(out["test_shards"]), scope.MAX_TEST_SHARDS)
            self.assertEqual(out["install_os"], ["ubuntu-latest", "macos-latest", "windows-latest"])
            self.assertEqual(out["premises_os"], ["ubuntu-latest", "macos-latest"])
            with open(env["GITHUB_STEP_SUMMARY"], encoding="utf-8") as fh:
                summary = fh.read()
            for row in rows:
                self.assertIn(row, summary)


class CheckAndMux(unittest.TestCase):
    """CI-1: the `check` matrix of the plan, and the folders that tests/mux.rs reads."""

    def test_check_os_has_the_three_systems_when_zygo_is_in_the_plan(self):
        names = [("ubuntu", "zygo", "a" * 64), ("ubuntu", "zygo-core", "b" * 64)]
        plan = scope.make_plan(names, {})
        self.assertEqual(scope.check_os(plan), ["ubuntu-latest", "macos-latest", "windows-latest"])
        self.assertEqual(scope.check_os(scope.make_plan(names, None)),
                         ["ubuntu-latest", "macos-latest", "windows-latest"])

    def test_check_os_is_empty_when_zygo_is_not_in_the_plan(self):
        names = [("ubuntu", "zygo", "a" * 64), ("ubuntu", "zygo-core", "b" * 64)]
        self.assertEqual(scope.check_os(scope.make_plan(names, {names[1]: "c"})), ["ubuntu-latest", "macos-latest",
                                                                                   "windows-latest"])
        self.assertEqual(scope.check_os(scope.make_plan(names, {names[0]: "c"})), [])
        self.assertEqual(scope.check_os(scope.make_plan([("ubuntu", "zygo-core", "b" * 64)], {})), [])
        self.assertEqual(scope.check_os(scope.make_plan([], {})), [])

    def test_plan_output_has_the_check_os_line(self):
        self.assertIn("  check_os=<JSON>", scope.__doc__)

    def test_workspace_reads_the_folders_of_its_dependents(self):
        root = repo_root()
        members = scope.members_from_metadata(json.loads(subprocess.run(
            ["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=root, check=True, capture_output=True,
            text=True).stdout))
        dependents = sorted(n for n in members if "zygo-workspace" in members[n]["deps"])
        self.assertTrue(dependents)
        entry = dict(scope.ALONE_READS)
        for name in dependents:
            self.assertIn("zygo-workspace", entry.get("crates/" + name, ()), name)
        self.assertEqual(sorted(p for p, cs in scope.ALONE_READS if "zygo-workspace" in cs and p.startswith("crates/")),
                         sorted("crates/" + n for n in dependents))
        # tests/mux.rs reads the same folders: its list names each dependent, and no other crate.
        with open(os.path.join(root, "crates", "zygo-workspace", "tests", "mux.rs"), encoding="utf-8") as fh:
            text = fh.read()
        listed = re.findall(r'root\.join\("crates/([a-z0-9-]+)"\)', text)
        self.assertEqual(sorted(set(listed) - {"zygo-workspace"}), dependents)


class Shards(unittest.TestCase):
    """scope.test_shards: the planned crates split over at most MAX_TEST_SHARDS parallel jobs (D5)."""

    def crates(self, names):
        return [{"name": n, "hash": "h" + n} for n in names]

    def names(self, shards):
        return sorted(c["name"] for s in shards for c in s["crates"])

    def test_shard_each_crate_in_exactly_one_shard(self):
        names = ["zygo", "zygo-core", "zygo-launch", "zygo-proxy", "zygo-redact", "plugin-zygo-hud", "zygo-new"]
        shards = scope.test_shards(self.crates(names))
        self.assertEqual(self.names(shards), sorted(names))
        for shard in shards:
            for crate in shard["crates"]:
                self.assertEqual(crate["hash"], "h" + crate["name"])

    def test_shard_none_empty_and_count_at_most_the_maximum(self):
        self.assertEqual(scope.MAX_TEST_SHARDS, 4)
        for n in range(1, 30):
            names = ["c%d" % i for i in range(n)]
            shards = scope.test_shards(self.crates(names))
            self.assertLessEqual(len(shards), scope.MAX_TEST_SHARDS)
            self.assertEqual(len(shards), min(n, scope.MAX_TEST_SHARDS))
            self.assertTrue(all(s["crates"] for s in shards))
            self.assertEqual(self.names(shards), sorted(names))
            self.assertEqual([s["id"] for s in shards], list(range(1, len(shards) + 1)))

    def test_shard_one_crate_gives_one_shard(self):
        shards = scope.test_shards(self.crates(["zygo-core"]))
        self.assertEqual(shards, [{"id": 1, "crates": self.crates(["zygo-core"])}])

    def test_shard_no_crate_gives_no_shard(self):
        self.assertEqual(scope.test_shards([]), [])

    def test_shard_is_stable_and_sorted_by_name(self):
        names = sorted(scope.TEST_WEIGHTS)
        a = scope.test_shards(self.crates(names))
        b = scope.test_shards(self.crates(list(reversed(names))))
        self.assertEqual(a, b)
        for shard in a:
            listed = [c["name"] for c in shard["crates"]]
            self.assertEqual(listed, sorted(listed))

    def test_shard_heavy_crates_do_not_share_a_shard(self):
        shards = scope.test_shards(self.crates(sorted(scope.TEST_WEIGHTS)))
        where = {c["name"]: s["id"] for s in shards for c in s["crates"]}
        heavy = sorted(scope.TEST_WEIGHTS, key=lambda n: -scope.TEST_WEIGHTS[n])[:scope.MAX_TEST_SHARDS]
        self.assertEqual(len({where[n] for n in heavy}), scope.MAX_TEST_SHARDS)

    def test_shard_all_crate_plan_finishes_below_the_limit(self):
        shards = scope.test_shards(self.crates(sorted(scope.TEST_WEIGHTS)))
        for shard in shards:
            self.assertLess(scope.shard_seconds(shard), 25 * 60 / 2)

    def test_shard_default_set_crates_pay_the_plugin_build_once_per_shard(self):
        shard = {"id": 1, "crates": self.crates(["zygo", "zygo-launch", "zygo-core"])}
        w = scope.TEST_WEIGHTS
        self.assertEqual(scope.shard_seconds(shard),
                         w["zygo"] + w["zygo-launch"] + w["zygo-core"] + scope.PLUGIN_BUILD_SECONDS)
        shard = {"id": 1, "crates": self.crates(["zygo-core"])}
        self.assertEqual(scope.shard_seconds(shard), w["zygo-core"])

    def test_shard_plugin_host_alone_builds_the_default_set(self):
        # rights.rs `the_plugins_built_on_1_0_0_load_unchanged` reads target/plugins (PR #409 shard 4).
        self.assertIn("zygo-plugin-host", scope.DEFAULT_SET_CRATES)
        shard = {"id": 1, "crates": self.crates(["zygo-plugin-host"])}
        self.assertEqual(scope.shard_seconds(shard), scope.TEST_WEIGHTS["zygo-plugin-host"] + scope.PLUGIN_BUILD_SECONDS)

    def test_shard_unknown_crate_gets_the_default_weight(self):
        shard = {"id": 1, "crates": self.crates(["zygo-unknown"])}
        self.assertEqual(scope.shard_seconds(shard), scope.DEFAULT_TEST_WEIGHT)

    def test_shard_weight_table_names_real_crates_and_plugins(self):
        root = repo_root()
        for name in scope.TEST_WEIGHTS:
            if name.startswith(scope.PLUGIN_PREFIX):
                path = os.path.join(root, scope.PLUGINS_DIR, name[len(scope.PLUGIN_PREFIX):], "zygo", "plugin.toml")
            else:
                path = os.path.join(root, "crates", name, "Cargo.toml")
                if not os.path.isfile(path):
                    path = os.path.join(root, "tools", name.replace("zygo-", ""), "Cargo.toml")
            self.assertTrue(os.path.isfile(path), name)

    def test_shard_of_a_failed_record_read_plan_holds_every_crate_once(self):
        names = [("ubuntu", "zygo-core", "a" * 64), ("ubuntu", "zygo-redact", "b" * 64)]
        plan = scope.make_plan(names, None)
        shards = scope.test_shards(plan["ubuntu-latest"]["crates"])
        self.assertEqual(self.names(shards), ["zygo-core", "zygo-redact"])


PREMISES_CITED = re.compile(r"`((?:fixtures|docs|scripts)/[^` ]+)`")


def premises_cited(text):
    """The paths that the table rows of the text cite in backticks, with the pattern of scripts/check-premises.sh.
    That script opens the paths of the evidence cell of each row of a table, and of no other text."""
    rows = [line for line in text.splitlines() if line.startswith("|")]
    return sorted(set(PREMISES_CITED.findall("\n".join(rows))))


if __name__ == "__main__":
    unittest.main(verbosity=2)
