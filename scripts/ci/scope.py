#!/usr/bin/env python3
"""Plans the units that CI runs for the checked-out tree.

Usage: scope.py plan                (docs/specs/2026-11-29-ci-result-cascade-design.md, C§6.2 to C§6.6)

The script computes one input hash for each unit from git object ids of HEAD, reads the pass records of these
hashes with one `git fetch`, and gives the units that have no record. The units and their systems:
  - one for each workspace member (the package name), on ubuntu only;
  - install, on ubuntu, macos and windows;
  - premises, on ubuntu and macos;
  - one for each first-party plugin `plugins/<name>/` (a folder with zygo/plugin.toml), `plugin-<name>`, on ubuntu
    only (plugin host design PH§6.10). Its inputs are the mechanism inputs, the toolchain file, the plugin workspace
    (PLUGIN_INPUTS) and its own folder. The plan holds it in the list of crates; the test job builds it with
    scripts/build-plugins.sh and runs its tests.
The inputs of a crate unit are of two classes.
  - Propagating inputs: the mechanism inputs, the build inputs, and for the crate and each member that it needs, the
    top-level entries of the manifest directory but `tests`, `benches` and `examples` (TEST_FOLDERS), and each
    OUTSIDE_READS path that names the member. A change of one of them changes the hash of the crate and of each
    crate that depends on it.
  - Alone inputs: the whole manifest directory of the crate itself (thus its `tests`, `benches` and `examples`), each
    ALONE_READS path that names the crate, and for zygo-core the paths that its conformance test reads
    (conformance_reads). They do not go into the hash of the dependents. The reason: a dependent links the library
    of the crate and never its tests, so a file that only the tests of a crate read cannot change the test result
    of a dependent.
The input of a whole-tree crate (WHOLE_TREE: zygo-scan) is the root tree.
Environment: GH_TOKEN (the token of the read; it can be empty), GITHUB_REPOSITORY (<owner>/<repo>; with none the read
is a failed read), GITHUB_SERVER_URL (default https://github.com), CI_DEFAULT_BRANCH (default main), GITHUB_OUTPUT and
GITHUB_STEP_SUMMARY (files to append to, when set).
Output: a table on stdout and in GITHUB_STEP_SUMMARY (unit, system, hash, `recorded at <commit>`, `recorded at
<commit> (legacy hash)` for a record of the old input set (LEGACY_COMMIT), or `run`); one line
`record read request: git fetch, <n> refspecs` on stdout for each fetch; seven lines in GITHUB_OUTPUT:
  plan=<JSON>          {"ubuntu-latest": {"system": "ubuntu", "crates": [{"name": ..., "hash": ...}], "install": <hash
                       or null>, "premises": <hash or null>}, "macos-latest": {...}, "windows-latest": {...}}
  test_os=<JSON>       the matrix values with a crate in the plan: ["ubuntu-latest"] or []
  check_os=<JSON>      the matrix values of the `check` job: all three systems when the crate zygo is in the plan, else []
  install_os=<JSON>    the matrix values with install in the plan
  premises_os=<JSON>   the matrix values with premises in the plan
  default_set=<JSON>   DEFAULT_SET_CRATES: the crates whose tests need the plugins that scripts/build-plugins.sh builds
A failed read (three failed tries) gives the plan with each unit for each system and one `::warning::` line.
Exit status: 0 after a good read and after a failed read; 1 when a member has a reserved name, a name that starts
with `plugin-` or a name outside ^[a-z0-9-]+$, and for each argument list but `plan`.
"""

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

# The top-level folders of a crate folder that are no input of the dependents of the crate (unit_hashes). The rule
# of cargo: a crate that needs crate A builds the library of A, and not the test, bench and example targets that
# cargo finds in these folders. Each other top-level entry (`src`, `Cargo.toml`, `build.rs`, a data folder) is an
# input of the dependents.
# The rule has exceptions, because a file in these folders can be part of the crate outside its tests. In this tree
# there are three, and each is an OUTSIDE_READS entry, so it stays an input of the dependents:
# crates/zygo-launch/tests/stub_agent and .../stub_hook (the sources of two `[[bin]]` targets; the tests of zygo
# build and run stub-agent) and crates/zygo/tests/dead_port (`#[path]` in crates/zygo/src). scope_test.py has the
# guards that find such a file; the comment above OUTSIDE_READS says what they catch and what they cannot.
TEST_FOLDERS = ("tests", "benches", "examples")

