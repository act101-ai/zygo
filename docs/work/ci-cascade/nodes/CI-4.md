# CI-4 — `ci-prune.yml`: the daily deletion of old records, with a local test

**Spec:** `docs/specs/2026-11-29-ci-result-cascade-design.md` C§6.8 (D10: triggers, the job, the list, the deletion, the counts), C§7.24 to C§7.27, C§9 (row `.github/workflows/ci-prune.yml`), C§10 (third and fifth items), C§12 (the artifact store: "`ci-prune.yml` is not built")
**Files:** `.github/workflows/ci-prune.yml`, `scripts/ci/prune_test.py`
**Consumes:** `result.store` (CI-1)
**Produces:** `ci-prune.yml` (workflow `ci-prune`; `workflow_dispatch` inputs `days`, default 14, and `prefix`, a choice of `refs/ci/pass/` and `refs/ci/probe/`); `prune_test.py` (the file `scripts/ci/prune_test.py`, class `Prune`)
**Acceptance:** When `docs/work/ci-cascade/results.md` holds `result.store = refs`: `python3 scripts/ci/prune_test.py Prune.test_old_ref_is_deleted_and_new_ref_stays Prune.test_bad_prefix_stops Prune.test_probe_prefix_keeps_pass_refs Prune.test_501_refs_are_two_batches Prune.test_missing_ref_is_success Prune.test_counts_are_printed Prune.test_workflow_text Prune.test_token_is_not_in_a_url_or_the_output` → exit 0, `Ran 8 tests`, `OK`. When it holds `result.store = artifacts`: `git ls-files .github/workflows/ci-prune.yml scripts/ci/prune_test.py` → no output
**Premises:** `result.store` (CI-1): `refs` → the node builds the workflow as C§6.8 gives it; `artifacts` → the workflow is not built (C§6.8, last sentence; C§12): the node changes no file and closes `DONE` with the second acceptance check (not `DROPPED`, because CI-5 depends on this node). P4 and P5 can be checked only after the merge (C§11.3 items 2 and 4) → this node builds D10 as written (`git push --delete`; the default of `days` is 14) and does not wait; CI-9 checks P4 and CI-10 checks P5, and each has the action for "no" in its Files.

## Contract detail

This section is part of the contract.

- This node merges before CI-5 (the edge CI-4 to CI-5): `scripts/ci/` is a mechanism input (C§6.3), and a file that comes into it after the full run of CI-8 makes each record invalid.
- The script of the job is inline in the workflow and runs no file of the repository (C§6.8). The local test reads the script from the workflow file and runs it against a scratch repository on the disk. For this, the script takes the address of the remote, the prefix and the number of days from environment variables; the workflow sets them from `github` values and from the inputs, through `env`.
- The test file is `scripts/ci/prune_test.py` (D-13), and it ends with `unittest.main()`. After CI-5, the `scope-test` job runs it with the other `scripts/ci/*_test.py` files. It uses `git` and Python only, and it makes no request to the network.
- A record name ends with `/r` (`refs/ci/pass/<system>/<unit>/<hash>/r`, C§6.5). The fetch of `<prefix>*` gives these names, and the job deletes each ref with its full name. The test refs below `refs/ci/pass/` have this form.
- `Prune.test_old_ref_is_deleted_and_new_ref_stays`: a ref whose commit has a committer date older than the limit is deleted; a ref whose commit is newer stays (C§6.8).
- `Prune.test_token_is_not_in_a_url_or_the_output`: the script gives the token to git through `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_0` and `GIT_CONFIG_VALUE_0`; no output line and no remote URL holds it (C§6.8; review focus 17).
- `Prune.test_bad_prefix_stops`: a prefix that is not `refs/ci/pass/` or `refs/ci/probe/` stops the job before a deletion (C§6.8; C§7.27).
- `Prune.test_probe_prefix_keeps_pass_refs`: with the prefix `refs/ci/probe/`, no ref below `refs/ci/pass/` is deleted, also when it is old (C§11.3 item 2).
- `Prune.test_501_refs_are_two_batches`: 501 old refs are deleted in two pushes (batches of 500 names) (C§6.8).
- `Prune.test_missing_ref_is_success`: a ref that is gone before its batch is success for that ref (C§6.8).
- `Prune.test_counts_are_printed`: the script prints the number of refs found, deleted and kept (C§6.8).
- `Prune.test_workflow_text`: the workflow has the triggers `schedule` and `workflow_dispatch` with the inputs `days` and `prefix`, `permissions: contents: write` on its one job, the concurrency group `ci-prune`, and no checkout step (C§6.8; C§7.27). The text of the script holds no `${{`, because each value comes in through `env`.
- The hour of the daily schedule and the language of the script are the builder's choice (C§10).
- The list step fetches `<prefix>*` with `--filter=tree:0` into an empty repository; it does not use `git ls-remote` and no GraphQL request (C§6.8; C§6.5; C-C8).

