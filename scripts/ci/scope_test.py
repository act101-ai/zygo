#!/usr/bin/env python3
"""Tests for scope.py. Run: python3 scripts/ci/scope_test.py"""

import base64
import contextlib
import hashlib
import io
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
        # tests/forbidden_content.rs (crate zygo-scan) scans every tracked file; "solo" stands in for it here.
        for f in ["README.md", "LICENSE", "scripts/x.sh", ".gitignore", "deny.toml", ".config/nextest.toml",
                  ".github/workflows/other.yml"]:
            self.assertEqual(scope.render(scope.select([f], self.members, TABLE, (), "solo")), "-p solo", f)
        # Added after the closure: a scan crate with dependents does not select them.
        self.assertEqual(scope.render(scope.select(["scripts/x.sh"], self.members, TABLE, (), "core")), "-p core")
        # A file under crates/ outside every member, and a scan crate that is not a member, select nothing.
        self.assertEqual(scope.render(scope.select(["crates/README.md"], self.members, TABLE, (), "solo")), "none")
        self.assertEqual(scope.render(scope.select(["scripts/x.sh"], self.members, TABLE, (), "nope")), "none")

    def test_each_selection_that_is_not_none_holds_the_scan_crate(self):
        # The scan reads every tracked file, so it runs with each selection that runs a test. "solo" is the scan crate.
        def sel(files, alone=()):
            return scope.render(scope.select(files, self.members, TABLE, alone, "solo"))

        self.assertEqual(sel(["crates/core/src/lib.rs"]), "-p app -p core -p mid -p solo -p tool")
        self.assertEqual(sel(["crates/app/src/main.rs"]), "-p app -p solo")
        self.assertEqual(sel(["docs/shared.md"]), "-p app -p mid -p solo")
        self.assertEqual(sel(["docs/only.md"], (("docs/only.md", ("core",)),)), "-p core -p solo")
        # Added after the closure: a scan crate with dependents does not select them.
        self.assertEqual(scope.render(scope.select(["crates/solo/x.rs"], self.members, TABLE, (), "core")),
                         "-p core -p solo")
        # A selection of none stays none; a scan crate that is not a member is not added.
        self.assertEqual(sel(["docs/other.md"]), "none")
        self.assertEqual(sel([]), "none")
        self.assertEqual(scope.render(scope.select(["crates/app/src/main.rs"], self.members, TABLE, (), "nope")),
                         "-p app")
        self.assertEqual(sel(["Cargo.lock"]), "all")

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
            self.assertEqual(scope.conformance_reads(root), (
                ("crates/x", ("zygo-core",)),
                ("crates/y", ("zygo-core",)),
                ("crates/z/src/m.rs", ("zygo-core",)),
            ))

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
        # zygo-scan is in each selection that is not `none`.
        self.assertEqual(run("crates/zygo-hooks/src/token.rs"),
                         ["zygo", "zygo-core", "zygo-hooks", "zygo-launch", "zygo-scan"])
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

        self.assertEqual(run("scripts/install.sh"), "-p zygo-scan")
        self.assertEqual(run(".gitignore"), "-p zygo-scan")
        self.assertEqual(run("docs/x.md"), "none")

    def test_scan_crate_runs_with_each_selection_of_the_real_workspace(self):
        # Before zygo-scan, each of these files selected zygo, the owner of the scan then; the scan must still run.
        script = os.path.join(os.path.dirname(os.path.abspath(__file__)), "scope.py")
        for f in ["crates/zygo-proxy/src/lib.rs", "docs/passthrough.md", "crates/zygo/src/main.rs",
                  "docs/decisions/README.md"]:
            out = subprocess.run([sys.executable, script, "--files", f], cwd=repo_root(), check=True,
                                 capture_output=True, text=True).stdout.split()
            crates = [out[i + 1] for i in range(0, len(out) - 1, 2) if out[i] == "-p"]
            self.assertIn("zygo-scan", crates, f)
            self.assertIn("zygo", crates, f)


# ---- The outside-read table against the real crate sources ----

INCLUDE = re.compile(r'include_(?:str|bytes)!\(\s*"([^"]+)"')
LITERAL = re.compile(r'"((?:[^"\\]|\\.)*)"')
HELPER = re.compile(r'(?<![.\w])(?:\w+::)?(?:repo|root|repo_root|ws_root)\(\)')
TARGET_PATH = re.compile(r'^\s*path\s*=\s*"([^"]+)"')
PATH_ATTR = re.compile(r'#\[path\s*=\s*"([^"]+)"\]')


def repo_root():
    return subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=os.path.dirname(os.path.abspath(__file__)),
                          check=True, capture_output=True, text=True).stdout.strip()


def cut(lit):
    """A path literal up to its first format placeholder, without a trailing slash."""
    return lit.split("{", 1)[0].rstrip("/")


