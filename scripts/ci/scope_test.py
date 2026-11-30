#!/usr/bin/env python3
"""Tests for scope.py. Run: python3 scripts/ci/scope_test.py"""

import json
import os
import re
import subprocess
import sys
import tempfile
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


class Select(unittest.TestCase):
    def setUp(self):
        self.members = scope.members_from_metadata(FIXTURE)

    def sel(self, files):
        return scope.render(scope.select(files, self.members, TABLE))

    def test_metadata_edges(self):
        self.assertEqual(self.members["app"], {"dir": "crates/app", "deps": {"mid"}})
        self.assertEqual(self.members["tool"]["deps"], {"core"})

    def test_one_crate_selects_it_and_its_dependents(self):
        self.assertEqual(self.sel(["crates/core/src/lib.rs"]), "-p app -p core -p mid -p tool")
        self.assertEqual(self.sel(["crates/mid/tests/t.rs"]), "-p app -p mid")

    def test_leaf_crate_selects_only_itself(self):
        self.assertEqual(self.sel(["crates/app/src/main.rs"]), "-p app")
        self.assertEqual(self.sel(["crates/solo/Cargo.toml"]), "-p solo")

    def test_cargo_lock_selects_all(self):
        self.assertEqual(self.sel(["crates/app/src/main.rs", "Cargo.lock"]), "all")

    def test_workspace_files_select_all(self):
        for f in ["Cargo.toml", "rust-toolchain.toml", "rust-toolchain", ".cargo/config.toml"]:
            self.assertEqual(self.sel([f]), "all", f)

    def test_docs_only_selects_none(self):
        self.assertEqual(self.sel(["docs/other.md", "docs/a/b.md"]), "none")
        self.assertEqual(self.sel([]), "none")
        self.assertEqual(scope.render(scope.select(["docs/other.md"], self.members, TABLE, (), "solo")), "none")

    def test_file_outside_crates_and_docs_selects_the_scan_crate_alone(self):
        # tests/forbidden_content.rs (crate zygo) scans every tracked file; "solo" stands in for zygo here.
        for f in ["README.md", "LICENSE", "scripts/x.sh", ".gitignore", "deny.toml", ".config/nextest.toml",
                  ".github/workflows/other.yml"]:
            self.assertEqual(scope.render(scope.select([f], self.members, TABLE, (), "solo")), "-p solo", f)
        # Added after the closure: a scan crate with dependents does not select them.
        self.assertEqual(scope.render(scope.select(["scripts/x.sh"], self.members, TABLE, (), "core")), "-p core")
        # A file under crates/ outside every member, and a scan crate that is not a member, select nothing.
        self.assertEqual(scope.render(scope.select(["crates/README.md"], self.members, TABLE, (), "solo")), "none")
        self.assertEqual(scope.render(scope.select(["scripts/x.sh"], self.members, TABLE, (), "nope")), "none")

    def test_ci_workflow_selects_all(self):
        self.assertEqual(self.sel([".github/workflows/ci.yml"]), "all")
        self.assertEqual(self.sel([".github/workflows/other.yml"]), "none")

    def test_docs_file_read_by_a_crate_selects_it(self):
        self.assertEqual(self.sel(["docs/shared.md"]), "-p app -p mid")
        self.assertEqual(self.sel(["fixtures/solo/a/b.json"]), "-p solo")
        self.assertEqual(self.sel(["fixtures/solo-other/x"]), "none")

    def test_alone_reads_add_the_crate_without_its_dependents(self):
        alone = (("crates/app", ("core",)), ("docs/only.md", ("core",)))
        self.assertEqual(scope.render(scope.select(["crates/app/src/main.rs"], self.members, TABLE, alone)),
                         "-p app -p core")
        self.assertEqual(scope.render(scope.select(["docs/only.md"], self.members, TABLE, alone)), "-p core")
        # An alone read matches the changed path, not a crate selected through dependents (app here).
        self.assertEqual(scope.render(scope.select(["crates/mid/src/lib.rs"], self.members, TABLE, alone)),
                         "-p app -p mid")
        self.assertEqual(scope.render(scope.select(["crates/solo/x.rs"], self.members, TABLE, alone)), "-p solo")

    def test_windows_separators(self):
        self.assertEqual(self.sel(["crates\\app\\src\\main.rs"]), "-p app")