# The files (or folders) that a crate reads at build or test time and that are not in the propagating part of its own
# directory: include_str!/include_bytes!, `#[path]`, CARGO_MANIFEST_DIR joins, repository-root helpers and Cargo
# target paths. There are two tables.
#   OUTSIDE_READS: the propagating reads. Each entry is an input of the crates that it names and of their dependents
#     (unit_inputs). A (path, crate) pair is here when a file of the crate outside its TEST_FOLDERS reads the path:
#     a file in `src/` (also inside `#[cfg(test)]`), `build.rs` or `Cargo.toml`.
#   ALONE_READS (below): the test-only reads. Each entry is an input of the crates that it names and not of their
#     dependents. A (path, crate) pair is there when each read of the path by the crate is in a file in the crate's
#     `tests/`, `benches/` or `examples/`.
# One path can be in the two tables with different crates. When you are not sure, put the pair in OUTSIDE_READS:
# that gives more tests, never fewer.
# scope_test.py has the guards of the two tables. They read text and do not follow the code.
# The scan (test_table_covers_every_outside_read) finds these read forms, with the file that holds each: `include!`,
# `include_str!`, `include_bytes!` with a literal path; `#[path = "…"]` and `#[cfg_attr(…, path = "…")]`; a literal
# with `../` on a CARGO_MANIFEST_DIR line or on one of the next two lines; a literal joined to a root helper (`repo`,
# `root`, `repo_root`, `ws_root`, `workspace_root`); a `path = "…"` line and the build script in Cargo.toml. It
# fails when:
#   - a crate reads a path that no table covers for it;
#   - a file outside the TEST_FOLDERS of a crate reads a path that only ALONE_READS covers;
#   - a crate reads a file in the TEST_FOLDERS of another crate, and no table names the path for the reading crate;
#   - a file outside the TEST_FOLDERS of a crate (its `src/`, or `Cargo.toml` as the path of `[lib]`, a `[[bin]]` or
#     the build script) reads a file in the crate's own TEST_FOLDERS, and OUTSIDE_READS does not name the path for
#     the crate. Such a file is part of the crate also when a dependent builds it.
# The coarse guards cover the forms that the scan does not read. They fail on:
#   - a string literal, in each text file of a crate, with a path word that names an existing test folder (from the
#     folder of the file, the crate folder, the folder above it or the repository root, or through the folder name
#     of a member on the same line), when no table gives the named path to the crate: a test folder of its own or of
#     another crate for a file outside the TEST_FOLDERS (OUTSIDE_READS only), a test folder of another crate for a
#     file in them;
#   - a tracked symbolic link in a crate folder;
#   - a cargo call that names a package or a target: a literal `--example`, `--bin`, `--test`, `--bench`, `--package`
#     or `--manifest-path`, `"-p", "<member>"`, or such a command in one literal.
# A literal, a link or a cargo call that a person has judged is in a list in scope_test.py, with the reason.
# What no guard catches:
#   - a path that the code builds at run time with no literal that names the test folder: a folder name from a
#     variable, an environment variable or a directory listing, or a walk of a whole crate folder from a base that
#     the scan does not know;
#   - a test-folder name and the member name in literals on different lines, joined to an unknown base;
#   - a cargo call whose package or target is a variable, or that a script outside the crate folders makes;
#   - a read by a tool that the test runs (a script, a binary), and a literal in a file that is not UTF-8 text;
#   - a test folder that has no tracked file.
# For these the tables are the only record: a person must add the entry. A missing propagating entry gives fewer
# tests. An entry that is not necessary gives more tests.
# Known exception: tests/forbidden_content.rs (crate zygo-scan) reads every tracked file with `git ls-files`; it is not
# listed per file, and zygo-scan is in WHOLE_TREE. Thus the scan runs for each new tree.
# zygo-core's conformance tests (tests/conformance.rs, conformance_tree) read docs/conformance/, docs/conformance.md,
# docs/conformance.json and the docs/premises.md and docs/live-checks.md headers; these are listed in ALONE_READS.
# The `crates/<crate>/...` paths that their evidence cites (the whole crates/<crate>/ folder for a cited test there),
# the `fixtures/...` files that it cites and the folder fixtures/<client> of each client are read from
# docs/conformance/*.toml at run time (conformance_reads), so that list does not go stale; they are inputs of
# zygo-core alone, not of its dependents.
# Fixtures: there is no entry for `fixtures` itself. An entry is `fixtures/<folder>` or a path below it, and lists
# the crates that read a file there. Several crates read fixtures through a helper that joins a relative path to
# `fixtures/` (`fn fixture(rel: &str)`); the folders that they read are the first arguments of the calls of that
# helper, and scope_test.py resolves those calls. An entry for `fixtures` would change the hash of its crates for a
# capture that no crate reads. A folder without an entry
# (fixtures/mail-sync: the sources name it in comments only; fixtures/plugin-host: the plugin host premise records,
# which only scripts/premises and scripts/check-premises.sh read) is an input of the scan and of `premises` only.
# fixtures/zygo-marketplace (the record of premise MK-P1 and its asset) is an alone input of zygo-config (MK-6).
# fixtures/tmux has an entry for zygo-launch (a literal of tests/premise.rs names it; see the entry), and one file of
# it has an entry of its own, fixtures/tmux/pw18.txt: a test of zygo-workspace (tests/slice_premise.rs) reads that
# file and no other file of the folder.
# Add a crate to `fixtures/<folder>` when it starts to read that folder (in ALONE_READS when only its tests read it);
# do not add an entry for `fixtures`.
OUTSIDE_READS = (
    # src/cmd/doctor.rs (zygo), src/launcher.rs (zygo-launch) and src/guards.rs (zygo-work): include_str! of
    # languages.json.
    ("fixtures/act-lite", ("zygo", "zygo-launch", "zygo-work")),
    # src/cmd/loadout.rs (zygo): `help_words_changed("claude-code/help.txt")`. src/prompt.rs (zygo-hooks):
    # hooks/UserPromptSubmit-main.json.
    ("fixtures/claude-code", ("zygo", "zygo-hooks")),
    # src/cmd/loadout.rs (zygo): `help_words_changed("opencode/help/opencode.txt")`.
    # src/client/opencode/mod.rs (zygo-launch, a `#[cfg(test)]` unit test): result.json (PV7 paths). Its tests also
    # read result.json and the evidence files that the record names in v-premises/ (tests/premise.rs); the paths come
    # from the record at run time, so the entry is the folder.
    ("fixtures/opencode", ("zygo", "zygo-launch")),
    # Files in a `tests/` folder that are part of the crate outside its tests:
    # crates/zygo-launch/Cargo.toml gives `tests/stub_agent/stub.rs` and `tests/stub_hook/stub.rs` as the paths of
    # the `[[bin]]` targets stub-agent and stub-hook. The tests of zygo build stub-agent (`cargo build -p zygo-launch
    # --bin stub-agent`, crates/zygo/tests/common/mod.rs) and run it. crates/zygo/Cargo.toml builds the same source as
    # its own `[[bin]]` zygo-stub-agent (feature stub-agent), so zygo reads it outside its tests too.
    ("crates/zygo-launch/tests/stub_agent", ("zygo", "zygo-launch")),
    ("crates/zygo-launch/tests/stub_hook", ("zygo-launch",)),
    # `#[path = "../../tests/dead_port/mod.rs"]` in crates/zygo/src/cmd/compact.rs and up.rs (unit tests in `src/`).
    ("crates/zygo/tests/dead_port", ("zygo",)),
    # src/host.rs (zygo-plugin-host, a `#[cfg(test)]` unit test of the pool size): include_str! of spin_tool.wat.
    ("crates/zygo-plugin-host/tests/fixtures/spin_tool.wat", ("zygo-plugin-host",)),
    # src/testing.rs (zygo-plugins, feature test-support): the default set of first-party plugins, built from plugins/
    # into target/plugins (PH-16). The crates that depend on zygo-plugins get it too.
    ("plugins", ("zygo-plugins",)),
    # src/shape/filter.rs (zygo-results): `#[path]` of the note text and patterns that the plugin zygo-shaping writes
    # (G9, D9). The dependents of zygo-results get the file too.
    ("plugins/zygo-shaping/src/note.rs", ("zygo-results",)),
    # src/embedded.rs (zygo-plugins): include_str! of docs/sizing.md for the built-in dumpling work-size definition.
    ("docs/sizing.md", ("zygo-plugins",)),
)

