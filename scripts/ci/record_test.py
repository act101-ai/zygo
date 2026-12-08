#!/usr/bin/env python3
"""Tests for the inline script of the `record` job of .github/workflows/ci.yml. Run: python3 scripts/ci/record_test.py

The job has no checkout, so its script is in the workflow file. These tests read the script from that file and run
the same text against a bare repository on the disk. They use git and Python only, and no network."""

import base64
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scope  # noqa: E402
from workflow_test import job, script, step, workflow  # noqa: E402

HASH = "0123456789abcdef" * 4
OTHER = "f" * 64

# A `git` that is first in PATH. It writes each call to SHIM_LOG, then runs the real git. SHIM_PUSH=skip: the push
# does not run, the exit status is 1, and stderr gets the value of the header and the word in it.
SHIM = """#!/usr/bin/env python3
import base64, json, os, subprocess, sys
e, argv = os.environ, sys.argv[1:]
keys = ("GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0", "GH_TOKEN")
with open(e["SHIM_LOG"], "a") as f:
    f.write(json.dumps({"argv": argv, "env": {k: e.get(k) for k in keys}}) + "\\n")
if "push" in argv and e.get("SHIM_PUSH") == "skip":
    basic = (e.get("GIT_CONFIG_VALUE_0") or "").split(" ")[-1]
    if basic:
        plain = base64.b64decode(basic).decode().split(":", 1)[1]
        sys.stderr.write("fatal: rejected " + basic + " and " + plain + "\\n")
    sys.exit(1)
sys.exit(subprocess.run([e["SHIM_REAL_GIT"]] + argv).returncode)
"""

# An `update` hook of the remote: it rejects each ref whose name holds the word `refuse-me`.
HOOK = """#!/bin/sh
case "$1" in *refuse-me*) echo "this ref is refused" >&2; exit 1 ;; esac
exit 0
"""


def ref(system, unit, digest=HASH):
    return "refs/ci/pass/%s/%s/%s/r" % (system, unit, digest)


def plan_of(pairs):
    """The plan that holds the (system, unit, hash) of `pairs`, in the form of scope.py."""
    return json.dumps(scope.make_plan(list(pairs), {}), separators=(",", ":"))