class GitNames(unittest.TestCase):
    def test_nul_separated_names_with_non_ascii_bytes(self):
        data = "docs/ünï.md\0crates/zygo/src/naïve.rs\0a b.txt\0".encode("utf-8")
        self.assertEqual(scope.split_z(data), ["docs/ünï.md", "crates/zygo/src/naïve.rs", "a b.txt"])
        self.assertEqual(scope.split_z(b""), [])

    def test_changed_files_reads_a_non_ascii_name_unquoted(self):
        with tempfile.TemporaryDirectory() as d:
            def git(*a):
                subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@t", *a], cwd=d, check=True,
                               capture_output=True)
            git("init", "-q", "-b", "main")
            git("commit", "-q", "--allow-empty", "-m", "base")
            os.makedirs(os.path.join(d, "crates", "zygo"))
            with open(os.path.join(d, "crates", "zygo", "ünï.rs"), "w", encoding="utf-8") as fh:
                fh.write("x\n")
            git("add", "-A")
            git("commit", "-q", "-m", "change")
            self.assertEqual(scope.changed_files("HEAD~1", d), ["crates/zygo/ünï.rs"])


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
            reads = scope.conformance_reads(root)
            self.assertEqual(reads, (
                ("fixtures/b", ("zygo-core",)),
                ("fixtures/c/y.json", ("zygo-core",)),
                ("fixtures/other/x.json", ("zygo-core",)),
            ))
            members = scope.members_from_metadata(FIXTURE)
            members["zygo-core"] = {"dir": "crates/zygo-core", "deps": set()}
            members["dep"] = {"dir": "crates/dep", "deps": {"zygo-core"}}

            def sel(f):
                return scope.render(scope.select([f], members, (), reads, "solo"))
            # zygo-core alone (not `dep`, which depends on it), with the scan crate.
            self.assertEqual(sel("fixtures/b/new.json"), "-p solo -p zygo-core")
            self.assertEqual(sel("fixtures/c/y.json"), "-p solo -p zygo-core")
            self.assertEqual(sel("fixtures/c/z.json"), "-p solo")
            self.assertEqual(sel("fixtures/b-v2/new.json"), "-p solo")

    def test_cited_path_without_a_test_citation_stays_exact(self):
        with tempfile.TemporaryDirectory() as root:
            self.write(root, "a.toml", 'note = "crates/x/tests/t.rs"\n')
            self.assertEqual(scope.conformance_reads(root), (("crates/x/tests/t.rs", ("zygo-core",)),))

    def test_no_conformance_folder_reads_nothing(self):
        with tempfile.TemporaryDirectory() as root:
            self.assertEqual(scope.conformance_reads(root), ())

    def test_cited_test_file_of_another_crate_selects_zygo_core(self):
        script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "scope.py")

        def run(f):
            out = subprocess.run([sys.executable, script, "--files", f], cwd=repo_root(), check=True,
                                 capture_output=True, text=True).stdout.split()
            return [out[i + 1] for i in range(0, len(out) - 1, 2) if out[i] == "-p"]

        cited = run("crates/zygo-hooks/tests/hooks_basic.rs")
        self.assertIn("zygo-core", cited)
        self.assertIn("zygo-hooks", cited)
        # zygo-hooks and zygo have `test:` citations, so every file of those crates selects zygo-core: an uncited
        # test file, a helper module, the manifest (conformance_tree reads it) and a src module file (the `mod`
        # tree that reaches a cited test).
        for f in ["crates/zygo-hooks/tests/shaping_off.rs", "crates/zygo-hooks/tests/common/shaping.rs",
                  "crates/zygo-hooks/Cargo.toml", "crates/zygo/src/cmd/mod.rs"]:
            self.assertIn("zygo-core", run(f), f)
        # The conformance read selects zygo-core alone, not its dependents: zygo-proxy and zygo-workspace depend on
        # zygo-core but not on zygo-hooks.
        self.assertEqual(run("crates/zygo-hooks/src/token.rs"), ["zygo", "zygo-core", "zygo-hooks", "zygo-launch"])
        # A src file of a crate that docs/conformance/*.toml does not cite, and whose dependents closure does not hold
        # zygo-core, does not select zygo-core. The cited set is read at run time, so new citations do not break this.
        root = repo_root()
        reads = scope.conformance_reads(root)
        meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=root, check=True,
                              capture_output=True, text=True).stdout
        members = scope.members_from_metadata(json.loads(meta))
        tracked = subprocess.run(["git", "ls-files"], cwd=root, check=True, capture_output=True,
                                 text=True).stdout.splitlines()
        candidate = None
        for name in sorted(members):
            d = members[name]["dir"]
            if name == "zygo-core" or "zygo-core" in scope.dependents_closure({name}, members):
                continue
            if any(scope.under(d, e) or scope.under(e, d) for e, _ in reads):
                continue
            src = sorted(t for t in tracked if scope.under(t, d + "/src") and t.endswith(".rs"))
            if src:
                candidate = src[0]
                break
        if candidate is None:
            self.skipTest("every crate is cited")
        self.assertNotIn("zygo-core", run(candidate), candidate)

    def test_file_outside_crates_and_docs_selects_zygo_alone(self):
        script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "scope.py")

        def run(f):
            return subprocess.run([sys.executable, script, "--files", f], cwd=repo_root(), check=True,
                                  capture_output=True, text=True).stdout.strip()

        self.assertEqual(run("scripts/install.sh"), "-p zygo")
        self.assertEqual(run(".gitignore"), "-p zygo")
        self.assertEqual(run("docs/x.md"), "none")