# The alone inputs that are fixed: a path that only files in the `tests/`, `benches/` or `examples/` folder of a crate
# read, and that is thus no input of the dependents of the crate (see the rule above OUTSIDE_READS).
# conformance_reads() gives more alone inputs of zygo-core at run time. The whole manifest directory of each crate
# is an alone input of that crate too (unit_inputs); it is not listed here.
ALONE_READS = (
    (".gitattributes", ("zygo-hooks",)),
    # MK-6: crates/zygo-config/tests/release_pin.rs reads the record MK-P1.json and the asset marketplace-pin.toml.
    ("fixtures/zygo-marketplace", ("zygo-config",)),
    # crates/zygo-core/tests/client_boundary.rs reads each crates/*/src/**/*.rs file, so the whole of crates/ is an
    # input of zygo-core: a change in each crate runs the tests of zygo-core, and not the tests of its dependents.
    # crates/zygo-workspace/tests/mux.rs (`mux_one_construction_site`, FM§13 item 29) reads each file under the
    # folders of zygo-workspace and of the crates that depend on it (zygo-mcp, zygo-hooks, zygo-launch, zygo) for the
    # construction text of the tmux type: a crate that does not depend on it cannot name the type. These four folders
    # are inputs of zygo-workspace; scope_test.py checks that the list of mux.rs and this list agree.
    ("crates", ("zygo-core",)),
    ("crates/zygo-mcp", ("zygo-workspace",)),
    ("crates/zygo-hooks", ("zygo-workspace",)),
    ("crates/zygo-launch", ("zygo-workspace",)),
    ("crates/zygo", ("zygo-workspace",)),
    # crates/zygo/tests/definition_hooks.rs joins `crates` to the repository root and reads `Cargo.toml` and `src/`
    # of the crates that it names (scope_test.py checks these lines). zygo depends on each other member but
    # zygo-scan, so these are propagating inputs of zygo already; this line covers the folder of zygo-scan.
    ("crates/zygo-scan", ("zygo",)),
    # `#[path = "../../zygo/tests/common/mod.rs"]` (stub_member.rs) and `…/dead_port/mod.rs` (serve_client.rs).
    ("crates/zygo/tests/common", ("zygo-launch",)),
    ("crates/zygo/tests/dead_port", ("zygo-launch",)),
    # crates/zygo/tests/legacy_upgrade.rs reads the 0.6.6 upgrade fixtures that crates/zygo-plugins/tests/migrate.rs owns.
    ("crates/zygo-plugins/tests/fixtures/upgrade-0.6.6", ("zygo",)),
    ("docs/conformance", ("zygo-core",)),
    ("docs/conformance.json", ("zygo-core",)),
    ("docs/conformance.md", ("zygo-core",)),
    ("docs/decisions/README.md", ("zygo-work",)),
    ("docs/live-checks.md", ("zygo-core", "zygo-workspace")),
    ("docs/passthrough.md", ("zygo-proxy",)),
    ("docs/premises.md", ("zygo-config", "zygo-core", "zygo-hooks", "zygo-proxy", "zygo-workspace")),
    ("docs/specs/2026-11-18-zygo-design.md", ("zygo-config",)),
    ("README.md", ("zygo-proxy",)),
    ("fixtures/agy", ("zygo-launch",)),
    ("fixtures/agy/gateway", ("zygo-proxy",)),
    # crates/zygo/tests/auto_tmux.rs checks the agy subcommand list against this file.
    ("fixtures/agy/help.txt", ("zygo",)),
    ("fixtures/claude-code", ("zygo-launch", "zygo-redact", "zygo-workspace")),
    ("fixtures/claude-code/hooks", ("zygo-work",)),
    ("fixtures/claude-code/q7", ("zygo-proxy",)),
    ("fixtures/claude-code/requests", ("zygo-proxy",)),
    ("fixtures/claude-code/sse", ("zygo-proxy",)),
    ("fixtures/codex", ("zygo-proxy",)),
    # The records of the codex login premises: result.json (tests/auth_cli.rs of zygo, tests/builtin.rs of zygo-config,
    # tests/codex_premise.rs and tests/support/codex.rs of zygo-proxy) and live.json (tests/codex_premise.rs).
    ("fixtures/codex-login", ("zygo", "zygo-config", "zygo-proxy")),
    ("fixtures/opencode", ("zygo-core", "zygo-hooks", "zygo-workspace")),
    # The shaping tests of zygo-results (tests/shape_*.rs) read the cases; the runner tests that read them moved to
    # plugins/zygo-shaping (PH-20), whose unit reads plugins/ only, so a case change does not run them.
    ("fixtures/shaping", ("zygo-hooks", "zygo-results")),
    # crates/zygo-launch/tests/premise.rs calls `fx(f)` with a value (line 127), so the scan takes each literal of the
    # file that names a path under fixtures/; the literal "tmux" (OC-11, the mark check of step f, line 999) names
    # fixtures/tmux. The test reads no file of the folder.
    ("fixtures/tmux", ("zygo-launch",)),
    ("fixtures/tmux/pw18.txt", ("zygo-workspace",)),
    ("scripts/fixtures/capture-shaping.sh", ("zygo-hooks",)),
    # crates/zygo-launch/tests/handoff_live.rs runs the isolated handoff proof.
    ("scripts/premises/handoff_live.py", ("zygo-launch",)),
    # MK-1 (D15, D16): the marketplace source (the README and the head of the manifest)
    # and the two scripts that write the tree and the copy; the tests of zygo-plugins read them. MK-5: the publish script
    # calls the pin tool example of zygo-plugins.
    ("marketplace", ("zygo-plugins",)),
    ("scripts/build-marketplace.sh", ("zygo-plugins",)),
    ("scripts/publish-marketplace.sh", ("zygo-plugins",)),
    # The default set of first-party plugins (PH-16): the tests of DEFAULT_SET_CRATES install the plugins that
    # scripts/build-plugins.sh builds from plugins/ into target/plugins (zygo_plugins::testing, feature
    # test-support), so the source and the build script are inputs of these crates. zygo gets plugins/ through its
    # dependency on zygo-plugins (OUTSIDE_READS), and so does zygo-mcp (a dependency since PH-22: the git builder of the
    # plugin calls); the line below keeps zygo-mcp for its tests. The HUD tests of
    # zygo-hooks render with the built plugin zygo-hud (`statusline::plugins::test_default_set`, feature test-hooks,
    # PH-18); crates/zygo-core/tests/moved_modules.rs reads plugins/zygo-hud/zygo/plugin.toml and
    # plugins/zygo-shaping/zygo/plugin.toml. The shaping tests of zygo-results and zygo-hooks build the filters of
    # zygo-shaping from plugins/zygo-shaping/src (tests/common/, PH-20); the shaping tests of zygo-hooks also run the
    # built plugin (`trim::test_default_set`). The guard tests of zygo-work run the built plugin zygo-work (the
    # session's plugins.json names target/plugins/zygo-work, PH-24). The tests of zygo-launch compile
    # crates/zygo/tests/common (tests/stub_member.rs), which installs the default set; zygo-launch gets plugins/
    # through its dependency on zygo-plugins. The rights tests of zygo-plugin-host load the built zygo-compact,
    # zygo-hud and zygo-shaping (`the_plugins_built_on_1_0_0_load_unchanged`, D41).
    ("plugins", ("zygo-core", "zygo-hooks", "zygo-mcp", "zygo-plugin-host", "zygo-results", "zygo-work")),
    ("scripts/build-plugins.sh", ("zygo", "zygo-hooks", "zygo-launch", "zygo-mcp", "zygo-plugin-host", "zygo-work")),
)