## Plan

The plan is for an implementer who has not seen the code or the spec. Do the steps in their order. Work only in the checkout of this node. Change only `.github/workflows/ci-prune.yml` and `scripts/ci/prune_test.py`. Start no CI run and open no pull request. Each commit message ends with the trailer lines that your brief gives (`Zygo-Session: <session>`, then `Zygo-Work: CI-4`) and holds no attribution to a tool.

### Interfaces (copied from the contract)
- **Consumes:** `result.store` (CI-1). The line in `docs/work/ci-cascade/results.md` is `result.store = refs (...)`.
- **Produces:** `ci-prune.yml` (workflow `ci-prune`; `workflow_dispatch` inputs `days`, default 14, and `prefix`, a choice of `refs/ci/pass/` and `refs/ci/probe/`); `prune_test.py` (the file `scripts/ci/prune_test.py`, class `Prune`).
- Names that this plan adds below those: the job id `prune`; the environment variables `GH_TOKEN`, `PRUNE_REMOTE`, `PRUNE_PREFIX`, `PRUNE_DAYS`; the three log lines `refs found: <n>`, `refs deleted: <n>`, `refs kept: <n>` (CI-10 reads `refs kept` from the log, C§11.3 item 4).
- Users of these names: CI-5 (`scope-test` runs `scripts/ci/prune_test.py` through `python3 -m unittest discover -s scripts/ci -p '*_test.py'`), CI-6 (`Text.test_one_store_on_each_side`: the file `.github/workflows/ci-prune.yml` exists), CI-9 (`gh workflow run ci-prune.yml -f prefix=refs/ci/probe/`, and `-f days=<n>`), CI-10 (the default of `days`; `Prune.test_workflow_text`).