# ---- The outside-read table against the real crate sources ----

INCLUDE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"')
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')
HELPER = re.compile(r'(?<![.\w])(?:\w+::)?(?:repo|root|repo_root|ws_root)\(\)')
TARGET_PATH = re.compile(r'^\s*path\s*=\s*"([^"]+)"')
PATH_ATTR = re.compile(r'#\[path\s*=\s*"([^"]+)"\]')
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


def scan(root, members):
    """(found, unresolved). `found` is {(crate, repo-relative path)} for each path outside the crate's directory that
    its sources name. `unresolved` is a sorted list of "file:line" for each line that joins a name, not a literal,
    directly to the repository root, where helper_args does not know the arguments: the scan cannot tell what that
    line reads."""
    found, unresolved = set(), []
    for name, m in members.items():
        cdir = os.path.join(root, m["dir"])
        reads, base_is_root, rs = set(), False, []
        for d, subdirs, files in os.walk(cdir):
            subdirs[:] = [s for s in subdirs if s != "target"]
            rs += [os.path.join(d, f) for f in files if f.endswith(".rs")]
        with open(os.path.join(cdir, "Cargo.toml"), encoding="utf-8") as fh:
            for line in fh:
                mt = TARGET_PATH.match(line)
                if mt:
                    reads.add(os.path.join(cdir, mt.group(1)))
        texts = {}
        for f in rs:
            with open(f, encoding="utf-8") as fh:
                texts[f] = fh.read().splitlines()
        for f, lines in texts.items():
            for i, line in enumerate(lines):
                for lit in INCLUDE.findall(line):
                    reads.add(os.path.join(os.path.dirname(f), lit))
                # A file-level `#[path = "…"]` is relative to the file's folder. A `…/mod.rs` target loads its
                # submodules from its folder, so the folder is read.
                for lit in PATH_ATTR.findall(line):
                    p = os.path.join(os.path.dirname(f), lit)
                    reads.add(os.path.dirname(p) if os.path.basename(p) == "mod.rs" else p)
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
                                reads.update(paths)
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
                                    reads.add(p)
                                else:
                                    reads.update(joined(texts, f, i, line, mt.end(), p, cdir, root)[0])
                        # `repo().join(name)`: the callers of the enclosing fn give the path from the root.
                        paths, known = joined(texts, f, i, line, hm.end(), root, cdir, root)
                        reads.update(paths)
                        if not known:
                            unresolved.append(f"{scope.rel_posix(f, root)}:{i + 1}")
        for p in reads:
            rel = scope.rel_posix(os.path.normpath(p), root)
            if rel and not rel.startswith("../") and rel != ".." and not scope.under(rel, m["dir"]) \
                    and rel.split("/")[0] != "target":
                found.add((name, rel))
    return found, sorted(set(unresolved))