# The crates whose tests need the built default set (ALONE_READS `plugins`): the test job runs
# `sh scripts/build-plugins.sh` before the first of them.
DEFAULT_SET_CRATES = ("zygo", "zygo-hooks", "zygo-launch", "zygo-mcp", "zygo-plugin-host", "zygo-work")

# The test job runs the planned crates in at most MAX_TEST_SHARDS parallel jobs (D5 of phase 8; cascade design §6.6).
# TEST_WEIGHTS: seconds of one `cargo test -p <crate>` on a runner with a warm Rust cache, the greater of the
# values in the logs of CI runs 47982385682 (all crates, one zygo-core change) and 47984966691 (PR #408). A crate or
# plugin that the table does not name gets DEFAULT_TEST_WEIGHT. PLUGIN_BUILD_SECONDS: `sh scripts/build-plugins.sh`
# for the default set (the build lines of run 47984966691), paid once by each shard that holds a DEFAULT_SET_CRATES crate.
MAX_TEST_SHARDS = 4
DEFAULT_TEST_WEIGHT = 30
PLUGIN_BUILD_SECONDS = 65
TEST_WEIGHTS = {
    "zygo": 340,
    "zygo-launch": 215,
    "zygo-plugin-host": 125,
    "zygo-workspace": 135,
    "zygo-proxy": 75,
    "zygo-hooks": 60,
    "zygo-results": 55,
    "zygo-config": 45,
    "zygo-scan": 40,
    "zygo-plugins": 35,
    "zygo-core": 35,
    "zygo-work": 30,
    "zygo-mcp": 25,
    "zygo-test-edits": 10,
    "zygo-usage": 10,
    "zygo-redact": 5,
    "plugin-zygo-compact": 25,
    "plugin-zygo-hud": 25,
    "plugin-zygo-mail": 25,
    "plugin-zygo-shaping": 25,
    "plugin-zygo-work": 25,
    "plugin-zygo-workspace": 25,
}

