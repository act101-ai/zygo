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
  - zygo-scan (SCAN_CRATE), when a changed file is outside crates/ and outside docs/, and with each selection that has
    one crate or more (tests/forbidden_content.rs scans every tracked file).
A file under docs/ that no table names selects nothing.

Fixtures: no entry names the whole of fixtures/. Each folder fixtures/<folder> has its own OUTSIDE_READS entries, with
the crates that read that folder. So a file in a fixtures folder that no crate reads (a new capture folder, for
example) selects zygo-scan alone, for the scan. A crate that starts to read a fixtures folder needs an entry for it;
scope_test.py fails until the entry is there.

Usage: scope.py plan                (the plan mode; docs/specs/2026-11-29-ci-result-cascade-design.md, C§6.2 to C§6.6)

The plan mode computes one input hash for each unit from git object ids of HEAD, reads the pass records of these
hashes with one `git fetch`, and gives the units that have no record. The units and their systems:
  - one for each workspace member (the package name), on ubuntu only;
  - install, on ubuntu, macos and windows;
  - premises, on ubuntu and macos.
Environment: GH_TOKEN (the token of the read; it can be empty), GITHUB_REPOSITORY (<owner>/<repo>; with none the read
is a failed read), GITHUB_SERVER_URL (default https://github.com), CI_DEFAULT_BRANCH (default main), GITHUB_OUTPUT and
GITHUB_STEP_SUMMARY (files to append to, when set).
Output: a table on stdout and in GITHUB_STEP_SUMMARY (unit, system, hash, `recorded at <commit>` or `run`); one line
`record read request: git fetch, <n> refspecs` on stdout for each fetch; three lines in GITHUB_OUTPUT:
  plan=<JSON>          {"ubuntu-latest": {"system": "ubuntu", "crates": [{"name": ..., "hash": ...}], "install": <hash
                       or null>, "premises": <hash or null>}, "macos-latest": {...}, "windows-latest": {...}}
  test_os=<JSON>       the matrix values with a crate or with install in the plan
  premises_os=<JSON>   the matrix values with premises in the plan
A failed read (three failed tries) gives the plan with each unit for each system and one `::warning::` line.
Exit status: 0 after a good read and after a failed read; 1 when a member has a reserved name or a name outside
^[a-z0-9-]+$.
"""

import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import tomllib

# A change to one of these files, or to a file under one of these folders, can change every crate.
# .github/workflows/ci.yml is here so that a change to the workflow runs the test jobs it changes.
ALL_FILES = ("Cargo.lock", "Cargo.toml", ".github/workflows/ci.yml")
ALL_PREFIXES = ("rust-toolchain", ".cargo/")

# The files (or folders) outside a crate's own directory that the crate reads at build or test time:
# include_str!/include_bytes!, CARGO_MANIFEST_DIR joins, repository-root helpers and Cargo target paths.
# scope_test.py scans the crate sources and fails when a crate reads a path that this table does not cover.
# Known exception: tests/forbidden_content.rs (crate zygo-scan) reads every tracked file with `git ls-files`; it is not
# listed per file, and zygo-scan is in WHOLE_TREE. In the diff mode, select() adds zygo-scan alone (SCAN_CRATE) for a
# changed file outside crates/ and docs/, and to each selection that has one crate or more. Thus the scan runs for each
# change that runs a test. A change that selects no crate (a file under docs/ that no table names, a file under crates/
# outside every member) runs no scan in the diff mode. In the plan mode the scan runs for each new tree.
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
# (fixtures/tmux and fixtures/mail-sync: the sources name them in comments only) selects zygo-scan alone, for the scan.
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
    # crates/zygo/tests/definition_hooks.rs joins `crates` to the repository root and reads the crates that it names.
    # zygo depends on each other member, so their files select zygo as a dependent. zygo-scan is the one member that
    # zygo does not depend on; this line covers its folder.
    ("crates/zygo-scan", ("zygo",)),
    ("scripts/fixtures/capture-shaping.sh", ("zygo-hooks",)),
    ("scripts/pin-builtin-marketplace.sh", ("zygo-plugins",)),
)

# The whole-tree crates: the input of each is the root tree id (C§6.4).
WHOLE_TREE = ("zygo-scan",)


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


SCAN_CRATE = "zygo-scan"


def select(files, members, outside_reads=OUTSIDE_READS, alone_reads=(), scan_crate=SCAN_CRATE):
    """"all", or the set of member names to test (empty for none). A file under an `outside_reads` entry selects its
    crates and their dependents; a file under an `alone_reads` entry selects its crates only, added after the
    dependents closure. A file outside crates/ and docs/ adds `scan_crate` alone, when it is a member. A selection
    that is not empty also gets `scan_crate` alone, when it is a member."""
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
    out = dependents_closure(selected, members) | alone
    if out and scan_crate in members:
        out.add(scan_crate)
    return out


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


# ---- The plan mode (spec C§6.2 to C§6.6) ----

# The operator increases SCHEMA by one to make each record invalid.
SCHEMA = 1
# The record store: `refs` (a record is a git ref) or `artifacts`.
STORE = "refs"

SYSTEMS = ("ubuntu", "macos", "windows")
# The units that are not crates, with their systems. Their names are reserved. A crate unit runs on CRATE_SYSTEMS.
RESERVED = {"install": ("ubuntu", "macos", "windows"), "premises": ("ubuntu", "macos")}
CRATE_SYSTEMS = ("ubuntu",)
UNIT_NAME = re.compile(r"[a-z0-9-]+")

# The inputs of each unit, and the inputs of each crate unit but a whole-tree crate. A root entry whose name starts
# with `rust-toolchain` is a build input too.
MECHANISM_INPUTS = (".github/workflows/ci.yml", "scripts/ci")
BUILD_INPUTS = ("Cargo.toml", "Cargo.lock", ".cargo", ".gitattributes")
INSTALL_INPUTS = ("scripts/install.sh", "scripts/install.ps1", "scripts/test-install.sh", "scripts/test-install.ps1",
                  "crates/zygo/src/cmd/update.rs")
# The paths that the premises job reads. docs/work/<program>/nodes of each program is an input too.
# scope_test.py fails when docs/premises.md cites a path outside this list.
PREMISES_INPUTS = ("scripts/check-premises.sh", "scripts/test-check-premises.sh", "scripts/premises", "fixtures",
                   "docs/premises.md", "docs/specs", "docs/live-checks.md", "docs/conformance.md")
WORK_DIR = "docs/work"

RECORD_PREFIX = "refs/ci/pass/"
SENTINEL = "refs/got/sentinel"


def check_names(members):
    """Stops with an error when a member has a reserved name or a name that cannot be part of a record name."""
    for name in sorted(members):
        if name in RESERVED or not UNIT_NAME.fullmatch(name):
            sys.exit("scope.py: the member name '%s' is reserved or does not match ^[a-z0-9-]+$" % name)


def closure(name, members):
    """`name` and each member that it reaches through its dependencies. A cycle ends."""
    out, todo = set(), [name]
    while todo:
        n = todo.pop()
        if n not in out:
            out.add(n)
            todo += members[n]["deps"]
    return out


def programs(root):
    """The names of the folders in docs/work/ of the work tree."""
    folder = os.path.join(root, WORK_DIR)
    if not os.path.isdir(folder):
        return ()
    return tuple(sorted(n for n in os.listdir(folder) if os.path.isdir(os.path.join(folder, n))))


def unit_inputs(members, toolchain, work_programs, outside_reads, alone_reads):
    """The input paths: {"mechanism", "build", "install", "premises": lists; "own", "alone": {crate: list}}."""
    own = {name: [m["dir"]] + [e for e, crates in outside_reads if name in crates] for name, m in members.items()}
    alone = {name: [e for e, crates in alone_reads if name in crates] for name in members}
    return {
        "mechanism": list(MECHANISM_INPUTS),
        "build": list(BUILD_INPUTS) + list(toolchain),
        "install": list(INSTALL_INPUTS),
        "premises": list(PREMISES_INPUTS) + [WORK_DIR + "/" + p + "/nodes" for p in work_programs],
        "own": own,
        "alone": alone,
    }


def labelled(ids, paths):
    """{path: object id}; a path with no object is `absent`."""
    return {p: ids.get(p, "absent") for p in paths}


def digest(value):
    """SHA-256 of the JSON text of `value`: sorted keys, no optional space, UTF-8."""
    text = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def unit_hashes(members, inputs, ids, root_tree, whole_tree=WHOLE_TREE, schema=SCHEMA):
    """{unit: input hash} for each member, `install` and `premises`. `ids` is {path: object id} of HEAD."""
    mechanism = labelled(ids, inputs["mechanism"])
    hashes = {}
    for name in members:
        if name in whole_tree:
            hashes[name] = digest({"unit": "whole-tree", "schema": schema, "tree": root_tree})
            continue
        # A member in the root folder has the root tree as its directory.
        crates = {n: labelled(dict(ids, **{"": root_tree}), inputs["own"][n]) for n in closure(name, members)}
        propagating = digest({"unit": "crate", "schema": schema, "mechanism": mechanism,
                              "build": labelled(ids, inputs["build"]), "crates": crates})
        hashes[name] = digest({"unit": "test", "propagating": propagating,
                               "alone": labelled(ids, inputs["alone"][name])})
    for unit in RESERVED:
        hashes[unit] = digest({"unit": unit, "schema": schema, "mechanism": mechanism,
                               "inputs": labelled(ids, inputs[unit])})
    return hashes


def real_hashes(root, members, run_cmd=None):
    """The unit hashes of the checked-out HEAD, with two git processes."""
    run_cmd = run_cmd or run
    toolchain = sorted(n for n in os.listdir(root) if n.startswith("rust-toolchain"))
    inputs = unit_inputs(members, toolchain, programs(root), OUTSIDE_READS, conformance_reads(root))
    paths = set(inputs["mechanism"] + inputs["build"] + inputs["install"] + inputs["premises"])
    for group in ("own", "alone"):
        for entries in inputs[group].values():
            paths.update(entries)
    root_tree = run_cmd(["git", "rev-parse", "HEAD^{tree}"], root).strip()
    listed = run_cmd(["git", "ls-tree", "-z", "HEAD", "--"] + sorted(p for p in paths if p), root)
    ids = {}
    for line in listed.split("\0"):
        if line:
            meta, path = line.split("\t", 1)
            ids[path] = meta.split()[2]
    return unit_hashes(members, inputs, ids, root_tree)


def record_names(hashes):
    """The (system, unit, hash) of each (unit, system) pair, sorted. A record name is
    refs/ci/pass/<system>/<unit>/<hash>/r."""
    return sorted((system, unit, h) for unit, h in hashes.items() for system in RESERVED.get(unit, CRATE_SYSTEMS))


def fetch_args(remote, names, branch):
    """The one fetch of the record read: one pattern refspec for each name, and the sentinel refspec."""
    specs = ["%s%s/%s/%s/*:refs/got/%d/*" % (RECORD_PREFIX, s, u, h, n) for n, (s, u, h) in enumerate(names)]
    return ["fetch", "--depth=1", "--filter=tree:0", "--no-tags", remote] + specs + ["refs/heads/%s:%s" % (branch, SENTINEL)]


def git_call(args, cwd, env):
    return subprocess.run(["git"] + list(args), cwd=cwd, env=env, capture_output=True, text=True)


def read_records(remote, names, branch, secret="", tries=3, wait=5, git=git_call, sleep=time.sleep):
    """{name: evidence commit} for each name that has a record, or None after a failed read.

    A good read is: the fetch has exit status 0, and the sentinel ref exists. Each other result is a failed try (a
    fetch with no ref that matches has exit status 1 and no message). The token goes to git as a header in the
    environment. It is in no argument and no URL, and it is not printed."""
    if not remote:
        print("scope: no repository is given (GITHUB_REPOSITORY), so no record is read", flush=True)
        return None
    env = dict(os.environ, GIT_TERMINAL_PROMPT="0")
    env.pop("GH_TOKEN", None)
    hidden = []
    if secret:
        basic = base64.b64encode(("x-access-token:" + secret).encode()).decode()
        hidden = [secret, basic]
        env["GIT_CONFIG_COUNT"] = "1"
        env["GIT_CONFIG_KEY_0"] = "http.extraheader"
        env["GIT_CONFIG_VALUE_0"] = "AUTHORIZATION: basic " + basic
    args = fetch_args(remote, names, branch)
    for n in range(tries):
        if n:
            sleep(wait)
        work = tempfile.mkdtemp()
        try:
            git(["init", "--quiet", "--bare", "."], work, env)
            print("record read request: git fetch, %d refspecs" % (len(names) + 1), flush=True)
            result = git(args, work, env)
            refs = {}
            if result.returncode == 0:
                listed = git(["for-each-ref", "--format=%(refname) %(objectname)", "refs/got"], work, env)
                refs = dict(line.split(" ", 1) for line in listed.stdout.splitlines())
            if SENTINEL in refs:
                return {name: refs["refs/got/%d/r" % i] for i, name in enumerate(names) if "refs/got/%d/r" % i in refs}
            text = result.stderr.strip()
            for word in hidden:
                text = text.replace(word, "***")
            if text:
                print(text)
            print("scope: record read try %d failed: exit status %d of the fetch%s" % (
                n + 1, result.returncode, "" if result.returncode else ", no sentinel ref"), flush=True)
        finally:
            shutil.rmtree(work, ignore_errors=True)
    return None


def make_plan(names, records):
    """The plan: for each matrix value, the units with no record. `records` None (a failed read) gives each unit."""
    plan = {s + "-latest": {"system": s, "crates": [], "install": None, "premises": None} for s in SYSTEMS}
    for name in names:
        system, unit, h = name
        if records is not None and name in records:
            continue
        if unit in RESERVED:
            plan[system + "-latest"][unit] = h
        else:
            plan[system + "-latest"]["crates"].append({"name": unit, "hash": h})
    for leg in plan.values():
        leg["crates"].sort(key=lambda c: c["name"])
    return plan


def plan_from_read(names, records):
    """The plan, with the warning annotation after a failed read."""
    if records is None:
        print("::warning::scope: the record read failed; the plan holds each unit for each system", flush=True)
    return make_plan(names, records)


def plan_lists(plan):
    """(test_os, premises_os): the matrix values with a crate or with install, and those with premises."""
    return ([v for v, leg in plan.items() if leg["crates"] or leg["install"]],
            [v for v, leg in plan.items() if leg["premises"]])


def table(names, records):
    rows = ["| unit | system | hash | state |", "|---|---|---|---|"]
    for name in sorted(names, key=lambda n: (n[1], SYSTEMS.index(n[0]))):
        system, unit, h = name
        state = "recorded at " + records[name] if records is not None and name in records else "run"
        rows.append("| %s | %s | %s | %s |" % (unit, system, h, state))
    return "\n".join(rows) + "\n"


def append(path, text):
    if path:
        with open(path, "a", encoding="utf-8", newline="\n") as fh:
            fh.write(text)


def plan_main():
    root = run(["git", "rev-parse", "--show-toplevel"], os.getcwd()).strip()
    members = members_from_metadata(json.loads(run(["cargo", "metadata", "--format-version", "1", "--no-deps"], root)))
    check_names(members)
    names = record_names(real_hashes(root, members))
    repo = os.environ.get("GITHUB_REPOSITORY", "")
    remote = os.environ.get("GITHUB_SERVER_URL", "https://github.com").rstrip("/") + "/" + repo if repo else ""
    records = read_records(remote, names, os.environ.get("CI_DEFAULT_BRANCH") or "main", os.environ.get("GH_TOKEN", ""))
    plan = plan_from_read(names, records)
    test_os, premises_os = plan_lists(plan)
    text = table(names, records)
    print(text, end="", flush=True)
    append(os.environ.get("GITHUB_STEP_SUMMARY"), text)
    append(os.environ.get("GITHUB_OUTPUT"), "".join("%s=%s\n" % (key, json.dumps(value, separators=(",", ":"))) for key, value in (
        ("plan", plan), ("test_os", test_os), ("premises_os", premises_os))))


def main(argv):
    if argv[:1] == ["plan"]:
        return plan_main()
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