class Record(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.remote = os.path.join(self.tmp, "remote.git")
        self.log = os.path.join(self.tmp, "git.log")
        self.lists = os.path.join(self.tmp, "ci-result")
        self.genv = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_SYSTEM=os.devnull,
                         GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid",
                         GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@example.invalid")
        self.git("init", "--quiet", "--bare", self.remote)
        self.rgit("config", "uploadpack.allowfilter", "true")
        self.rgit("config", "uploadpack.allowanysha1inwant", "true")
        tree = self.rgit("mktree", input="")
        # The evidence commit is the head of a branch, as on GitHub. `other` is a commit of a different run.
        self.commit = self.rgit("commit-tree", "-m", "evidence", tree)
        self.other = self.rgit("commit-tree", "-m", "other", tree)
        self.rgit("update-ref", "refs/heads/main", self.commit)
        self.rgit("update-ref", "refs/heads/other", self.other)
        hook = os.path.join(self.remote, "hooks", "update")
        os.makedirs(os.path.dirname(hook), exist_ok=True)
        with open(hook, "w") as f:
            f.write(HOOK)
        os.chmod(hook, 0o755)
        shim_dir = os.path.join(self.tmp, "bin")
        os.mkdir(shim_dir)
        with open(os.path.join(shim_dir, "git"), "w") as f:
            f.write(SHIM)
        os.chmod(os.path.join(shim_dir, "git"), 0o755)
        self.text = script(step(job(workflow(), "record"), "Write the pass records"))
        self.script = os.path.join(self.tmp, "record.py")
        with open(self.script, "w", encoding="utf-8") as f:
            f.write(self.text)
        self.env = dict(self.genv, PATH=shim_dir + os.pathsep + os.environ["PATH"], SHIM_LOG=self.log,
                        SHIM_REAL_GIT=shutil.which("git"), RECORD_REMOTE=self.remote, RECORD_LISTS=self.lists,
                        RECORD_SCOPE="success", RECORD_SCOPE_TEST="success", RECORD_CHECK="success", RECORD_COMMIT=self.commit)
        for name in ("GH_TOKEN", "GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0", "GIT_CONFIG_VALUE_0"):
            self.env.pop(name, None)

    def git(self, *args, **kw):
        return subprocess.run(["git", *args], env=self.genv, check=True, capture_output=True, text=True,
                              **kw).stdout.strip()

    def rgit(self, *args, **kw):
        return self.git("--git-dir", self.remote, *args, **kw)

    def refs(self):
        """{ref name: commit} of the refs below refs/ci/ in the remote."""
        rows = self.rgit("for-each-ref", "--format=%(refname) %(objectname)", "refs/ci/").splitlines()
        return dict(row.split(" ") for row in rows)

    def put(self, name, text):
        """A result list: the file `name`/ci-result.txt in the folder of the lists, as the download makes it."""
        os.makedirs(os.path.join(self.lists, name), exist_ok=True)
        with open(os.path.join(self.lists, name, "ci-result.txt"), "wb") as f:
            f.write(text if isinstance(text, bytes) else text.encode())

    def record(self, pairs, **env):
        """Runs the script of the workflow with the plan of `pairs`. Returns (exit status, stdout and stderr)."""
        full = dict(self.env, RECORD_PLAN=plan_of(pairs))
        full.update(env)
        r = subprocess.run([sys.executable, self.script], env=full, capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def calls(self, word=None):
        if not os.path.exists(self.log):
            return []
        with open(self.log) as f:
            calls = [json.loads(line) for line in f]
        return [c for c in calls if word is None or word in c["argv"]]

    def counts(self, out):
        rows = dict(line.split(": ") for line in out.splitlines()
                    if line.startswith(("records ", "lines dropped")))
        return [int(rows[k]) for k in ("records written", "records present", "records refused", "lines dropped")]

    def test_valid_lines_are_written(self):
        pairs = [("ubuntu", "zygo-core", HASH), ("macos", "premises", HASH), ("windows", "install", OTHER)]
        self.put("ci-result-test-ubuntu-latest-1", "ubuntu zygo-core %s\n" % HASH)
        self.put("ci-result-premises-macos-latest-1", "macos premises %s\n" % HASH)
        self.put("ci-result-install-windows-latest-1", "windows install %s\n" % OTHER)
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [3, 0, 0, 0])
        self.assertNotIn("::warning::", out)
        self.assertEqual(self.refs(), {ref(*p): self.commit for p in pairs})
        # One fetch of the evidence commit and one push with one refspec for each record. No force.
        self.assertEqual(len(self.calls("fetch")), 1)
        self.assertEqual(self.calls("fetch")[0]["argv"][2:],
                         ["fetch", "--depth=1", "--filter=tree:0", "--no-tags", "--quiet", self.remote, self.commit])
        pushes = self.calls("push")
        self.assertEqual(len(pushes), 1)
        self.assertEqual(pushes[0]["argv"][2:5], ["push", "--porcelain", self.remote])
        self.assertEqual(sorted(pushes[0]["argv"][5:]), sorted(self.commit + ":" + ref(*p) for p in pairs))
        self.assertEqual(out.count("record write request: git push, 3 refspecs"), 1)
        self.assertEqual(out.count("record write request"), 1)
        for call in self.calls():
            self.assertNotIn("ls-remote", call["argv"])
            self.assertFalse([a for a in call["argv"] if a in ("--force", "-f", "--atomic") or a.startswith("+")])

    def test_bad_lines_are_dropped(self):
        pairs = [("ubuntu", "zygo-core", HASH), ("ubuntu", "zygo", HASH)]
        bad = ["ubuntu zygo/../x %s" % HASH,          # a unit name with `/`
               "ubuntu zygo-core 0123456789",          # a hash of 10 digits
               "linux zygo-core %s" % HASH,            # an unknown system
               "ubuntu zygo-core %s more" % HASH,      # four fields
               "ubuntu zygo-hooks %s" % HASH,          # a unit that is not in the plan
               "ubuntu zygo-core %s" % OTHER,          # a hash that differs from the plan
               "ubuntu zygo %s\r" % HASH,              # a line with CR
               "macos zygo-core %s" % HASH,            # a system that differs from the plan
               "ubuntu  zygo-core %s" % HASH,          # two spaces
               "ubuntu ZYGO %s" % HASH,                # a capital letter
               "ubuntu zygo-core %s" % HASH.upper()]   # capital hex digits
        self.put("a", "\n".join(bad) + "\nubuntu zygo-core %s\n" % HASH)
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [1, 0, 0, len(bad)])
        self.assertEqual(out.count("::warning::record: a line is dropped"), len(bad))
        self.assertEqual(self.refs(), {ref("ubuntu", "zygo-core"): self.commit})
        self.assertEqual(self.calls("push")[0]["argv"][5:], [self.commit + ":" + ref("ubuntu", "zygo-core")])
        # The text of a dropped line is not printed.
        self.assertNotIn("zygo/../x", out)
        self.assertNotIn("zygo-hooks", out)

    def test_line_cannot_make_a_ref_outside_the_prefix(self):
        pairs = [("ubuntu", "zygo-core", HASH)]
        self.put("a", "ubuntu ../../heads/x %s\nubuntu zygo-core %s/../../../../heads/y\n../heads zygo-core %s\n"
                 % (HASH, HASH, HASH))
        self.put("b", b"ubuntu zygo-core \xff\n")
        self.put("c", "ubuntu zygo-core %s\n" % HASH * 2000)
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [0, 0, 0, 5])
        self.assertEqual(self.calls(), [])
        self.assertEqual(self.rgit("for-each-ref", "--format=%(refname)").split(),
                         ["refs/heads/main", "refs/heads/other"])

    def test_bad_evidence_commit_writes_nothing(self):
        pairs = [("ubuntu", "zygo-core", HASH)]
        self.put("a", "ubuntu zygo-core %s\n" % HASH)
        for commit in ("", "main", self.commit[:39], self.commit + "0", self.commit.upper(), "refs/heads/main",
                       self.commit + "\n"):
            code, out = self.record(pairs, RECORD_COMMIT=commit)
            self.assertEqual(code, 0, out)
            self.assertIn("::warning::record: the evidence commit is not 40 hex digits", out)
            self.assertEqual(self.counts(out), [0, 0, 0, 0])
        self.assertEqual(self.calls(), [])
        self.assertEqual(self.refs(), {})

    def test_more_than_27_lines_writes_nothing(self):
        pairs = [("ubuntu", "crate-%d" % n, HASH) for n in range(28)]
        self.put("a", "".join("%s %s %s\n" % p for p in pairs))
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertIn("::warning::record: 28 lines are more than the limit of 27", out)
        self.assertEqual(self.calls(), [])
        self.assertEqual(self.refs(), {})
        # 27 lines are written.
        self.put("a", "".join("%s %s %s\n" % p for p in pairs[:27]))
        code, out = self.record(pairs)
        self.assertEqual(self.counts(out), [27, 0, 0, 0])
        self.assertEqual(len(self.refs()), 27)

    def test_failed_scope_or_scope_test_writes_nothing(self):
        pairs = [("ubuntu", "zygo-core", HASH)]
        self.put("a", "ubuntu zygo-core %s\n" % HASH)
        for result in ("failure", "cancelled", "skipped", ""):
            for name in ("RECORD_SCOPE", "RECORD_SCOPE_TEST"):
                code, out = self.record(pairs, **{name: result})
                self.assertEqual(code, 0, out)
                self.assertIn("record: scope or scope-test did not pass; no record is written", out)
                self.assertEqual(self.counts(out), [0, 0, 0, 0])
        self.assertEqual(self.calls(), [])
        self.assertEqual(self.refs(), {})

    def test_failed_check_writes_no_record_for_zygo_and_the_others(self):
        pairs = [("ubuntu", "zygo", HASH), ("ubuntu", "zygo-core", HASH), ("macos", "premises", HASH)]
        self.put("a", "ubuntu zygo %s\nubuntu zygo-core %s\n" % (HASH, HASH))
        self.put("b", "macos premises %s\n" % HASH)
        for result in ("failure", "cancelled", ""):
            code, out = self.record(pairs, RECORD_CHECK=result)
            self.assertEqual(code, 0, out)
            self.assertEqual(self.counts(out), [2, 0, 0, 0], out)
            self.assertEqual(self.refs(), {ref("ubuntu", "zygo-core"): self.commit, ref("macos", "premises"): self.commit})
            self.assertIn("no record for zygo", out)
            self.rgit("update-ref", "-d", ref("ubuntu", "zygo-core"))
            self.rgit("update-ref", "-d", ref("macos", "premises"))
        # A check that passed, or that did not start, leaves the record of zygo.
        for result in ("success", "skipped"):
            code, out = self.record(pairs, RECORD_CHECK=result)
            self.assertEqual(self.counts(out), [3, 0, 0, 0], out)
            self.assertIn(ref("ubuntu", "zygo"), self.refs())
            for p in pairs:
                self.rgit("update-ref", "-d", ref(*p))

    def test_no_result_list_writes_nothing(self):
        pairs = [("ubuntu", "zygo-core", HASH)]
        # No folder, then a folder with no file, then an empty file.
        for prepare in (lambda: None, lambda: os.makedirs(self.lists), lambda: self.put("a", "")):
            prepare()
            code, out = self.record(pairs)
            self.assertEqual(code, 0, out)
            self.assertIn("record: no line to write", out)
            self.assertNotIn("::warning::", out)
            self.assertEqual(self.counts(out), [0, 0, 0, 0])
        self.assertEqual(self.calls(), [])

    def test_plan_that_cannot_be_read_writes_nothing(self):
        self.put("a", "ubuntu zygo-core %s\n" % HASH)
        for plan in ("", "{", "[]", '{"ubuntu-latest": {"system": "ubuntu"}}', '{"ubuntu-latest": 1}'):
            code, out = self.record([], RECORD_PLAN=plan)
            self.assertEqual(code, 0, plan + out)
            self.assertIn("::warning::record: the plan cannot be read", out)
        self.assertEqual(self.calls(), [])

    def test_same_line_in_two_lists_gives_one_refspec(self):
        pairs = [("ubuntu", "zygo-core", HASH)]
        self.put("ci-result-test-ubuntu-latest-1", "ubuntu zygo-core %s\n" % HASH)
        self.put("ci-result-test-ubuntu-latest-2", "ubuntu zygo-core %s\n" % HASH)
        code, out = self.record(pairs)
        self.assertEqual(self.counts(out), [1, 0, 0, 0])
        self.assertEqual(len(self.calls("push")[0]["argv"][5:]), 1)

    def test_shard_lists_write_records_only_for_crates_that_passed(self):
        # Shard 2 failed: its crate has no line in a list, so the plan holds it and the run writes no record for it.
        pairs = [("ubuntu", "zygo-core", HASH), ("ubuntu", "zygo-proxy", OTHER)]
        self.put("ci-result-test-1-1", "ubuntu zygo-core %s\n" % HASH)
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [1, 0, 0, 0])
        self.assertEqual(len(self.calls("push")[0]["argv"][5:]), 1)

    def test_existing_ref_is_success(self):
        pairs = [("ubuntu", "zygo-core", HASH), ("ubuntu", "zygo", HASH)]
        self.put("a", "ubuntu zygo-core %s\nubuntu zygo %s\n" % (HASH, HASH))
        # The same evidence commit: the push is up to date.
        self.rgit("update-ref", ref("ubuntu", "zygo-core"), self.commit)
        # A different run wrote the record first, with a different evidence commit. The record stays as it is.
        self.rgit("update-ref", ref("ubuntu", "zygo"), self.other)
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [0, 2, 0, 0])
        self.assertNotIn("::warning::", out)
        self.assertNotIn("::error::", out)
        self.assertEqual(self.refs(), {ref("ubuntu", "zygo-core"): self.commit, ref("ubuntu", "zygo"): self.other})

    def test_rejected_ref_is_a_warning_and_exit_0(self):
        pairs = [("ubuntu", "zygo-core", HASH), ("ubuntu", "refuse-me", HASH), ("macos", "install", HASH)]
        self.put("a", "".join("%s %s %s\n" % p for p in pairs))
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [2, 0, 1, 0])
        self.assertEqual(out.count("::warning::"), 1)
        self.assertIn("::warning::record: %s is not written: [remote rejected]" % ref("ubuntu", "refuse-me"), out)
        self.assertEqual(self.refs(), {ref("ubuntu", "zygo-core"): self.commit, ref("macos", "install"): self.commit})

    def test_failed_push_or_fetch_is_a_warning_and_exit_0(self):
        pairs = [("ubuntu", "zygo-core", HASH), ("macos", "install", HASH)]
        self.put("a", "".join("%s %s %s\n" % p for p in pairs))
        # A remote that does not exist: the fetch fails.
        code, out = self.record(pairs, RECORD_REMOTE=os.path.join(self.tmp, "no-such.git"))
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [0, 0, 2, 0])
        self.assertIn("::warning::record: the fetch of the evidence commit failed", out)
        self.assertEqual(self.calls("push"), [])
        # An evidence commit that the remote does not have.
        code, out = self.record(pairs, RECORD_COMMIT="1" * 40)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [0, 0, 2, 0])
        self.assertEqual(self.calls("push"), [])
        # A push that fails as a whole.
        code, out = self.record(pairs, SHIM_PUSH="skip")
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [0, 0, 2, 0])
        self.assertEqual(out.count("::warning::"), 2)
        self.assertEqual(self.refs(), {})
        # An address of the remote that is empty.
        code, out = self.record(pairs, RECORD_REMOTE="")
        self.assertEqual(code, 0, out)
        self.assertEqual(out.count("::warning::"), 1)

    def test_refused_and_dropped_are_different_counts(self):
        pairs = [("ubuntu", "refuse-me", HASH)]
        self.put("a", "ubuntu refuse-me %s\nubuntu not-in-the-plan %s\n" % (HASH, HASH))
        code, out = self.record(pairs)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [0, 0, 1, 1])

    def test_script_has_no_expression(self):
        self.assertNotIn("${{", self.text)
        self.assertNotIn("}}", self.text)
        # The script exits 0 in each case.
        self.assertTrue(self.text.endswith("sys.exit(0)\n"))
        self.assertEqual(self.text.count("sys.exit("), 1)

    def test_token_is_not_in_a_url_or_the_output(self):
        word = "s3cr3t-word-for-the-test"
        basic = base64.b64encode(("x-access-token:" + word).encode()).decode()
        pairs = [("ubuntu", "zygo-core", HASH)]
        self.put("a", "ubuntu zygo-core %s\n" % HASH)
        code, out = self.record(pairs, GH_TOKEN=word)
        self.assertEqual(code, 0, out)
        self.assertEqual(self.counts(out), [1, 0, 0, 0])
        calls = self.calls()
        self.assertEqual(len(calls), 3)
        for call in calls:
            self.assertFalse([a for a in call["argv"] if word in a or basic in a], call["argv"])
            self.assertEqual(call["env"], {"GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "http.extraheader",
                                           "GIT_CONFIG_VALUE_0": "AUTHORIZATION: basic " + basic,
                                           "GH_TOKEN": None})
        self.assertNotIn(word, out)
        self.assertNotIn(basic, out)
        # Git prints the word and the header value in an error: the script replaces them before it prints.
        os.remove(self.log)
        self.rgit("update-ref", "-d", ref("ubuntu", "zygo-core"))
        code, out = self.record(pairs, GH_TOKEN=word, SHIM_PUSH="skip")
        self.assertEqual(code, 0, out)
        self.assertIn("fatal: rejected *** and ***", out)
        self.assertNotIn(word, out)
        self.assertNotIn(basic, out)
        # With no token, git gets no header.
        os.remove(self.log)
        self.record(pairs)
        for call in self.calls():
            self.assertEqual(set(call["env"].values()), {None})


if __name__ == "__main__":
    unittest.main(verbosity=2)