# The first-party plugins (plugin host design PH§6.10): each folder of PLUGINS_DIR with zygo/plugin.toml is a unit
# PLUGIN_PREFIX + <folder name> on PLUGIN_SYSTEMS. PLUGIN_INPUTS are inputs of each plugin unit: the plugin workspace,
# the guest bindings, the host interface they are generated from, and the build script.
PLUGINS_DIR = "plugins"
PLUGIN_PREFIX = "plugin-"
PLUGIN_INPUTS = ("plugins/Cargo.toml", "plugins/Cargo.lock", "plugins/zygo-plugin-api", "crates/zygo-plugin-host/wit",
                 "scripts/build-plugins.sh")
# Inputs of one plugin unit outside plugins/: (entry, plugin folder names). The tests of zygo-shaping read the
# shaping cases (tests/shape_runner_*.rs, the include_str! of three go test captures in src/lib.rs; PH-20).
PLUGIN_READS = (
    ("fixtures/shaping", ("zygo-shaping",)),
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
    unit_inputs() takes these as the alone inputs: they are inputs of zygo-core alone, not of its dependents, because
    only zygo-core's conformance test reads them.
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


def run(cmd, cwd, text=None):
    """The stdout of the command. `text`, when given, is its stdin."""
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True, input=text).stdout


# ---- Unit hashes, the record read and the plan (spec C§6.2 to C§6.6) ----

# The operator increases SCHEMA by one to make each record invalid.
SCHEMA = 2
# The record store: `refs` (a record is a git ref) or `artifacts`.
STORE = "refs"

SYSTEMS = ("ubuntu", "macos", "windows")
# The units that are not crates, with their systems. Their names are reserved. A crate unit runs on CRATE_SYSTEMS.
RESERVED = {"install": ("ubuntu", "macos", "windows"), "premises": ("ubuntu", "macos")}
CRATE_SYSTEMS = ("ubuntu",)
UNIT_NAME = re.compile(r"[a-z0-9-]+")
OBJECT_ID = re.compile(r"[0-9a-f]{40,64}")

# The inputs of each unit, and the inputs of each crate unit but a whole-tree crate. A root entry whose name starts
# with `rust-toolchain` is a build input too.
# The mechanism input is the workflow that runs the legs: only it can change the result of a leg. The files in
# scripts/ci (this script, the tests of the scripts) are no input of a unit (C-G3): they cannot change the result of
# a leg, and the scope-test job runs their tests on each run. A change to the form of the hash increases SCHEMA.
MECHANISM_INPUTS = (".github/workflows/ci.yml",)

# Transition from the old input set, in which scripts/ci was a mechanism input too. The new input set changes each
# hash, so no record of an earlier run matches it. For a unit with no record of its hash, plan_main reads one more
# hash: the hash of the old input set (legacy_hashes), with the object id of scripts/ci at LEGACY_COMMIT (main after
# pull request #392; the records of its tree are from the run of #392 and the push run of main). This is correct only
# when ci.yml is the same object as at LEGACY_COMMIT; with a different ci.yml there is no legacy hash.
# Remove the LEGACY_* constants, legacy_hashes, legacy_names and with_legacy when ci-prune.yml has deleted the records
# of LEGACY_COMMIT: 14 days after its commit date, 2026-12-17.
LEGACY_COMMIT = "1b9815da9091b06998fdb85c10492d13dfc18314"
LEGACY_MECHANISM_INPUTS = (".github/workflows/ci.yml", "scripts/ci")
# git rev-parse LEGACY_COMMIT:.github/workflows/ci.yml and LEGACY_COMMIT:scripts/ci
LEGACY_CI_ID = "8c39632eed6f878c4311aff9b554012482ec4f1b"
LEGACY_SCRIPTS_CI_ID = "b8f2a412f5b749afebd32801ccec3f59a69eda70"
BUILD_INPUTS = ("Cargo.toml", "Cargo.lock", ".cargo", ".gitattributes")
INSTALL_INPUTS = ("scripts/install.sh", "scripts/install.ps1", "scripts/test-install.sh", "scripts/test-install.ps1",
                  "crates/zygo/src/cmd/update.rs")
# The paths that the premises job reads. docs/work/<program>/nodes of each program is an input too.
# scripts/build-marketplace.sh: premise MK-P3 in docs/premises.md cites it as evidence (the tree it builds).
# scope_test.py fails when docs/premises.md cites a path outside this list.
PREMISES_INPUTS = ("scripts/check-premises.sh", "scripts/test-check-premises.sh", "scripts/premises", "fixtures",
                   "docs/premises.md", "docs/live-checks.md", "docs/conformance.md", "scripts/build-marketplace.sh",
                   # The spec files that the premise scripts name. No script reads docs/specs/ as a whole.
                   # scope_test.py fails when a premise script names a spec file that is not here.
                   "docs/specs/2026-11-18-zygo-design.md", "docs/specs/2026-11-20-workspaces-design.md",
                   "docs/specs/2026-11-21-statusline-hud-design.md", "docs/specs/2026-11-24-mail-sync-design.md",
                   "docs/specs/2026-11-24-session-text-design.md", "docs/specs/2026-11-25-client-model-design.md")