def outside_reads(root, members):
    """{(crate, repo-relative path)} for each path outside the crate's directory that its sources name."""
    return scan(root, members)[0]


def reach(name, members):
    out, todo = set(), [name]
    while todo:
        n = todo.pop()
        if n not in out:
            out.add(n)
            todo += members[n]["deps"]
    return out


def uncovered(reads, table, tracked, members):
    """A message for each (crate, path) of `reads` with a tracked file under `path` that `table` does not give to the
    crate. A file needs no entry when it selects `all`, or when its owner is the crate or one of its dependencies."""
    missing = []
    for crate, path in sorted(reads):
        ok = reach(crate, members)
        for t in tracked:
            if not scope.under(t, path) or scope.is_all_trigger(t) or scope.owner(t, members) in ok:
                continue
            if any(crate in cs and scope.under(t, e) for e, cs in table):
                continue
            missing.append(f"{crate} reads {path} ({t}); add it to OUTSIDE_READS")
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


class OutsideReads(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.root = repo_root()
        meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=cls.root,
                              check=True, capture_output=True, text=True).stdout
        cls.members = scope.members_from_metadata(json.loads(meta))
        cls.tracked = subprocess.run(["git", "ls-files"], cwd=cls.root, check=True, capture_output=True,
                                     text=True).stdout.splitlines()

    def test_scan_finds_path_attributes_that_leave_the_crate(self):
        reads = outside_reads(self.root, self.members)
        self.assertIn(("zygo-launch", "crates/zygo/tests/common"), reads)
        self.assertIn(("zygo-launch", "crates/zygo/tests/dead_port"), reads)

    def test_table_covers_every_outside_read(self):
        reads = outside_reads(self.root, self.members)
        self.assertTrue(any(p == "docs/premises.md" for _, p in reads), "the scan finds no known read")
        self.assertEqual(uncovered(reads, scope.OUTSIDE_READS, self.tracked, self.members), [])

    def test_scan_resolves_the_fixture_helpers(self):
        reads, unresolved = scan(self.root, self.members)
        # No line joins an unknown name to the repository root.
        self.assertEqual(unresolved, [])
        # `fn fixture(rel)` / `fn fx(rel)` / `fn help_words_changed(rel)` join `rel` to fixtures/: the scan gives the
        # arguments of the calls, not the whole of fixtures/.
        for pair in [("zygo", "fixtures/opencode/help.txt"),
                     ("zygo-launch", "fixtures/claude-code/live/a20-tools.json"),
                     ("zygo-redact", "fixtures/claude-code/q6"), ("zygo-workspace", "fixtures/opencode/help.txt"),
                     ("zygo-hooks", "fixtures/claude-code/live/p-n24-1-exit.json")]:
            self.assertIn(pair, reads)
        self.assertEqual(sorted(c for c, p in reads if p == "fixtures"), [])

    def test_a_fixture_folder_that_a_crate_reads_needs_an_entry_for_that_crate(self):
        reads = outside_reads(self.root, self.members)
        # Without its crate, each `fixtures/...` entry leaves a read that the scan reports.
        for entry, crates in scope.OUTSIDE_READS:
            if not scope.under(entry, "fixtures"):
                continue
            for c in crates:
                table = tuple((e, tuple(x for x in cs if e != entry or x != c)) for e, cs in scope.OUTSIDE_READS)
                missing = uncovered(reads, table, self.tracked, self.members)
                self.assertTrue(any(m.startswith(c + " reads fixtures/") for m in missing), (entry, c))
        # A read of a new folder by a crate that has no entry for it is reported.
        more = reads | {("zygo-redact", "fixtures/opencode/help.txt")}
        f = "fixtures/opencode/help.txt"
        self.assertEqual(uncovered(more, scope.OUTSIDE_READS, self.tracked, self.members),
                         [f"zygo-redact reads {f} ({f}); add it to OUTSIDE_READS"])

    def test_no_entry_names_the_whole_fixtures_folder(self):
        for entry, _ in scope.OUTSIDE_READS:
            self.assertFalse(scope.under("fixtures", entry), entry)

    def sel(self, *files):
        return scope.select(files, self.members, scope.OUTSIDE_READS, scope.conformance_reads(self.root))

    def test_fixture_folder_that_no_crate_reads_selects_the_scan_crate_alone(self):
        # A new top-level folder, a capture folder whose name starts with the name of a read folder, and the two
        # folders that the sources name in comments only.
        for f in ["fixtures/zzz-new/x", "fixtures/opencode-v2/result.json", "fixtures/claude-code-next/a/b.json",
                  "fixtures/new-file.txt", "fixtures/tmux/pw15.txt", "fixtures/mail-sync/sp1.txt"]:
            self.assertEqual(scope.render(self.sel(f)), "-p zygo", f)
        pr = ["fixtures/opencode-v2/result.json", "scripts/premises/run-opencode-v2.sh", "docs/roadmap/x.md"]
        self.assertEqual(scope.render(self.sel(*pr)), "-p zygo")

    def test_fixture_folder_selects_the_crates_that_read_it(self):
        # (a tracked file, the crates that read its folder, crates that do not and that nothing there selects)
        cases = [
            ("fixtures/act-lite/languages.json", {"zygo", "zygo-launch", "zygo-plugins", "zygo-work"},
             {"zygo-core", "zygo-config", "zygo-proxy", "zygo-redact", "zygo-usage"}),
            ("fixtures/act101-marketplace/PIN.toml", {"zygo-plugins"},
             {"zygo-core", "zygo-config", "zygo-proxy", "zygo-redact", "zygo-usage", "zygo-work", "zygo-workspace"}),
            ("fixtures/claude-code/help.txt",
             {"zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-redact", "zygo-workspace"},
             {"zygo-config", "zygo-plugins", "zygo-usage", "zygo-work"}),
            ("fixtures/claude-code/hooks/PreCompact-main.json",
             {"zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-redact", "zygo-work", "zygo-workspace"},
             {"zygo-config", "zygo-plugins", "zygo-usage"}),
            ("fixtures/claude-code/q7/q7-claude.json", {"zygo-launch", "zygo-proxy"}, {"zygo-config"}),
            ("fixtures/claude-code/requests/smoke.json", {"zygo-proxy", "zygo-redact"}, {"zygo-config"}),
            ("fixtures/claude-code/sse/README.md", {"zygo-proxy"}, {"zygo-config"}),
            ("fixtures/codex/help.txt", {"zygo-proxy"},
             {"zygo-core", "zygo-config", "zygo-plugins", "zygo-redact", "zygo-usage", "zygo-work"}),
            ("fixtures/opencode/help.txt", {"zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-workspace"},
             {"zygo-config", "zygo-plugins", "zygo-proxy", "zygo-redact", "zygo-usage", "zygo-work"}),
            ("fixtures/shaping/clean/c/stdout", {"zygo-hooks", "zygo-results"},
             {"zygo-core", "zygo-config", "zygo-proxy", "zygo-redact", "zygo-work", "zygo-workspace"}),
        ]
        folders = set()
        for f, readers, not_selected in cases:
            folders.add(f.split("/")[1])
            got = self.sel(f)
            self.assertLessEqual(readers, got, f)
            self.assertEqual(not_selected & got, set(), f)
        # Each tracked top-level folder of fixtures/ has a case here or in the test of the unread folders.
        tracked = {t.split("/")[1] for t in self.tracked if t.startswith("fixtures/") and t.count("/") > 1}
        # opencode-v2: the OpenCode 2.x premise capture (P5-33); no crate reads it until P5-38.
        self.assertEqual(tracked - folders, {"tmux", "mail-sync", "opencode-v2"})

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
            self.assertIn("zygo-core", self.sel("fixtures/" + i + "/new.json"))

    def test_table_names_existing_paths_and_crates(self):
        for entry, crates in scope.OUTSIDE_READS:
            self.assertTrue(any(scope.under(t, entry) for t in self.tracked), entry)
            for c in crates:
                self.assertIn(c, self.members, entry)


if __name__ == "__main__":
    unittest.main(verbosity=2)
