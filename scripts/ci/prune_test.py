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
# `skip` = the push does not run, the exit status is 1, and stderr gets the value of the header and the word in it.
# SHIM_ROW: a line that the stand-in adds to the output of each `for-each-ref`.
SHIM = """#!/usr/bin/env python3
import base64, json, os, subprocess, sys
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
        basic = (e.get("GIT_CONFIG_VALUE_0") or "").split(" ")[-1]
        if basic:
            plain = base64.b64decode(basic).decode().split(":", 1)[1]
            sys.stderr.write("fatal: rejected " + basic + " and " + plain + "\\n")
        sys.exit(1)
    code = subprocess.run(real + argv).returncode
    sys.exit(1 if e.get("SHIM_PUSH") == "after" else code)
if "for-each-ref" in argv and e.get("SHIM_ROW"):
    r = subprocess.run(real + argv, capture_output=True, text=True)
    sys.stdout.write(r.stdout + e["SHIM_ROW"] + "\\n")
    sys.stderr.write(r.stderr)
    sys.exit(r.returncode)
sys.exit(subprocess.run(real + argv).returncode)
"""

DAYS_LINE = "PRUNE_DAYS: ${{ github.event_name == 'schedule' && '14' || inputs.days }}"
PREFIX_LINE = "PRUNE_PREFIX: ${{ github.event_name == 'schedule' && 'refs/ci/pass/' || inputs.prefix }}"
IF_LINE = "    if: github.ref == format('refs/heads/{0}', github.event.repository.default_branch)"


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
        self.blob = self.rgit("hash-object", "-w", "--stdin", input="text\n")
        self.full_tree = self.rgit("mktree", input="100644 blob %s\tf\n" % self.blob)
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

    def tag(self, target):
        """An annotated tag object in the remote that points to `target`. No ref below refs/tags/ stays."""
        self.rgit("tag", "-a", "-m", "t", "scratch", target)
        name = self.rgit("rev-parse", "refs/tags/scratch")
        self.rgit("update-ref", "-d", "refs/tags/scratch")
        return name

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

    def test_bad_prefix_stops(self):
        self.put({ref("ubuntu", "a"): self.old, "refs/ci/other/x": self.old, "refs/heads/main": self.old})
        before = self.refs()
        for bad in ("refs/ci/other/", "refs/ci/", "refs/heads/", "refs/ci/pass", "refs/ci/pass/ubuntu/", ""):
            code, out = self.prune(prefix=bad)
            self.assertEqual(code, 1, bad)
            self.assertIn("::error::", out)
        for bad in ("0", "", "x", "-1", "1.5", "3651", "00014", "9" * 5000):
            code, out = self.prune(days=bad)
            self.assertEqual(code, 1, bad[:20])
            self.assertIn("::error::ci-prune: the number of days", out)
            self.assertNotIn("Traceback", out)
        self.assertEqual(self.calls(), [])  # no git call, so no deletion
        self.assertEqual(self.refs(), before)

    def check_workflow(self, text):
        self.assertRegex(text, r"(?m)^name: ci-prune$")
        self.assertEqual(re.findall(r"(?m)^([A-Za-z0-9_-]+):", text), ["name", "on", "concurrency", "permissions", "jobs"])
        self.assertEqual(len(re.findall(r"(?m)^  schedule:\n    - cron: '\d{1,2} \d{1,2} \* \* \*'$", text)), 1)
        self.assertEqual(text.count("cron:"), 1)
        self.assertRegex(text, r"(?m)^  workflow_dispatch:\n    inputs:\n      days:\n(        .*\n)*?        type: number\n        default: 14$")
        self.assertRegex(text, r"(?m)^      prefix:\n(        .*\n)*?        type: choice\n        options:\n"
                               r"          - refs/ci/pass/\n          - refs/ci/probe/\n        default: refs/ci/pass/$")
        self.assertNotRegex(text, r"(?m)^  (push|pull_request|pull_request_target|workflow_call|workflow_run):")
        self.assertRegex(text, r"(?m)^concurrency:\n  group: ci-prune\n  cancel-in-progress: false$")
        self.assertRegex(text, r"(?m)^permissions: \{\}$")
        jobs = text.split("\njobs:\n")[1]
        self.assertEqual(re.findall(r"(?m)^  ([^ #].*)$", jobs), ["prune:"])  # one job
        self.assertEqual(re.findall(r"(?m)^    ([^ #:]+):", jobs), ["if", "runs-on", "permissions", "steps"])
        self.assertIn("\n" + IF_LINE + "\n", "\n" + jobs)
        self.assertEqual(len(re.findall(r"(?m)^ *(- )?if:", text)), 1)  # no other condition
        self.assertRegex(jobs, r"(?m)^    runs-on: ubuntu-latest$")
        self.assertRegex(jobs, r"(?m)^    permissions:\n      contents: write$")
        self.assertEqual(re.findall(r"(?m)^ *[a-z-]+: write$", text), ["      contents: write"])
        self.assertEqual(len(re.findall(r"(?m)^      - ", jobs)), 1)  # one step
        self.assertEqual(re.findall(r"(?m)^      (?:- |  )([^ #:]+):", jobs), ["name", "shell", "env", "run"])
        self.assertNotIn("uses:", text)  # no checkout and no other action
        self.assertEqual(text.count(" run: "), 1)
        self.assertEqual(len(re.findall(r"(?m)^ *env:", text)), 1)  # the `env` of the step only
        self.assertRegex(jobs, r"(?m)^        shell: python3 \{0\}$")
        lines = ["GH_TOKEN: ${{ github.token }}", "PRUNE_REMOTE: ${{ github.server_url }}/${{ github.repository }}",
                 PREFIX_LINE, DAYS_LINE]
        self.assertEqual(re.findall(r"(?m)^          ([A-Z_]+: .*)$", jobs.split("        run: |\n")[0]), lines)

    def test_workflow_text(self):
        text = workflow_text()
        script = script_text()
        self.check_workflow(text)
        self.assertNotIn("${{", script)
        for word in ("ls-remote", "graphql", "--depth"):
            self.assertNotIn(word, script.lower())
        compile(script, "ci-prune.yml", "exec")

    def test_workflow_text_refuses_a_change(self):
        text = workflow_text()
        step = "      - name: Delete old records\n"
        changes = {
            "a top-level env": ("permissions: {}\n", "permissions: {}\nenv:\n  A: b\n"),
            "a job env": ("    runs-on: ubuntu-latest\n", "    runs-on: ubuntu-latest\n    env:\n      A: b\n"),
            "a second job": ("    steps:\n", "    steps:\n      - run: echo\n  other:\n    runs-on: ubuntu-latest\n    steps:\n"),
            "a second step": (step, "      - name: First\n        shell: bash\n        run: echo\n" + step),
            "a uses": (step, "      - uses: actions/checkout@v4\n" + step),
            "no job condition": (IF_LINE + "\n", ""),
            "a different job condition": (IF_LINE, "    if: github.ref == 'refs/heads/main' || true"),
            "a longer job condition": (IF_LINE, IF_LINE + " || github.event_name == 'workflow_dispatch'"),
            "a step condition": (step, step + "        if: always()\n"),
            "the old days line": (DAYS_LINE, "PRUNE_DAYS: ${{ inputs.days || 14 }}"),
            "the old prefix line": (PREFIX_LINE, "PRUNE_PREFIX: ${{ inputs.prefix || 'refs/ci/pass/' }}"),
        }
        for name, (old, new) in changes.items():
            with self.subTest(change=name):
                self.assertEqual(text.count(old), 1)
                with self.assertRaises(AssertionError):
                    self.check_workflow(text.replace(old, new))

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

    def test_list_fetch_has_no_tags_and_no_depth(self):
        self.put({ref("ubuntu", "a"): self.old})
        code, out = self.prune()
        self.assertEqual(code, 0, out)
        fetch = self.calls("fetch")
        self.assertEqual(len(fetch), 1)
        self.assertIn("--no-tags", fetch[0]["argv"])
        self.assertEqual([a for a in fetch[0]["argv"] if "depth" in a or "shallow" in a], [])

    def test_age_limit_is_the_default_days(self):
        self.put({ref("ubuntu", "a"): self.commit(14 + 60 / 86400), ref("ubuntu", "b"): self.commit(14 - 60 / 86400)})
        code, out = self.prune()
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), {ref("ubuntu", "b")})

    def test_upper_bound_of_days(self):
        self.put({ref("ubuntu", "a"): self.old})
        code, out = self.prune(days="3651")
        self.assertEqual(code, 1, out)
        self.assertIn("::error::", out)
        self.assertEqual(self.calls(), [])
        code, out = self.prune(days="3650")
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), {ref("ubuntu", "a")})
        self.assertEqual(self.calls("push"), [])

    def test_name_outside_the_prefix_is_not_pushed(self):
        self.put({ref("ubuntu", "a"): self.old, "refs/heads/main": self.old})
        row = "refs/heads/main %d" % (time.time() - 20 * 86400)
        code, out = self.prune(SHIM_ROW=row)
        self.assertEqual(code, 0, out)
        push = self.calls("push")
        self.assertEqual(len(push), 1)
        self.assertIn(ref("ubuntu", "a"), push[0]["argv"])
        self.assertEqual([a for a in push[0]["argv"] if a.startswith("refs/") and not a.startswith(PASS)], [])
        self.assertEqual(self.rgit("rev-parse", "refs/heads/main"), self.old)

    def not_a_commit(self, target):
        """One ref to `target` beside one old and one new commit ref: the old ref goes, the other two stay."""
        odd = PASS + "ubuntu/odd/" + HASH + "/r"
        self.put({ref("ubuntu", "a"): self.old, ref("ubuntu", "b"): self.new, odd: target})
        code, out = self.prune()
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), {ref("ubuntu", "b"), odd})
        for line in ("refs found: 3", "refs deleted: 1", "refs kept: 2"):
            self.assertIn(line, out.splitlines())
        self.assertEqual(len(self.calls("push")), 1)
        return out

    def test_tree_ref_does_not_stop_the_deletion(self):
        out = self.not_a_commit(self.full_tree)
        self.assertEqual([l for l in out.splitlines() if l.startswith("::warning::")],
                         ["::warning::ci-prune: 1 refs have a target with no commit date; they are kept"])
        self.assertNotIn("::error::", out)

    def test_blob_ref_does_not_stop_the_deletion(self):
        out = self.not_a_commit(self.blob)
        self.assertEqual(len([l for l in out.splitlines() if l.startswith("::warning::")]), 1)

    def test_tag_ref_does_not_stop_the_deletion(self):
        out = self.not_a_commit(self.tag(self.new))  # a tag of a new commit stays, and it has a date
        self.assertNotIn("::warning::", out)

    def test_tag_has_the_date_of_its_commit(self):
        names = [PASS + "ubuntu/t%d/" % i + HASH + "/r" for i in range(4)]
        self.put({names[0]: self.tag(self.old), names[1]: self.tag(self.new), names[2]: self.tag(self.full_tree),
                  names[3]: self.blob})
        code, out = self.prune()
        self.assertEqual(code, 0, out)
        self.assertEqual(self.refs(), set(names[1:]))
        for line in ("refs found: 4", "refs deleted: 1", "refs kept: 3",
                     "::warning::ci-prune: 2 refs have a target with no commit date; they are kept"):
            self.assertIn(line, out.splitlines())
        self.assertEqual(out.count("::warning::"), 1)
        fetch = self.calls("fetch")  # the tag of a tree makes the fetch with the filter fail: one more fetch, no filter
        self.assertEqual(len(fetch), 2)
        self.assertIn("--filter=tree:0", fetch[0]["argv"])
        self.assertIn("--no-filter", fetch[1]["argv"])
        self.assertIn("--no-tags", fetch[1]["argv"])
        self.assertEqual([a for a in fetch[1]["argv"] if "depth" in a or "shallow" in a], [])

    def test_list_failure_with_a_tree_ref_is_exit_1(self):
        self.put({ref("ubuntu", "a"): self.old})
        code, out = self.prune(PRUNE_REMOTE=os.path.join(self.tmp, "none.git"))
        self.assertEqual(code, 1, out)
        self.assertIn("::error::ci-prune: the list failed", out)
        self.assertEqual(self.calls("push"), [])
        self.assertEqual(self.refs(), {ref("ubuntu", "a")})

    def test_rejected_pushes_stop_after_one_batch(self):
        names = {ref("ubuntu", "u%04d" % i): self.old for i in range(1001)}
        self.put(names)
        code, out = self.prune(SHIM_PUSH="skip")
        self.assertEqual(code, 1, out)
        self.assertEqual(len(self.calls("push")), 1)
        self.assertEqual(self.refs(), set(names))
        for line in ("refs found: 1001", "refs deleted: 0", "refs kept: 1001"):
            self.assertIn(line, out.splitlines())
        self.assertIn("::error::ci-prune: 1001 refs are not deleted", out)

    def test_partial_failure_goes_to_the_next_batch(self):
        names = {ref("ubuntu", "u%04d" % i): self.old for i in range(501)}
        self.put(names)
        gone = os.path.join(self.tmp, "gone")
        with open(gone, "w") as f:
            f.write(ref("ubuntu", "u0000") + "\n")
        code, out = self.prune(SHIM_GONE=gone, SHIM_PUSH="skip")
        self.assertEqual(code, 1, out)
        self.assertEqual(len(self.calls("push")), 2)
        self.assertIn("refs deleted: 1", out.splitlines())
        self.assertIn("::error::ci-prune: 500 refs are not deleted", out)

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

    def test_output_of_a_failed_push_is_redacted(self):
        word = "prune-check-0002"
        basic = base64.b64encode(("x-access-token:" + word).encode()).decode()
        self.put({ref("ubuntu", "a"): self.old})
        code, out = self.prune(GH_TOKEN=word, SHIM_PUSH="skip")  # the stand-in prints both forms on stderr
        self.assertEqual(code, 1, out)
        self.assertIn("fatal: rejected *** and ***", out)
        self.assertNotIn(word, out)
        self.assertNotIn(basic, out)


if __name__ == "__main__":
    unittest.main(verbosity=2)