WORK_DIR = "docs/work"


def is_global_input(path):
    """True when `path` is a mechanism input or a build input, or is inside one: an input of each crate unit."""
    return path.split("/", 1)[0].startswith("rust-toolchain") or any(
        under(path, e) for e in MECHANISM_INPUTS + BUILD_INPUTS)

RECORD_PREFIX = "refs/ci/pass/"
SENTINEL = "refs/got/sentinel"


def check_names(members):
    """Stops with an error when a member has a reserved name, the name of a plugin unit or a name that cannot be part
    of a record name."""
    for name in sorted(members):
        if name in RESERVED or name.startswith(PLUGIN_PREFIX) or not UNIT_NAME.fullmatch(name):
            sys.exit("scope.py: the member name '%s' is reserved or does not match ^[a-z0-9-]+$" % name)


def plugins_of(root):
    """The folder names of the first-party plugins of the work tree at `root`: each folder of PLUGINS_DIR with
    zygo/plugin.toml whose name can be part of a unit name, sorted."""
    folder = os.path.join(root, PLUGINS_DIR)
    if not os.path.isdir(folder):
        return ()
    return tuple(sorted(n for n in os.listdir(folder)
                        if UNIT_NAME.fullmatch(n) and os.path.isfile(os.path.join(folder, n, "zygo", "plugin.toml"))))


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


def unit_inputs(members, toolchain, work_programs, outside_reads, alone_reads, plugins=()):
    """The input paths: {"mechanism", "build", "install", "premises": lists; "own", "alone": {crate: list};
    "plugins": {plugin folder name: list}}.

    "own" holds the propagating paths of a crate: its manifest directory (unit_hashes takes the top-level entries
    but TEST_FOLDERS from it) and its `outside_reads` paths. "alone" holds the paths that are inputs of the crate
    only: its whole manifest directory and its `alone_reads` paths. A member in the root folder has no alone
    directory: its whole directory is the root tree, which propagates."""
    own = {name: [m["dir"]] + [e for e, crates in outside_reads if name in crates] for name, m in members.items()}
    alone = {name: ([m["dir"]] if m["dir"] else []) + [e for e, crates in alone_reads if name in crates]
             for name, m in members.items()}
    return {
        "mechanism": list(MECHANISM_INPUTS),
        "build": list(BUILD_INPUTS) + list(toolchain),
        "install": list(INSTALL_INPUTS),
        "premises": list(PREMISES_INPUTS) + [WORK_DIR + "/" + p + "/nodes" for p in work_programs],
        "own": own,
        "alone": alone,
        "plugins": {p: list(toolchain) + list(PLUGIN_INPUTS) + [PLUGINS_DIR + "/" + p] + [e for e, ps in PLUGIN_READS if p in ps]
                    for p in plugins},
    }


def labelled(ids, paths):
    """{path: object id}; a path with no object is `absent`."""
    return {p: ids.get(p, "absent") for p in paths}


def digest(value):
    """SHA-256 of the JSON text of `value`: sorted keys, no optional space, UTF-8."""
    text = json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def propagating_inputs(name, members, inputs, ids, root_tree, entries, whole_tree):
    """The labelled propagating inputs of the member `name`: {"reads": {path: id}} and, when `entries` holds its
    manifest directory, {"folder": {entry name: mode and id}} for each top-level entry of the directory but
    TEST_FOLDERS.

    The whole directory stays in "reads", as before the split, for a member in the root folder (its directory is the
    root tree), for a whole-tree crate, and for a directory that `entries` does not hold. Each of these cases gives
    more inputs, never fewer."""
    folder = members[name]["dir"]
    # A member in the root folder has the root tree as its directory.
    reads = labelled(dict(ids, **{"": root_tree}), inputs["own"][name])
    if not folder or name in whole_tree or entries is None or folder not in entries:
        return {"reads": reads}
    del reads[folder]
    return {"reads": reads, "folder": {n: i for n, i in entries[folder].items() if n not in TEST_FOLDERS}}


def unit_hashes(members, inputs, ids, root_tree, whole_tree=WHOLE_TREE, schema=SCHEMA, entries=None):
    """{unit: input hash} for each member, `install` and `premises`. `ids` is {path: object id} of HEAD. `entries` is
    {manifest directory: {top-level entry name: mode and object id}} (top_entries); a directory that is not in it
    propagates as a whole."""
    mechanism = labelled(ids, inputs["mechanism"])
    hashes = {}
    for name in members:
        if name in whole_tree:
            hashes[name] = digest({"unit": "whole-tree", "schema": schema, "tree": root_tree})
            continue
        crates = {n: propagating_inputs(n, members, inputs, ids, root_tree, entries, whole_tree)
                  for n in closure(name, members)}
        propagating = digest({"unit": "crate", "schema": schema, "mechanism": mechanism,
                              "build": labelled(ids, inputs["build"]), "crates": crates})
        hashes[name] = digest({"unit": "test", "propagating": propagating,
                               "alone": labelled(ids, inputs["alone"][name])})
    for unit in RESERVED:
        hashes[unit] = digest({"unit": unit, "schema": schema, "mechanism": mechanism,
                               "inputs": labelled(ids, inputs[unit])})
    for plugin, paths in inputs.get("plugins", {}).items():
        hashes[PLUGIN_PREFIX + plugin] = digest({"unit": "plugin", "schema": schema, "mechanism": mechanism,
                                                 "inputs": labelled(ids, paths)})
    return hashes


