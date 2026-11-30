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
                missing.append(f"{crate} reads {path} ({t}); add it to OUTSIDE_READS")
                break
        self.assertEqual(missing, [])

    def test_table_names_existing_paths_and_crates(self):
        for entry, crates in scope.OUTSIDE_READS:
            self.assertTrue(any(scope.under(t, entry) for t in self.tracked), entry)
            for c in crates:
                self.assertIn(c, self.members, entry)


if __name__ == "__main__":
    unittest.main(verbosity=2)