### Premise outcomes (checked 2026-11-30 at 4abdb954)
- `result.store = refs` in `results.md` → the **Premises:** line fixes the action: the node builds the workflow as C§6.8 gives it. The acceptance check is the first one (8 tests). P4 and P5 cannot be checked before the merge → the **Premises:** line fixes the action: `git push --delete`, the default of `days` is 14, no wait.
- `.github/workflows/` holds `ci.yml` and `release.yml` only, and `scripts/ci/` holds `scope.py` and `scope_test.py` only: the two files of this node are new. `.github/workflows/ci.yml:126-127` (job `scope-test`) runs `python3 scripts/ci/scope_test.py` only. Thus no CI job runs `prune_test.py` before CI-5.
- Measured for this plan with git 2.56.1: a fetch of `+refs/ci/probe/*:refs/ci/probe/*` with `--filter=tree:0 --no-tags` from the repository on GitHub, where no such ref exists, gives exit status 0. The same fetch with `--depth=1` gives exit status 1. Thus the list has no `--depth` (it is also not in C§6.8), and an empty list is success.
- Measured with a bare repository on the disk: `git push --porcelain origin --delete <full name of a ref that does not exist>` gives exit status 0 and the line `remote: warning: deleting a non-existent ref`. The answer of GitHub for this case is not known (author's call 4). The bare repository needs `uploadpack.allowfilter true`; without it the fetch prints "filtering not recognized by server".

### Author's calls
1. The script is Python, and the step has `shell: python3 {0}` (C§10: the language is the builder's choice). The runner writes the text of `run` to a file and runs `python3 <file>`; the test does the same, with no shell between. Environment names: `GH_TOKEN` (the same name as `scope.py` in CI-3), `PRUNE_REMOTE`, `PRUNE_PREFIX`, `PRUNE_DAYS`. The contract fixes that they exist, not their names.
2. The header: `GIT_CONFIG_KEY_0` is `http.extraheader`, and `GIT_CONFIG_VALUE_0` is `AUTHORIZATION: basic <base64 of "x-access-token:<token>">`. This is the form that `actions/checkout` uses. With an empty `GH_TOKEN` the script sets no header (a local run).
3. The schedule is `17 4 * * *` (C§10). A minute that is not 0 keeps away from the busy start of each hour. The top level has `permissions: {}` and the job has `contents: write`, so the job has no other permission. `cancel-in-progress: false`: a new run waits; it does not stop a run in the middle of a batch.
4. "A ref that is gone already is success" (C§6.8): after a push with an exit status that is not 0, the script fetches the list again with `--prune`. Each name of the batch that is not there is success. Each name that is still there is a failure, and the job ends with exit status 1 after the last batch. This is correct if the server accepts or refuses the deletion of a missing ref, and it reads no message text.
5. `PRUNE_DAYS` must be a whole number from 1 to 3650; each other value stops the job before a git call. A schedule run has no inputs, so `env` gives `${{ inputs.days || 14 }}` and `${{ inputs.prefix || 'refs/ci/pass/' }}`. The default of `days` is thus in two lines; `Prune.test_workflow_text` holds the two.
6. `refs kept` is `found` minus `deleted`. A ref that a failed push did not delete is kept. A ref whose target has no committer date (not a commit) is kept.
7. Two tests more than the eight of the Acceptance: `Prune.test_days_sets_the_limit` (the input `days`, C§11.3 item 2) and `Prune.test_failed_push_keeps_the_refs_and_fails` (C§6.8 "If the job fails, the refs stay"; C§7.25).
8. The test puts a stand-in `git` first in `PATH` (a Python file with a `#!` line). It needs Linux or macOS. `scope-test` runs on `ubuntu-latest`. In `prune_test.py`, the test value of the token is in a variable with the name `word`. The redaction of zygo replaces a quoted value of 12 or more characters after a name that ends in `token`, when an agent writes the file.

### Task 1: the workflow text and the stop on a bad input
- [x] **Step 1.1** Create `scripts/ci/prune_test.py` with this text (the file head, the stand-in `git`, the two functions that read the workflow, and the helpers of the class). `script_text()` is how the test gets the script: it finds the one line `run: |` of the workflow, takes the lines below it that have more indentation, and removes that indentation. The result is the same text that a YAML parser gives for the key `run`. `setUp` writes that text to `<tmp>/prune.py`, and `prune()` runs it with `sys.executable`. In place of GitHub, `PRUNE_REMOTE` is the path of a bare repository that `setUp` makes in `<tmp>/remote.git`.

```python
#!/usr/bin/env python3
"""Tests for the inline script of .github/workflows/ci-prune.yml. Run: python3 scripts/ci/prune_test.py

The job has no checkout, so its script is in the workflow file. These tests read the script from that file and run
the same text against a bare repository on the disk. They use git and Python only, and no network."""

import base64
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import textwrap
import time
import unittest

WORKFLOW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".github", "workflows", "ci-prune.yml")
PASS = "refs/ci/pass/"
PROBE = "refs/ci/probe/"
HASH = "0123456789abcdef" * 4

# A `git` that is first in PATH. It writes each call to SHIM_LOG, then runs the real git. Before the first push it
# deletes the refs that the file SHIM_GONE names. SHIM_PUSH: `after` = the push runs and the exit status is 1;
# `skip` = the push does not run and the exit status is 1.
SHIM = """#!/usr/bin/env python3
import json, os, subprocess, sys
e, argv = os.environ, sys.argv[1:]
keys = ("GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0", "GH_TOKEN")
with open(e["SHIM_LOG"], "a") as f:
    f.write(json.dumps({"argv": argv, "env": {k: e.get(k) for k in keys}}) + "\\n")
real = [e["SHIM_REAL_GIT"]]
if "push" in argv:
    gone = e.get("SHIM_GONE", "")
    if gone and os.path.exists(gone):
        for name in open(gone).read().split():
            subprocess.run(real + ["--git-dir", e["SHIM_REMOTE"], "update-ref", "-d", name], check=True)
        os.remove(gone)
    if e.get("SHIM_PUSH") == "skip":
        sys.exit(1)
    code = subprocess.run(real + argv).returncode
    sys.exit(1 if e.get("SHIM_PUSH") == "after" else code)
sys.exit(subprocess.run(real + argv).returncode)
"""


def workflow_text():
    with open(WORKFLOW, encoding="utf-8") as f:
        return f.read()


def script_text():
    """The text of the one `run: |` block of the workflow, without its indentation: the file that the runner makes."""
    lines = workflow_text().split("\n")
    starts = [i for i, line in enumerate(lines) if re.fullmatch(r" *run: \|", line)]
    assert len(starts) == 1, "the workflow has one `run: |` block"
    indent = len(lines[starts[0]]) - len(lines[starts[0]].lstrip())
    body = []
    for line in lines[starts[0] + 1:]:
        if line.strip() and len(line) - len(line.lstrip()) <= indent:
            break
        body.append(line)
    return textwrap.dedent("\n".join(body)).strip("\n") + "\n"


def ref(system, unit):
    return PASS + system + "/" + unit + "/" + HASH + "/r"


class Prune(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.remote = os.path.join(self.tmp, "remote.git")
        self.log = os.path.join(self.tmp, "git.log")
        self.genv = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull,
                         GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid",
                         GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.invalid")
        self.git("init", "--quiet", "--bare", self.remote)
        self.rgit("config", "uploadpack.allowfilter", "true")
        self.tree = self.rgit("mktree", input="")
        self.old = self.commit(20)
        self.new = self.commit(1)
        shim_dir = os.path.join(self.tmp, "bin")
        os.mkdir(shim_dir)
        with open(os.path.join(shim_dir, "git"), "w") as f:
            f.write(SHIM)
        os.chmod(os.path.join(shim_dir, "git"), 0o755)
        self.script = os.path.join(self.tmp, "prune.py")
        with open(self.script, "w", encoding="utf-8") as f:
            f.write(script_text())
        self.env = dict(self.genv, PATH=shim_dir + os.pathsep + os.environ["PATH"], SHIM_LOG=self.log,
                        SHIM_REAL_GIT=shutil.which("git"), SHIM_REMOTE=self.remote, PRUNE_REMOTE=self.remote)
        for name in ("GH_TOKEN", "GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"):
            self.env.pop(name, None)

    def git(self, *args, **kw):
        return subprocess.run(["git", *args], env=dict(self.genv, **kw.pop("env", {})), check=True,
                              capture_output=True, text=True, **kw).stdout.strip()

    def rgit(self, *args, **kw):
        return self.git("--git-dir", self.remote, *args, **kw)

    def commit(self, days):
        """A commit in the remote with a committer date `days` days before now."""
        date = "%d +0000" % (time.time() - days * 86400)
        return self.rgit("commit-tree", "-m", "c", self.tree, env={"GIT_COMMITTER_DATE": date, "GIT_AUTHOR_DATE": date})

    def put(self, refs):
        """Creates refs in the remote: `refs` maps a ref name to a commit."""
        self.rgit("update-ref", "--stdin", input="".join("create %s %s\n" % (n, c) for n, c in refs.items()))

    def refs(self):
        return set(self.rgit("for-each-ref", "--format=%(refname)", "refs/ci/").split())

    def prune(self, prefix=PASS, days="14", **env):
        """Runs the script of the workflow. Returns (exit status, stdout and stderr)."""
        r = subprocess.run([sys.executable, self.script], env=dict(self.env, PRUNE_PREFIX=prefix, PRUNE_DAYS=days, **env),
                           capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def calls(self, word=None):
        if not os.path.exists(self.log):
            return []
        with open(self.log) as f:
            calls = [json.loads(line) for line in f]
        return [c for c in calls if word is None or word in c["argv"]]
```

- [x] **Step 1.2** Add these two tests to the class, and the last two lines to the end of the file.

```python
    def test_bad_prefix_stops(self):
        self.put({ref("ubuntu", "a"): self.old, "refs/ci/other/x": self.old, "refs/heads/main": self.old})
        before = self.refs()
        for bad in ("refs/ci/other/", "refs/ci/", "refs/heads/", "refs/ci/pass", "refs/ci/pass/ubuntu/", ""):
            code, out = self.prune(prefix=bad)
            self.assertEqual(code, 1, bad)
            self.assertIn("::error::", out)
        for bad in ("0", "", "x", "-1", "1.5"):
            code, out = self.prune(days=bad)
            self.assertEqual(code, 1, bad)
        self.assertEqual(self.calls(), [])  # no git call, so no deletion
        self.assertEqual(self.refs(), before)

    def test_workflow_text(self):
        text = workflow_text()
        script = script_text()
        self.assertRegex(text, r"(?m)^name: ci-prune$")
        self.assertEqual(len(re.findall(r"(?m)^  schedule:\n    - cron: '\d{1,2} \d{1,2} \* \* \*'$", text)), 1)
        self.assertEqual(text.count("cron:"), 1)
        self.assertRegex(text, r"(?m)^  workflow_dispatch:\n    inputs:\n      days:\n(        .*\n)*?        type: number\n        default: 14$")
        self.assertRegex(text, r"(?m)^      prefix:\n(        .*\n)*?        type: choice\n        options:\n"
                               r"          - refs/ci/pass/\n          - refs/ci/probe/\n        default: refs/ci/pass/$")
        self.assertNotRegex(text, r"(?m)^  (push|pull_request|pull_request_target|workflow_call|workflow_run):")
        self.assertRegex(text, r"(?m)^concurrency:\n  group: ci-prune\n  cancel-in-progress: false$")
        jobs = text.split("\njobs:\n")[1]
        self.assertEqual(re.findall(r"(?m)^  ([A-Za-z0-9_-]+):$", jobs), ["prune"])
        self.assertRegex(jobs, r"(?m)^    runs-on: ubuntu-latest$")
        self.assertRegex(jobs, r"(?m)^    permissions:\n      contents: write$")
        self.assertEqual(re.findall(r"(?m)^ *[a-z-]+: write$", text), ["      contents: write"])
        self.assertNotIn("uses:", text)  # no checkout and no other action
        self.assertEqual(text.count(" run: "), 1)
        self.assertRegex(jobs, r"(?m)^        shell: python3 \{0\}$")
        for line in ("GH_TOKEN: ${{ github.token }}", "PRUNE_REMOTE: ${{ github.server_url }}/${{ github.repository }}",
                     "PRUNE_PREFIX: ${{ inputs.prefix || 'refs/ci/pass/' }}", "PRUNE_DAYS: ${{ inputs.days || 14 }}"):
            self.assertIn("\n          " + line + "\n", text)
        self.assertNotIn("${{", script)
        for word in ("ls-remote", "graphql", "--depth"):
            self.assertNotIn(word, script.lower())
        compile(script, "ci-prune.yml", "exec")


if __name__ == "__main__":
    unittest.main(verbosity=2)
```

- [x] **Step 1.3** Run `python3 scripts/ci/prune_test.py`. Pass condition for this step: exit status 1, `Ran 2 tests`, and each test has `FileNotFoundError` for `ci-prune.yml`.
- [x] **Step 1.4** Create `.github/workflows/ci-prune.yml`. The keys and values are exact; the comment text is yours (say: what the job deletes, that GitHub runs the schedule from the default branch only, that the job has no checkout, that `scripts/ci/prune_test.py` runs this script text). Do not write `uses:` or ` run: ` in a comment.

```yaml
name: ci-prune
# (the comment)
on:
  schedule:
    - cron: '17 4 * * *'
  workflow_dispatch:
    inputs:
      days:
        description: Delete the refs whose commit is older than this number of days
        type: number
        default: 14
      prefix:
        description: The refs to examine
        type: choice
        options:
          - refs/ci/pass/
          - refs/ci/probe/
        default: refs/ci/pass/
concurrency:
  group: ci-prune
  cancel-in-progress: false
permissions: {}
jobs:
  prune:
    runs-on: ubuntu-latest
    permissions:
      contents: write
    steps:
      - name: Delete old records
        shell: python3 {0}
        env:
          GH_TOKEN: ${{ github.token }}
          PRUNE_REMOTE: ${{ github.server_url }}/${{ github.repository }}
          PRUNE_PREFIX: ${{ inputs.prefix || 'refs/ci/pass/' }}
          PRUNE_DAYS: ${{ inputs.days || 14 }}
        run: |
```

  Below `run: |`, with 10 spaces of indentation, write the first part of the Python script. It reads `PRUNE_REMOTE`, `PRUNE_PREFIX` and `PRUNE_DAYS` from the environment (a missing name is the empty string). A function `stop(text)` prints `::error::ci-prune: <text>` on stdout and exits with status 1. The script stops, before each `git` call, when `PRUNE_PREFIX` is not exactly `refs/ci/pass/` or `refs/ci/probe/`, when `PRUNE_DAYS` is not ASCII digits with a value from 1 to 3650, or when `PRUNE_REMOTE` is empty. The script text holds no `${{`.
- [x] **Step 1.5** Run `python3 scripts/ci/prune_test.py`. Pass condition: exit status 0, `Ran 2 tests`, `OK`.
- [x] **Step 1.6** Commit the two files: `ci: the prune workflow, its inputs and the stop on a bad prefix`.

### Task 2: the list, the deletion in batches and the counts
- [x] **Step 2.1** Add these seven tests to the class.

```python
    def test_old_ref_is_deleted_and_new_ref_stays(self):
        self.put({ref("ubuntu", "zygo-core"): self.old, ref("macos", "zygo-core"): self.new})
        code, out = self.prune()
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), {ref("macos", "zygo-core")})
        fetch = self.calls("fetch")
        self.assertEqual(len(fetch), 1)
        self.assertIn("--filter=tree:0", fetch[0]["argv"])
        self.assertIn("+refs/ci/pass/*:refs/ci/pass/*", fetch[0]["argv"])
        self.assertEqual([a for a in fetch[0]["argv"] if a.startswith("--depth")], [])
        self.assertEqual(self.calls("ls-remote"), [])
        push = self.calls("push")
        self.assertEqual(len(push), 1)
        self.assertIn("--delete", push[0]["argv"])
        self.assertIn(ref("ubuntu", "zygo-core"), push[0]["argv"])

    def test_days_sets_the_limit(self):
        self.put({ref("ubuntu", "a"): self.commit(5), ref("ubuntu", "b"): self.new})
        code, out = self.prune(days="3")
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), {ref("ubuntu", "b")})

    def test_probe_prefix_keeps_pass_refs(self):
        self.put({ref("ubuntu", "a"): self.old, PROBE + "old/" + HASH: self.old, PROBE + "new/" + HASH: self.new})
        code, out = self.prune(prefix=PROBE)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), {ref("ubuntu", "a"), PROBE + "new/" + HASH})
        self.assertIn("refs found: 2", out)
        for call in self.calls():
            for arg in call["argv"]:
                self.assertNotIn("refs/ci/pass", arg)

    def test_501_refs_are_two_batches(self):
        self.put({ref("ubuntu", "u%03d" % i): self.old for i in range(501)})
        code, out = self.prune()
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), set())
        sizes = [len([a for a in c["argv"] if a.startswith(PASS)]) for c in self.calls("push")]
        self.assertEqual(sizes, [500, 1])
        self.assertIn("refs deleted: 501", out)

    def test_missing_ref_is_success(self):
        for mode in ("", "after"):  # git accepts the deletion of a missing ref; a server that answers with an error
            with self.subTest(mode=mode):
                self.put({ref("ubuntu", "a"): self.old, ref("ubuntu", "b"): self.old, ref("ubuntu", "c"): self.new})
                gone = os.path.join(self.tmp, "gone")
                with open(gone, "w") as f:
                    f.write(ref("ubuntu", "a") + "\n")
                code, out = self.prune(SHIM_GONE=gone, SHIM_PUSH=mode)
                self.assertEqual(code, 0, out)
                self.assertNotIn("::error::", out)
                self.assertEqual(self.refs(), {ref("ubuntu", "c")})
                self.assertIn("refs deleted: 2", out)
                self.rgit("update-ref", "-d", ref("ubuntu", "c"))

    def test_failed_push_keeps_the_refs_and_fails(self):
        self.put({ref("ubuntu", "a"): self.old, ref("ubuntu", "b"): self.new})
        code, out = self.prune(SHIM_PUSH="skip")
        self.assertEqual(code, 1, out)
        self.assertEqual(self.refs(), {ref("ubuntu", "a"), ref("ubuntu", "b")})
        self.assertIn("refs deleted: 0", out)
        self.assertIn("refs kept: 2", out)
        code, out = self.prune(PRUNE_REMOTE=os.path.join(self.tmp, "none.git"))  # the list fails
        self.assertEqual(code, 1, out)
        self.assertEqual(len(self.calls("push")), 1)  # the one push of the first run

    def test_counts_are_printed(self):
        self.put({ref("ubuntu", "a"): self.old, ref("macos", "a"): self.old, ref("windows", "a"): self.new})
        code, out = self.prune()
        self.assertEqual(code, 0, out)
        lines = out.splitlines()
        for line in ("refs found: 3", "refs deleted: 2", "refs kept: 1"):
            self.assertIn(line, lines)
        self.rgit("update-ref", "-d", ref("windows", "a"))
        code, out = self.prune()  # no ref below the prefix is not an error
        self.assertEqual(code, 0, out)
        for line in ("refs found: 0", "refs deleted: 0", "refs kept: 0"):
            self.assertIn(line, out.splitlines())
        self.assertEqual(len(self.calls("push")), 1)

```

- [x] **Step 2.2** Run `python3 scripts/ci/prune_test.py`. Pass condition for this step: exit status 1, `Ran 9 tests`, the two tests of Task 1 are `ok`, and each of the seven new tests is `FAIL` or `ERROR`.
- [x] **Step 2.3** Complete the script in `ci-prune.yml`, after the validation. Each `git` call is `subprocess.run(["git", "-C", <work>, ...], env=<env>, capture_output=True, text=True)`, where `<work>` is a new directory from `tempfile.mkdtemp()` that a `finally` removes, and `<env>` is a copy of the environment with `GIT_TERMINAL_PROMPT=0`. The calls, in this order:
  1. `init --quiet --bare .`, then `remote add origin <PRUNE_REMOTE>`.
  2. The list: `fetch --filter=tree:0 --no-tags --quiet origin +<prefix>*:<prefix>*`. No `--depth`. If one of the calls 1 and 2 has an exit status that is not 0: print its stderr, then `stop("the list failed; no ref is deleted")`.
  3. `for-each-ref "--format=%(refname) %(committerdate:unix)" <prefix>`. `found` is the number of lines. A ref is old when its name starts with the prefix, its date is digits, and the date is less than `time.time() - days * 86400`.
  4. For each batch of 500 old names, in the order of the list: one `push --porcelain origin --delete <name> <name> ...`. Exit status 0: each name of the batch is deleted. Other exit status: print the stderr of the push; run the fetch of call 2 again with `--prune` added; a name of the batch that `for-each-ref` does not show now is deleted, and a name that it shows is failed (if this second fetch fails, each name of the batch is failed). Continue with the next batch.
  5. Print three lines: `refs found: <found>`, `refs deleted: <deleted>`, `refs kept: <found - deleted>`. Then, if a name failed: `stop("<n> refs are not deleted; the next run deletes them")`.
  The script does not use `git ls-remote` and makes no GraphQL request (C§6.5; C-C8).
- [x] **Step 2.4** Run `python3 scripts/ci/prune_test.py`. Pass condition: exit status 0, `Ran 9 tests`, `OK`.
- [x] **Step 2.5** Commit the two files: `ci: the prune job lists the old records and deletes them in batches of 500`.

### Task 3: the token
- [x] **Step 3.1** Add this test to the class. Keep the variable name `word` (author's call 8).

```python
    def test_token_is_not_in_a_url_or_the_output(self):
        word = "prune-check-0001"  # the name `word`: no line here has the form of a credential
        basic = base64.b64encode(("x-access-token:" + word).encode()).decode()
        self.put({ref("ubuntu", "a"): self.old})
        code, out = self.prune(GH_TOKEN=word)
        self.assertEqual(code, 0, out)
        self.assertNotIn(word, out)
        self.assertNotIn(basic, out)
        net = self.calls("fetch") + self.calls("push")
        self.assertEqual(len(net), 2)
        for call in net:
            self.assertEqual(call["env"], {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "http.extraheader",
                                           "GIT_CONFIG_VALUE_0": "AUTHORIZATION: basic " + basic, "GH_TOKEN": None})
        for call in self.calls():
            for arg in call["argv"]:
                self.assertNotIn(word, arg)
                self.assertNotIn(basic, arg)
        self.assertEqual(self.calls("remote")[0]["argv"][-3:], ["add", "origin", self.remote])
        code, out = self.prune(GH_TOKEN=word, SHIM_PUSH="skip")  # a failed push prints the output of git
        self.assertNotIn(word, out)
        self.assertNotIn(basic, out)

```

- [x] **Step 3.2** Run `python3 scripts/ci/prune_test.py Prune.test_token_is_not_in_a_url_or_the_output`. Pass condition for this step: exit status 1, and the failure is the `assertEqual` on `call["env"]` (the three `GIT_CONFIG_*` values are `None`, and `GH_TOKEN` is not `None`).
- [x] **Step 3.3** In the script, where it makes `<env>`: remove `GH_TOKEN` from the copy. When the token is not empty, set `GIT_CONFIG_COUNT` to `1`, `GIT_CONFIG_KEY_0` to `http.extraheader`, and `GIT_CONFIG_VALUE_0` to `AUTHORIZATION: basic ` followed by the base64 text of `x-access-token:<token>`. The script puts the token in no argument and no URL, and it prints neither the token nor the base64 text.
- [x] **Step 3.4** Run `python3 scripts/ci/prune_test.py`. Pass condition: exit status 0, `Ran 10 tests`, `OK`.
- [x] **Step 3.5** Commit the two files: `ci: the prune job gives the token to git in the environment`.

### Task 4: verification
- [x] **Step 4.1** Acceptance of the contract: `python3 scripts/ci/prune_test.py Prune.test_old_ref_is_deleted_and_new_ref_stays Prune.test_bad_prefix_stops Prune.test_probe_prefix_keeps_pass_refs Prune.test_501_refs_are_two_batches Prune.test_missing_ref_is_success Prune.test_counts_are_printed Prune.test_workflow_text Prune.test_token_is_not_in_a_url_or_the_output` → exit status 0, `Ran 8 tests`, `OK`.
- [x] **Step 4.2** Verification floor, a change in `scripts/ci/` or to a workflow file, before CI-5 is `DONE`: `python3 scripts/ci/scope_test.py` → exit status 0. Also the form that CI-5 gives to `scope-test`: `python3 -m unittest discover -s scripts/ci -p '*_test.py'` → exit status 0, `OK`.
- [x] **Step 4.3** Verification floor, each change, the scan of every tracked file. `git grep -c zygo-scan Cargo.toml` prints no line (CI-2 is not in this tree) → `cargo test -p zygo --test forbidden_content` → exit status 0, `test result: ok`. If it prints a line → `cargo test -p zygo-scan` → the same result. A finding in one of the two new files: change that word in the comment or the test text, and do steps 4.1 to 4.3 again.
- [x] **Step 4.4** If `actionlint` is installed (`command -v actionlint`): `actionlint .github/workflows/ci-prune.yml` → exit status 0 and no output. If it is not installed, skip this step and say so in the report.
- [x] **Step 4.5** `git status --porcelain` → no output. `git diff --name-only origin/ci/cascade...HEAD` → exactly `.github/workflows/ci-prune.yml`, `docs/work/ci-cascade/nodes/CI-4.md` (this plan) and `scripts/ci/prune_test.py`. `git log --format=%B origin/ci/cascade..HEAD | grep -ci 'co-authored\|skip ci'` → `0`.

### Spec coverage
- C§6.8 triggers, inputs, one Ubuntu job with `contents: write`, no checkout, inline script, concurrency group; C§7.25; C§7.26 (a start by hand); C§7.27 and review focus 12 (the stop on an other prefix); C§9; C§10 → steps 1.2 and 1.4.
- C§6.8 list (empty repository, fetch with `--filter=tree:0`, `for-each-ref`, full names; C§6.5 and C-C8: no `ls-remote`, no GraphQL), the age by committer date, `git push --delete` in batches of 500, a gone ref is success (C§7.24), the counts, a failed job leaves the refs; C§11.3 item 2 (the probe prefix); review focus 12 → steps 2.1 and 2.3.
- C§6.8 and C§6.6 the token; review focus 17 → steps 3.1 and 3.3.
- C§12 the artifact store → not this outcome (`result.store = refs`).

## Round 2

The corrections after the review of 2026-11-30. Each line has its tests in `scripts/ci/prune_test.py`, class `Prune`.

- [x] Fix 1: when the fetch with `--filter=tree:0` fails, the list is fetched again with `--no-filter`; a ref to a tree, a blob or an annotated tag does not stop the deletion (`test_tree_ref_does_not_stop_the_deletion`, `test_blob_ref_does_not_stop_the_deletion`, `test_tag_ref_does_not_stop_the_deletion`, `test_tag_has_the_date_of_its_commit`, `test_list_failure_with_a_tree_ref_is_exit_1`).
- [x] Fix 2: an annotated tag has the committer date of its commit; a ref to a tree or a blob is kept and counted as kept, with one `::warning::` line that gives the count (`test_tag_has_the_date_of_its_commit`, `test_tree_ref_does_not_stop_the_deletion`).
- [x] Fix 3: `PRUNE_DAYS` and `PRUNE_PREFIX` get the default on a schedule run only; a manual start gives the input as it is, also `0` (`test_workflow_text`, `test_workflow_text_refuses_a_change`).
- [x] Fix 4: the job has the condition `github.ref == format('refs/heads/{0}', github.event.repository.default_branch)` and no other condition (`test_workflow_text`, `test_workflow_text_refuses_a_change`).
- [x] Fix 5: when a batch push fails and no ref of the batch is gone, the loop stops and the refs of the other batches are counted as not deleted (`test_rejected_pushes_stop_after_one_batch`, `test_partial_failure_goes_to_the_next_batch`).
- [x] Fix 6: a `PRUNE_DAYS` text of more than 4 characters gives the `::error::` line and exit 1 (`test_bad_prefix_stops`).
- [x] Fix 7: tests for the redaction, the age limit, the second guard on the name, the upper bound of days, the arguments of the list fetch and the structure of the workflow (`test_output_of_a_failed_push_is_redacted`, `test_age_limit_is_the_default_days`, `test_name_outside_the_prefix_is_not_pushed`, `test_upper_bound_of_days`, `test_list_fetch_has_no_tags_and_no_depth`, `test_workflow_text_refuses_a_change`).