def legacy_hashes(members, inputs, ids, root_tree, whole_tree=WHOLE_TREE, schema=SCHEMA, entries=None):
    """{unit: hash} of the old input set (LEGACY_MECHANISM_INPUTS), with scripts/ci at LEGACY_SCRIPTS_CI_ID, or {}
    when ci.yml of `ids` is not LEGACY_CI_ID. The value is the hash that scope.py of LEGACY_COMMIT computes for the
    same tree with the scripts/ci of LEGACY_COMMIT."""
    if ids.get(".github/workflows/ci.yml") != LEGACY_CI_ID:
        return {}
    old = dict(inputs, mechanism=list(LEGACY_MECHANISM_INPUTS))
    return unit_hashes(members, old, dict(ids, **{"scripts/ci": LEGACY_SCRIPTS_CI_ID}), root_tree, whole_tree, schema,
                       entries)


def legacy_names(names, legacy):
    """{record name: record name of the legacy hash} for each name whose unit has a different legacy hash."""
    return {(s, u, h): (s, u, legacy[u]) for s, u, h in names if u in legacy and legacy[u] != h}


def with_legacy(names, old, records):
    """(records, names that have a record of the legacy hash only). `records` is the read of the names and of the
    legacy names; the result holds the names only. A failed read (None) stays None."""
    if records is None:
        return None, set()
    merged, via = {}, set()
    for name in names:
        if name in records:
            merged[name] = records[name]
        elif name in old and old[name] in records:
            merged[name] = records[old[name]]
            via.add(name)
    return merged, via


def input_paths(inputs):
    """Each input path of each unit, sorted. The root folder (the directory of a member in the root) is not in it."""
    paths = set(inputs["mechanism"] + inputs["build"] + inputs["install"] + inputs["premises"])
    for group in ("own", "alone", "plugins"):
        for entries in inputs.get(group, {}).values():
            paths.update(entries)
    return sorted(p for p in paths if p)


def object_ids(root, paths, rev="HEAD", run_cmd=None):
    """({path: object id}, root tree id) of the commit or tree `rev`. A path with no object is not in the result.

    One git process: `git cat-file --batch-check` reads one name `<rev>:<path>` for each path and prints one line for
    each name, the object id or `<name> missing`. The id of a path does not depend on the other paths of the list.
    (`git ls-tree <rev> -- <paths>` is not used: for a folder and a path below it, it prints the path below and no
    line for the folder.) The cost grows with the number of paths, not with the size of the tree."""
    run_cmd = run_cmd or run
    names = sorted(p for p in paths if p)
    for name in names:
        if "\n" in name:
            sys.exit("scope.py: an input path holds a line feed")
    text = rev + "^{tree}\n" + "".join("%s:%s\n" % (rev, name) for name in names)
    lines = run_cmd(["git", "cat-file", "--batch-check=%(objectname)"], root, text).split("\n")[:-1]
    if len(lines) != len(names) + 1 or not OBJECT_ID.fullmatch(lines[0]):
        sys.exit("scope.py: git cat-file did not give the object ids of %s" % rev)
    return {name: line for name, line in zip(names, lines[1:]) if OBJECT_ID.fullmatch(line)}, lines[0]


def top_entries(root, members, rev="HEAD", run_cmd=None):
    """{manifest directory: {top-level entry name: "<mode> <object id>"}} of the commit or tree `rev`, for each member
    that can have its test folders apart: not in the root folder and not a whole-tree crate.

    One git process: `git ls-tree -z <rev> <dir>/ ...` prints the entries of each named folder of the revision (the
    ids are of the revision, not of the work tree). The value holds the mode, as the object id of the folder does:
    a file that becomes executable, or that a link with the same blob replaces, changes the mode and no object id.
    A folder that the revision does not hold gives no line, thus no entry. A member directory that holds the
    directory of another member, or is in one, is not in the result (for a folder and a folder below it, ls-tree
    does not print the two full lists); its whole directory then propagates, as before. The same applies to a
    directory name that git would read as a pattern or as an option, or that holds a control character.
    A non-zero exit of git raises an error (run). Output that is not a list of entries of the named folders stops the
    script."""
    run_cmd = run_cmd or run
    dirs = sorted({m["dir"] for n, m in members.items() if m["dir"] and n not in WHOLE_TREE})
    dirs = [d for d in dirs if not any(o != d and (under(o, d) or under(d, o)) for o in dirs)
            and not re.search(r"[\x00-\x1f*?\[\]\\:]", d) and not d.startswith("-")]
    if not dirs:
        return {}
    out = run_cmd(["git", "--literal-pathspecs", "ls-tree", "-z", rev, "--"] + [d + "/" for d in dirs], root)
    entries = {d: {} for d in dirs}
    for item in out.split("\0")[:-1]:
        meta, _, path = item.partition("\t")
        folder, _, name = path.rpartition("/")
        fields = meta.split(" ")
        if folder not in entries or not name or len(fields) != 3 or not re.fullmatch("[0-7]{6}", fields[0]) \
                or not OBJECT_ID.fullmatch(fields[2]):
            sys.exit("scope.py: git ls-tree did not give the entries of the member folders of %s" % rev)
        entries[folder][name] = fields[0] + " " + fields[2]
    return entries