def outside_reads(root, members):
    """{(crate, repo-relative path)} for each path outside the crate's directory that its sources name."""
    found = set()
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
                    for nxt in lines[i:i + 3]:
                        for lit in LITERAL.findall(nxt):
                            if "../" in lit:
                                p = os.path.normpath(os.path.join(cdir, cut(lit[lit.index("../"):])))
                                reads.add(p)
                                base_is_root |= p == os.path.normpath(root)
        if base_is_root:  # a helper returns the repository root; read the literals joined to it
            for lines in texts.values():
                for line in lines:
                    if HELPER.search(line):
                        reads.update(os.path.join(root, cut(lit)) for lit in LITERAL.findall(line) if cut(lit))
        for p in reads:
            rel = scope.rel_posix(os.path.normpath(p), root)
            if rel and not rel.startswith("../") and rel != ".." and not scope.under(rel, m["dir"]) \
                    and rel.split("/")[0] != "target":
                found.add((name, rel))
    return found


def reach(name, members):
    out, todo = set(), [name]
    while todo:
        n = todo.pop()
        if n not in out:
            out.add(n)
            todo += members[n]["deps"]
    return out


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
        missing = []
        for crate, path in sorted(reads):
            files = [t for t in self.tracked if scope.under(t, path)]
            ok = reach(crate, self.members)
            for t in files:
                if scope.is_all_trigger(t) or scope.owner(t, self.members) in ok:
                    continue
                if any(crate in cs and scope.under(t, e) for e, cs in scope.OUTSIDE_READS):
                    continue
                if crate in scope.WHOLE_TREE:  # its input is the whole tree
                    continue
                missing.append(f"{crate} reads {path} ({t}); add it to OUTSIDE_READS")
                break
        self.assertEqual(missing, [])

    def test_table_names_existing_paths_and_crates(self):
        for entry, crates in scope.OUTSIDE_READS:
            self.assertTrue(any(scope.under(t, entry) for t in self.tracked), entry)
            for c in crates:
                self.assertIn(c, self.members, entry)


# ---- The plan mode: unit hashes, the record read and the plan (spec C§11.1) ----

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


class C11(unittest.TestCase):
    def setUp(self):
        self.members = scope.members_from_metadata(C11_FIXTURE)
        self.crates = set(self.members)

    def hashes(self, ids=None, root="t1", members=None, table=TABLE, alone=ALONE, whole=()):
        members = self.members if members is None else members
        inputs = scope.unit_inputs(members, ("rust-toolchain.toml",), ("prog",), table, alone)
        return scope.unit_hashes(members, inputs, fixture_ids() if ids is None else ids, root, whole)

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
        self.assertEqual(scope.plan_lists(plan), (["ubuntu-latest", "macos-latest", "windows-latest"],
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
        for path in (".github/workflows/ci.yml", "scripts/ci"):
            self.assertEqual(self.changed(ids=fixture_ids(**{path: "x"})), self.crates | {"install", "premises"}, path)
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
        # `a` and `b` have the same closure, thus the same inputs and the same hash. A record name holds the unit.
        self.assertEqual(base["a"], base["b"])
        self.assertNotEqual(base["a"], base["c"])
        new = self.hashes(ids=dict(ids, **{"crates/b": "x"}), members=cycle)
        self.assertEqual({u for u in base if base[u] != new[u]}, {"a", "b"})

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
            self.assertEqual(scope.plan_lists(plan), ([], []))
            self.assertEqual(json.dumps(scope.plan_lists(plan)[0]), "[]")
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
            self.assertEqual(scope.plan_lists(plan), (["ubuntu-latest", "windows-latest"], []))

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
        for name in ("install", "premises", "Upper", "under_score", "a/b", "a b", ""):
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

        def run(cmd, cwd):
            calls.append(cmd[:2])
            return scope.run(cmd, cwd)

        hashes = scope.real_hashes(root, members, run)
        # The number of git processes is constant.
        self.assertEqual(calls, [["git", "rev-parse"], ["git", "ls-tree"]])
        self.assertEqual(set(hashes), set(members) | {"install", "premises"})
        self.assertEqual(len(scope.record_names(hashes)), len(members) + 3 + 2)
        self.assertGreater(len(set(hashes.values())), len(members) // 2)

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
            self.assertEqual([line.split("=", 1)[0] for line in lines], ["plan", "test_os", "premises_os"])
            out = {line.split("=", 1)[0]: json.loads(line.split("=", 1)[1]) for line in lines}
            crates = out["plan"]["ubuntu-latest"]["crates"]
            self.assertEqual(len(rows), len(crates) + 3 + 2)
            self.assertIn("zygo-scan", [c["name"] for c in crates])
            self.assertEqual(out["test_os"], ["ubuntu-latest", "macos-latest", "windows-latest"])
            self.assertEqual(out["premises_os"], ["ubuntu-latest", "macos-latest"])
            with open(env["GITHUB_STEP_SUMMARY"], encoding="utf-8") as fh:
                summary = fh.read()
            for row in rows:
                self.assertIn(row, summary)


PREMISES_CITED = re.compile(r"`((?:fixtures|docs|scripts)/[^` ]+)`")


def premises_cited(text):
    """The paths that the table rows of the text cite in backticks, with the pattern of scripts/check-premises.sh.
    That script opens the paths of the evidence cell of each row of a table, and of no other text."""
    rows = [line for line in text.splitlines() if line.startswith("|")]
    return sorted(set(PREMISES_CITED.findall("\n".join(rows))))


if __name__ == "__main__":
    unittest.main(verbosity=2)