def alone_reads(root):
    """The alone inputs: ALONE_READS and the paths that conformance_reads gives."""
    return ALONE_READS + conformance_reads(root)


def real_inputs(root, members):
    """The input paths of each unit (unit_inputs) for the work tree at `root`."""
    toolchain = sorted(n for n in os.listdir(root) if n.startswith("rust-toolchain"))
    return unit_inputs(members, toolchain, programs(root), OUTSIDE_READS, alone_reads(root), plugins_of(root))


def real_hash_sets(root, members, run_cmd=None, rev="HEAD"):
    """(unit hashes, legacy hashes) of the checked-out HEAD, or of the commit or tree `rev`. Two git processes: one
    for the object ids of the input paths and one for the top-level entries of the member folders."""
    inputs = real_inputs(root, members)
    ids, root_tree = object_ids(root, input_paths(inputs), rev, run_cmd)
    entries = top_entries(root, members, rev, run_cmd)
    return (unit_hashes(members, inputs, ids, root_tree, entries=entries),
            legacy_hashes(members, inputs, ids, root_tree, entries=entries))


def real_hashes(root, members, run_cmd=None, rev="HEAD"):
    """The unit hashes of the checked-out HEAD, or of the commit or tree `rev`."""
    return real_hash_sets(root, members, run_cmd, rev)[0]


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


def shard_seconds(shard):
    """The expected seconds of one shard: the weights of its crates, and one plugin build when it holds a
    DEFAULT_SET_CRATES crate."""
    names = [c["name"] for c in shard["crates"]]
    seconds = sum(TEST_WEIGHTS.get(n, DEFAULT_TEST_WEIGHT) for n in names)
    if any(n in DEFAULT_SET_CRATES for n in names):
        seconds += PLUGIN_BUILD_SECONDS
    return seconds


def test_shards(crates):
    """The planned crates of the test job split into at most MAX_TEST_SHARDS shards: [{"id": n, "crates": [..]}].
    Each crate is in exactly one shard and no shard is empty. Greedy by weight: the heaviest crate first, each into
    the shard with the least expected time (a shard that holds no DEFAULT_SET_CRATES crate yet pays the plugin build
    when it takes one). The result does not depend on the order of `crates`."""
    count = min(MAX_TEST_SHARDS, len(crates))
    shards = [{"id": i + 1, "crates": []} for i in range(count)]
    for crate in sorted(crates, key=lambda c: (-TEST_WEIGHTS.get(c["name"], DEFAULT_TEST_WEIGHT), c["name"])):
        best = min(shards, key=lambda s: (shard_seconds({"crates": s["crates"] + [crate]}), s["id"]))
        best["crates"].append(crate)
    for shard in shards:
        shard["crates"].sort(key=lambda c: c["name"])
    return shards


def plan_lists(plan):
    """(test_os, install_os, premises_os): the matrix values with a crate, with install and with premises."""
    return ([v for v, leg in plan.items() if leg["crates"]],
            [v for v, leg in plan.items() if leg["install"]],
            [v for v, leg in plan.items() if leg["premises"]])


def check_os(plan):
    """The matrix values of the `check` job: each system when the crate zygo is in the plan, else none."""
    if any(c["name"] == "zygo" for leg in plan.values() for c in leg["crates"]):
        return [s + "-latest" for s in SYSTEMS]
    return []


def table(names, records, via=()):
    """The plan table. A name in `via` has a record of its legacy hash only."""
    rows = ["| unit | system | hash | state |", "|---|---|---|---|"]
    for name in sorted(names, key=lambda n: (n[1], SYSTEMS.index(n[0]))):
        system, unit, h = name
        state = "recorded at " + records[name] if records is not None and name in records else "run"
        if name in via:
            state += " (legacy hash)"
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
    hashes, legacy = real_hash_sets(root, members)
    names = record_names(hashes)
    old = legacy_names(names, legacy)
    repo = os.environ.get("GITHUB_REPOSITORY", "")
    remote = os.environ.get("GITHUB_SERVER_URL", "https://github.com").rstrip("/") + "/" + repo if repo else ""
    records = read_records(remote, sorted(set(names) | set(old.values())),
                           os.environ.get("CI_DEFAULT_BRANCH") or "main", os.environ.get("GH_TOKEN", ""))
    records, via = with_legacy(names, old, records)
    plan = plan_from_read(names, records)
    test_os, install_os, premises_os = plan_lists(plan)
    shards = test_shards(plan["ubuntu-latest"]["crates"])
    text = table(names, records, via)
    print(text, end="", flush=True)
    append(os.environ.get("GITHUB_STEP_SUMMARY"), text)
    append(os.environ.get("GITHUB_OUTPUT"), "".join("%s=%s\n" % (key, json.dumps(value, separators=(",", ":"))) for key, value in (
        ("plan", plan), ("test_os", test_os), ("check_os", check_os(plan)), ("install_os", install_os), ("premises_os", premises_os),
        ("default_set", list(DEFAULT_SET_CRATES)), ("test_shards", shards))))


def main(argv):
    if argv != ["plan"]:
        sys.exit("usage: scope.py plan")
    return plan_main()


if __name__ == "__main__":
    main(sys.argv[1:])
