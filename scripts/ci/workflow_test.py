#!/usr/bin/env python3
"""Tests for .github/workflows/ci.yml and .github/workflows/release.yml. Run: python3 scripts/ci/workflow_test.py

The tests read the text of the workflow files. The class `Legs` runs the script text of the steps that write a result
list, with a stand-in `cargo`. The tests use bash, jq and Python only, and no network.
The tests of the inline script of the `record` job are in record_test.py."""

import json
import os
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import scope  # noqa: E402

WORKFLOWS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".github", "workflows")
LEGS = ("scope", "scope-test", "fmt", "test-shard", "install", "premises", "cache", "check")
HASH = "0123456789abcdef" * 4

# A `cargo` that is first in PATH. It writes its arguments to STUB_LOG. Its exit status is 1 when the crate after
# `-p` is STUB_FAIL. With STUB_READ it reads its stdin to the end first.
STUB = """#!/bin/sh
echo "$*" >> "$STUB_LOG"
if [ -n "${STUB_READ:-}" ]; then cat > /dev/null; fi
for last in "$@"; do :; done
if [ "$last" = "${STUB_FAIL:-}" ]; then exit 1; fi
exit 0
"""


def workflow(name="ci.yml"):
    with open(os.path.join(WORKFLOWS, name), encoding="utf-8") as f:
        return f.read()


def job(text, name):
    """The text of the job `name`: from its line to the line before the next job, or before the comment above it."""
    lines = text.split("\n")
    start = lines.index("  " + name + ":")
    end = len(lines)
    for i in range(start + 1, len(lines)):
        if re.fullmatch(r"  [A-Za-z0-9_-]+:", lines[i]):
            end = i
            break
    # The comment above the next job is not part of this job.
    while lines[end - 1].startswith("  #"):
        end -= 1
    return "\n".join(lines[start:end]) + "\n"


def job_names(text):
    part = text.split("\njobs:\n", 1)[1]
    return re.findall(r"^  ([A-Za-z0-9_-]+):$", part, re.M)


def step(job_text, name):
    """The text of the step with the name `name`: from its line to the line before the next step."""
    lines = job_text.split("\n")
    starts = [i for i, line in enumerate(lines) if line.strip() == "- name: " + name]
    assert len(starts) == 1, "the job has one step with the name " + name
    indent = len(lines[starts[0]]) - len(lines[starts[0]].lstrip())
    end = len(lines)
    for i in range(starts[0] + 1, len(lines)):
        if lines[i].strip() and len(lines[i]) - len(lines[i].lstrip()) <= indent:
            end = i
            break
    return "\n".join(lines[starts[0]:end]) + "\n"


def script(step_text):
    """The text of the `run` of a step, without its indentation: the file that the runner makes."""
    lines = step_text.split("\n")
    for i, line in enumerate(lines):
        if re.fullmatch(r" *run: \|", line):
            return textwrap.dedent("\n".join(lines[i + 1:])).strip("\n") + "\n"
        m = re.fullmatch(r" *run: (.+)", line)
        if m:
            return m.group(1) + "\n"
    raise AssertionError("the step has no run")


def plan_of(crates):
    """The shard (the `matrix.shard` value of the test job) that holds `crates`, each with the hash HASH."""
    return json.dumps({"id": 1, "crates": [{"name": name, "hash": HASH} for name in crates]}, separators=(",", ":"))


class Legs(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.tmp = tmp.name
        os.mkdir(os.path.join(self.tmp, "bin"))
        stub = os.path.join(self.tmp, "bin", "cargo")
        with open(stub, "w", encoding="utf-8") as f:
            f.write(STUB)
        os.chmod(stub, 0o755)
        self.log = os.path.join(self.tmp, "cargo.log")
        self.list = os.path.join(self.tmp, "ci-result.txt")
        self.summary = os.path.join(self.tmp, "summary")
        self.test_step = step(job(workflow(), "test-shard"), "Test")

    def run_step(self, step_text, **env):
        path = os.path.join(self.tmp, "step.sh")
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(script(step_text))
        full = dict(os.environ, PATH=os.path.join(self.tmp, "bin") + os.pathsep + os.environ["PATH"],
                    STUB_LOG=self.log, CI_RESULT_LIST=self.list, GITHUB_STEP_SUMMARY=self.summary, **env)
        # The runner starts a `shell: bash` step with these options.
        r = subprocess.run(["bash", "--noprofile", "--norc", "-eo", "pipefail", path], env=full, capture_output=True,
                           text=True, stdin=subprocess.DEVNULL, cwd=env.get("WORK"))
        return r.returncode, r.stdout + r.stderr

    def read(self, path, binary=False):
        if not os.path.exists(path):
            return b"" if binary else ""
        with open(path, "rb") as f:
            data = f.read()
        return data if binary else data.decode()

    def test_each_crate_that_passed_gets_a_line(self):
        code, out = self.run_step(self.test_step, SHARD=plan_of(["a", "b-c", "d"]))
        self.assertEqual(code, 0, out)
        self.assertEqual(self.read(self.log).splitlines(),
                         ["test --locked --no-fail-fast -p " + n for n in ("a", "b-c", "d")])
        self.assertEqual(self.read(self.list, True),
                         ("ubuntu a %s\nubuntu b-c %s\nubuntu d %s\n" % (HASH, HASH, HASH)).encode())
        self.assertEqual(self.read(self.summary), "")

    def test_failed_crate_does_not_stop_the_next_crates(self):
        code, out = self.run_step(self.test_step, SHARD=plan_of(["a", "b", "c"]), STUB_FAIL="b")
        # Three calls in the order of the plan; the list holds the first and the third crate; the step fails.
        self.assertEqual(self.read(self.log).splitlines(),
                         ["test --locked --no-fail-fast -p " + n for n in ("a", "b", "c")])
        self.assertEqual(self.read(self.list), "ubuntu a %s\nubuntu c %s\n" % (HASH, HASH))
        self.assertEqual(code, 1, out)
        self.assertIn("::error::cargo test failed for: b", out)
        self.assertIn('"Re-run all jobs"', self.read(self.summary))

    def test_each_crate_fails(self):
        code, _ = self.run_step(self.test_step, SHARD=plan_of(["a"]), STUB_FAIL="a")
        self.assertEqual(code, 1)
        self.assertEqual(self.read(self.list), "")

    def test_plan_that_cannot_be_read_or_holds_no_crate_is_a_failure(self):
        # The job starts only when the plan holds a crate. A step that tests nothing must not pass.
        for plan in ("", "{", "{}", plan_of([]), '{"crates":"x"}'):
            code, out = self.run_step(self.test_step, SHARD=plan)
            self.assertEqual(code, 1, plan)
            self.assertIn("::error::", out)
            self.assertEqual(self.read(self.log), "")
            self.assertEqual(self.read(self.list), "")

    def test_cargo_cannot_read_the_list_of_crates(self):
        code, out = self.run_step(self.test_step, SHARD=plan_of(["a", "b", "c"]), STUB_READ="1")
        self.assertEqual(code, 0, out)
        self.assertEqual(len(self.read(self.log).splitlines()), 3)

    def stub_build(self, fail=False):
        """scripts/build-plugins.sh in a scratch work folder: it writes its arguments to the cargo log."""
        os.makedirs(os.path.join(self.tmp, "work", "scripts"))
        with open(os.path.join(self.tmp, "work", "scripts", "build-plugins.sh"), "w", encoding="utf-8") as f:
            f.write('echo "build-plugins $*" >> "$STUB_LOG"\nexit %d\n' % (1 if fail else 0))

    def test_plugin_unit_is_built_and_tested_in_the_plugin_workspace(self):
        self.stub_build()
        code, out = self.run_step(self.test_step, SHARD=plan_of(["a", "plugin-zygo-x"]), DEFAULT_SET='["b"]',
                                  WORK=os.path.join(self.tmp, "work"))
        self.assertEqual(code, 0, out)
        self.assertEqual(self.read(self.log).splitlines(), [
            "test --locked --no-fail-fast -p a",
            "build-plugins zygo-x",
            "test --manifest-path plugins/Cargo.toml --locked --no-fail-fast -p zygo-x"])
        self.assertEqual(self.read(self.list), "ubuntu a %s\nubuntu plugin-zygo-x %s\n" % (HASH, HASH))

    def test_default_set_is_built_once_before_its_first_crate(self):
        self.stub_build()
        code, out = self.run_step(self.test_step, SHARD=plan_of(["a", "b", "c"]), DEFAULT_SET='["b","c"]',
                                  WORK=os.path.join(self.tmp, "work"))
        self.assertEqual(code, 0, out)
        self.assertEqual(self.read(self.log).splitlines(), [
            "test --locked --no-fail-fast -p a", "build-plugins ", "test --locked --no-fail-fast -p b",
            "test --locked --no-fail-fast -p c"])

    def test_failed_default_set_build_fails_its_crates_only(self):
        self.stub_build(fail=True)
        code, out = self.run_step(self.test_step, SHARD=plan_of(["a", "b", "c"]), DEFAULT_SET='["b","c"]',
                                  WORK=os.path.join(self.tmp, "work"))
        self.assertEqual(code, 1, out)
        # One build try; the crates that need it fail with no cargo call.
        self.assertEqual(self.read(self.log).splitlines(), ["test --locked --no-fail-fast -p a", "build-plugins "])
        self.assertEqual(self.read(self.list), "ubuntu a %s\n" % HASH)
        self.assertIn("::error::cargo test failed for: b c", out)

    def test_test_step_has_the_plan_and_bash(self):
        self.assertIn("        shell: bash\n", self.test_step)
        self.assertIn("          SHARD: ${{ toJSON(matrix.shard) }}\n", self.test_step)
        self.assertIn("          DEFAULT_SET: ${{ needs.scope.outputs.default_set }}\n", self.test_step)
        self.assertIn("          CI_RESULT_LIST: ${{ runner.temp }}/ci-result.txt\n", self.test_step)
        # No expression in the script text: the plan comes in through the environment.
        self.assertNotIn("${{", script(self.test_step))

    def test_result_list_lines_have_three_fields_and_lf(self):
        for name in ("install", "premises"):
            text = step(job(workflow(), name), "Result line")
            self.assertIn("        shell: bash\n", text)
            self.assertIn("          LINE: ${{ fromJSON(needs.scope.outputs.plan)[matrix.os].system }} %s "
                          "${{ fromJSON(needs.scope.outputs.plan)[matrix.os].%s }}\n" % (name, name), text)
            self.assertNotIn("${{", script(text))
            if os.path.exists(self.list):
                os.remove(self.list)
            code, out = self.run_step(text, LINE="macos %s %s" % (name, HASH))
            self.assertEqual(code, 0, out)
            self.assertEqual(self.read(self.list, True), ("macos %s %s\n" % (name, HASH)).encode())

    def test_result_line_needs_each_step_before_it(self):
        # No `if`: the step runs only when each step before it passed. It is the last step before the upload.
        for name in ("install", "premises"):
            text = job(workflow(), name)
            line = step(text, "Result line")
            self.assertNotIn("if:", line)
            self.assertNotIn("continue-on-error", text)
            names = re.findall(r"^      - (?:name: (.+)|uses: (\S+))", text, re.M)
            self.assertEqual([n or u.split("@")[0] for n, u in names][-2:], ["Result line", "Result list"])
        # The steps of the premises job that run the checks stay.
        names = re.findall(r"^      - name: (.+)", job(workflow(), "premises"), re.M)
        self.assertEqual(names, ["Premise scrub tests", "Premise re-scrub tests", "Premise check tests",
                                 "Premise harness tests", "Premise check", "Result line", "Result list"])


class Text(unittest.TestCase):
    def setUp(self):
        self.text = workflow()

    def test_no_paths_filter(self):
        self.assertNotIn("paths:", self.text)
        self.assertNotIn("paths-ignore", self.text)

    def test_triggers(self):
        self.assertIn("\non:\n  push:\n    branches: [main]\n  pull_request:\n  workflow_call:\n", self.text)

    def test_concurrency_group(self):
        self.assertIn("\nconcurrency:\n"
                      "  group: ci-${{ github.workflow }}-${{ github.event.pull_request.number || github.sha }}\n"
                      "  cancel-in-progress: ${{ github.event_name == 'pull_request' }}\n", self.text)

    def test_release_call_and_ci_run_are_in_different_groups(self):
        # In a called workflow, github.workflow is the name of the calling workflow.
        self.assertTrue(self.text.startswith("name: ci\n"))
        self.assertTrue(workflow("release.yml").startswith("name: release\n"))
        self.assertNotIn("concurrency:", workflow("release.yml"))

    def test_jobs(self):
        self.assertEqual(job_names(self.text),
                         ["scope", "scope-test", "fmt", "test-shard", "install", "premises", "cache", "check", "test", "record"])

    def test_test_job_is_the_required_check_over_the_shards(self):
        # The main ruleset requires a check named `test`; a matrix job reports one check per shard, under its own name.
        self.assertIn("  test-shard:\n    name: test ${{ matrix.shard.id }}\n", self.text)
        text = job(self.text, "test")
        self.assertTrue(text.startswith("  test:\n    needs: [test-shard, check]\n    if: always()\n    runs-on: ubuntu-latest\n"))
        self.assertIn("          RESULT: ${{ needs.test-shard.result }}\n", text)
        self.assertIn("          CHECK: ${{ needs.check.result }}\n", text)
        self.assertIn('[ "$RESULT" = success ] || [ "$RESULT" = skipped ]', text)
        self.assertNotIn("actions/checkout@", text)
        self.assertNotIn("github.token", text)
        self.assertNotIn("permissions:", text)
        # The record job waits for the shards through this job.
        self.assertIn(" test,", job(self.text, "record").split("\n")[1])

    def test_test_job_reads_the_shared_cache_and_does_not_save(self):
        text = job(self.text, "test-shard")
        self.assertIn("      - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # v2.9.3\n"
                      "        with:\n          shared-key: test\n          save-if: false\n", text)

    def test_cache_job_builds_the_cache_on_a_push_to_main_only(self):
        text = job(self.text, "cache")
        self.assertTrue(text.startswith("  cache:\n    if: github.event_name == 'push'\n    runs-on: ubuntu-latest\n"))
        self.assertNotIn("needs:", text)
        self.assertNotIn("permissions:", text)
        self.assertNotIn("github.token", text)
        self.assertEqual(text.count("          persist-credentials: false\n"), 1)
        self.assertIn("      - uses: Swatinem/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0 # v2.9.3\n"
                      "        id: cache\n        with:\n          shared-key: test\n", text)
        self.assertNotIn("save-if", text)
        # With a cache for the key, no step builds. With none, the job builds each test target and runs no test.
        cond = "        if: steps.cache.outputs.cache-hit != 'true'\n"
        self.assertEqual(text.count(cond), 2)
        self.assertIn(cond + "        run: sudo apt-get update && sudo apt-get install -y libdbus-1-dev pkg-config\n",
                      text)
        self.assertIn(cond + "        run: cargo test --workspace --locked --no-run\n", text)
        # The cache build and the test step build with the same debug level (the cache key does not hold it).
        self.assertIn("        env:\n          CARGO_PROFILE_DEV_DEBUG: line-tables-only\n" + cond, text)
        self.assertIn("          CARGO_PROFILE_DEV_DEBUG: line-tables-only\n", job(self.text, "test-shard"))
        # The push trigger is for main only, so the job runs for no other branch and for no tag.
        self.assertIn("\non:\n  push:\n    branches: [main]\n", self.text)
        # The record job does not wait for this job.
        self.assertNotIn("cache", job(self.text, "record").split("    steps:\n")[0])

    def test_scope_job_gives_the_plan(self):
        text = job(self.text, "scope")
        self.assertIn("        run: python3 scripts/ci/scope.py plan\n", text)
        self.assertIn("          GH_TOKEN: ${{ github.token }}\n", text)
        self.assertIn("          CI_DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}\n", text)
        for name in ("plan", "test_os", "check_os", "install_os", "premises_os", "default_set", "test_shards"):
            self.assertIn("      %s: ${{ steps.plan.outputs.%s }}\n" % (name, name), text)
        # The job needs no history, and it has no diff base.
        self.assertNotIn("fetch-depth", self.text)
        self.assertNotIn("github.event.before", self.text)
        self.assertNotIn("base_ref", self.text)

    def test_matrix_jobs_skip_an_empty_list(self):
        # An empty matrix is an error, so each job compares its list with the text of an empty JSON list.
        test = job(self.text, "test-shard")
        self.assertIn("    needs: scope\n    if: needs.scope.outputs.test_os != '[]'\n"
                      "    strategy:\n      fail-fast: false\n      matrix:\n"
                      "        shard: ${{ fromJSON(needs.scope.outputs.test_shards) }}\n    runs-on: ubuntu-latest\n", test)
        for name in ("install", "premises"):
            text = job(self.text, name)
            self.assertIn("    needs: scope\n    if: needs.scope.outputs.%s_os != '[]'\n" % name, text)
            self.assertIn("      fail-fast: false\n      matrix:\n"
                          "        os: ${{ fromJSON(needs.scope.outputs.%s_os) }}\n" % name, text)
            self.assertIn("    runs-on: ${{ matrix.os }}\n", text)

    def test_check_job_builds_the_binary_without_features_on_each_system(self):
        text = job(self.text, "check")
        self.assertIn("    needs: scope\n    if: needs.scope.outputs.check_os != '[]'\n", text)
        self.assertIn("      fail-fast: false\n      matrix:\n        os: ${{ fromJSON(needs.scope.outputs.check_os) }}\n",
                      text)
        self.assertIn("    runs-on: ${{ matrix.os }}\n", text)
        # One cargo call, on the native target of the runner, with no feature and no test.
        self.assertEqual(script_lines(text).count("cargo check --locked -p zygo --bin zygo"), 1)
        self.assertEqual(re.findall(r"^ *run: (cargo .*)$", text, re.M), ["cargo check --locked -p zygo --bin zygo"])
        self.assertNotIn("--features", text)
        self.assertNotIn("--all-features", text)
        self.assertNotIn("--target", text)
        self.assertNotIn("cargo test", text)
        self.assertNotIn("persist-credentials: true", text)
        # Linux: libdbus and the shared cache that the test shards read.
        self.assertIn("libdbus-1-dev pkg-config", text)
        self.assertIn("if: runner.os == 'Linux'", text)
        self.assertIn("          shared-key: test\n          save-if: false\n", text)

    def test_test_job_fails_when_check_failed(self):
        # The script of the required check, run with each pair of results of the shards and of the check job.
        text = script(step(job(self.text, "test"), "Shard results"))
        for shards, check, passes in (("success", "success", True), ("skipped", "skipped", True),
                                      ("success", "skipped", True), ("skipped", "success", True),
                                      ("success", "failure", False), ("skipped", "failure", False),
                                      ("success", "cancelled", False), ("failure", "success", False),
                                      ("failure", "failure", False), ("cancelled", "success", False)):
            done = subprocess.run(["bash", "-c", text], env=dict(os.environ, RESULT=shards, CHECK=check),
                                  capture_output=True, text=True)
            self.assertEqual(done.returncode == 0, passes, (shards, check, done.stdout, done.stderr))

    def test_check_job_is_in_the_plan_matrix_not_a_unit(self):
        # The leg gets no result list: the record of the crate zygo is written by the test shard.
        self.assertNotIn("upload-artifact", job(self.text, "check"))

    def test_cargo_tests_run_on_linux_only(self):
        for name in job_names(self.text):
            if name not in ("test-shard", "cache", "fmt", "check"):
                self.assertNotIn("cargo ", script_lines(job(self.text, name)), name)
        # The fmt job runs the format check and no test.
        self.assertNotIn("cargo test", script_lines(job(self.text, "fmt")))
        # The cache job builds the tests and runs none.
        self.assertIn("--no-run", script_lines(job(self.text, "cache")))

    def test_artifact_names_and_retention(self):
        names = {"test-shard": "ci-result-test-${{ matrix.shard.id }}-${{ github.run_attempt }}",
                 "install": "ci-result-install-${{ matrix.os }}-${{ github.run_attempt }}",
                 "premises": "ci-result-premises-${{ matrix.os }}-${{ github.run_attempt }}"}
        for name, artifact in names.items():
            text = step(job(self.text, name), "Result list")
            self.assertIn("        if: always()\n", text)
            self.assertIn("        uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02 ", text)
            self.assertIn("          name: %s\n" % artifact, text)
            self.assertIn("          path: ${{ runner.temp }}/ci-result.txt\n", text)
            self.assertIn("          if-no-files-found: ignore\n", text)
            self.assertIn("          retention-days: 1\n", text)

    def test_failed_leg_summary_line(self):
        text = script(step(job(self.text, "test-shard"), "Test"))
        self.assertIn('"Re-run all jobs"', text)
        self.assertIn("GITHUB_STEP_SUMMARY", text)

    def test_scope_test_runs_each_test_file(self):
        text = job(self.text, "scope-test")
        self.assertIn("        run: python3 -m unittest discover -s scripts/ci -p '*_test.py'\n", text)
        self.assertNotIn("needs:", text)
        self.assertNotIn("if:", text)

    def test_fmt_job_runs_on_each_start_and_is_no_unit(self):
        text = job(self.text, "fmt")
        self.assertTrue(text.startswith("  fmt:\n    runs-on: ubuntu-latest\n    steps:\n"))
        self.assertIn("        run: cargo fmt --all --check\n", text)
        # No plan decides the start of the job, and it gives no result list: the format check is not a unit.
        self.assertNotIn("needs:", text)
        self.assertNotIn("if:", text)
        self.assertNotIn("ci-result", text)
        # The record job does not wait for this job and does not read its result.
        self.assertNotIn("fmt", job(self.text, "record"))

    def test_fmt_job_checks_the_plugin_workspace(self):
        text = job(self.text, "fmt")
        self.assertIn("        run: cargo fmt --all --check\n", text)
        self.assertIn("        run: cargo fmt --manifest-path plugins/Cargo.toml --all --check\n", text)
        self.assertNotIn("needs:", text)
        self.assertNotIn("if:", text)
        self.assertNotIn("ci-result", text)

    def test_no_write_permission_in_the_legs(self):
        self.assertIn("\npermissions:\n  contents: read\njobs:\n", self.text)
        self.assertEqual(self.text.count("contents: write"), 1)
        self.assertNotIn("secrets.", self.text)
        for name in LEGS:
            text = job(self.text, name)
            self.assertNotIn("permissions:", text, name)
            if name != "scope":
                # The scope job holds the read token for the record read. No other leg holds a token.
                self.assertNotIn("github.token", text, name)
            self.assertEqual(text.count("actions/checkout@"), 1, name)
            self.assertEqual(text.count("          persist-credentials: false\n"), 1, name)

    def test_no_ls_remote_and_no_graphql(self):
        for text in (self.text, workflow("release.yml")):
            self.assertNotIn("ls-remote", text)
            self.assertNotIn("graphql", text.lower())

    def test_one_store_on_each_side(self):
        # The read of scope.py, the write of the record job and the deletion of the prune job use the same store.
        self.assertEqual(scope.STORE, "refs")
        record = script(step(job(self.text, "record"), "Write the pass records"))
        self.assertIn('PREFIX = "%s"\n' % scope.RECORD_PREFIX, record)
        self.assertIn('git("push", "--porcelain", remote', record)
        self.assertIn('"/r"', record)
        self.assertIn("SYSTEMS = %s\n" % json.dumps(list(scope.SYSTEMS)).replace("[", "(").replace("]", ")"), record)
        self.assertIn('UNIT = re.compile(r"%s")\n' % scope.UNIT_NAME.pattern, record)
        self.assertIn("- %s\n" % scope.RECORD_PREFIX, workflow("ci-prune.yml"))

    def test_line_limit_covers_the_real_workspace(self):
        # The record job writes nothing for more lines than its limit. A new workspace member needs a higher limit.
        record = script(step(job(self.text, "record"), "Write the pass records"))
        limit = int(re.search(r"^MAX_LINES = (\d+)$", record, re.M).group(1))
        root = os.path.join(WORKFLOWS, "..", "..")
        meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=root, check=True,
                              capture_output=True, text=True).stdout
        members = scope.members_from_metadata(json.loads(meta))
        plugins = [scope.PLUGIN_PREFIX + p for p in scope.plugins_of(root)]
        self.assertTrue(plugins, "plugins/ holds the first-party plugins")
        pairs = scope.record_names(dict.fromkeys(list(members) + list(scope.RESERVED) + plugins, HASH))
        self.assertEqual(len(pairs), limit, "change MAX_LINES of the record job in ci.yml to the number of pairs")


def script_lines(job_text):
    """The text of each `run` of a job."""
    out = []
    lines = job_text.split("\n")
    for i, line in enumerate(lines):
        if re.fullmatch(r" *run: .+", line):
            indent = len(line) - len(line.lstrip())
            out.append(line)
            for more in lines[i + 1:]:
                if more.strip() and len(more) - len(more.lstrip()) <= indent:
                    break
                out.append(more)
    return "\n".join(out)


class RecordJob(unittest.TestCase):
    def setUp(self):
        self.text = job(workflow(), "record")

    def test_if_compares_the_head_repository(self):
        # The job does not start for a pull request from a fork.
        self.assertIn("    if: ${{ always() && (github.event_name != 'pull_request' || "
                      "github.event.pull_request.head.repo.full_name == github.repository) }}\n", self.text)

    def test_needs_permissions_and_no_checkout(self):
        self.assertIn("    needs: [scope, scope-test, test, check, install, premises]\n", self.text)
        self.assertIn("    continue-on-error: true\n    permissions:\n      contents: write\n", self.text)
        self.assertNotIn("actions/checkout", self.text)
        self.assertIn("        uses: actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093 ", self.text)
        # The pattern ends with the attempt number: a list of an earlier attempt is not read.
        self.assertIn("          pattern: ci-result-*-${{ github.run_attempt }}\n", self.text)
        self.assertNotIn("pattern: ci-result-*\n", self.text)
        self.assertNotIn("cache", self.text.split("    steps:\n")[0])
        # One script, inline. The job runs no file of the repository.
        self.assertEqual(len(re.findall(r"^ *run: ", self.text, re.M)), 1)
        self.assertIn("        shell: python3 {0}\n", self.text)

    def test_inputs_come_in_through_the_environment(self):
        text = step(self.text, "Write the pass records")
        for line in ("GH_TOKEN: ${{ github.token }}",
                     "RECORD_REMOTE: ${{ github.server_url }}/${{ github.repository }}",
                     "RECORD_PLAN: ${{ needs.scope.outputs.plan }}",
                     "RECORD_SCOPE: ${{ needs.scope.result }}",
                     "RECORD_SCOPE_TEST: ${{ needs.scope-test.result }}",
                     "RECORD_CHECK: ${{ needs.check.result }}",
                     "RECORD_COMMIT: ${{ github.event.pull_request.head.sha || github.sha }}",
                     "RECORD_LISTS: ${{ runner.temp }}/ci-result"):
            self.assertIn("          " + line + "\n", text)
        self.assertIn("          path: ${{ runner.temp }}/ci-result\n", self.text)
        self.assertNotIn("${{", script(text))


class Release(unittest.TestCase):
    def setUp(self):
        self.text = workflow("release.yml")

    def test_ci_job_calls_ci_yml(self):
        self.assertEqual(job_names(self.text), ["ci", "marketplace", "build", "publish"])
        self.assertEqual(job(self.text, "ci"), "  ci:\n    uses: ./.github/workflows/ci.yml\n"
                                               "    permissions:\n      contents: write\n")

    def test_ci_job_permission_follows_the_store(self):
        # With the ref store, the record job of the called workflow needs the write permission.
        self.assertEqual(scope.STORE, "refs")
        self.assertIn("      contents: write\n", job(self.text, "ci"))
        self.assertIn("\npermissions:\n  contents: read\n", self.text)

    def test_job_order_ci_marketplace_build_publish(self):
        # MK§6.4: `ci`, then `marketplace` (publish, tag, pin), then `build` with the pin, then `publish`.
        self.assertTrue(job(self.text, "marketplace").startswith(
            "  marketplace:\n    needs: ci\n    runs-on: ubuntu-latest\n    permissions:\n      contents: read\n"))
        # No `if`: `build` runs only when `marketplace` succeeded (a failed publish stops the release, D17).
        self.assertTrue(job(self.text, "build").startswith("  build:\n    needs: marketplace\n    strategy:\n"))
        self.assertIn("    needs: build\n", job(self.text, "publish"))
        self.assertIn("    if: ${{ !cancelled() && needs.build.result == 'success' }}\n", job(self.text, "publish"))
        self.assertNotIn("plugins", job_names(self.text))

    def test_marketplace_job_builds_publishes_and_uploads_the_pin(self):
        market = job(self.text, "marketplace")
        self.assertLess(market.index("- name: Tag matches the crate version"), market.index("- name: Build the marketplace tree"))
        self.assertLess(market.index("- name: Build the marketplace tree"), market.index("- name: Publish and tag the marketplace"))
        self.assertEqual(script(step(market, "Build the marketplace tree")), "sh scripts/build-marketplace.sh\n")
        self.assertEqual(script(step(market, "Fetch crates")), "cargo fetch --locked\n")
        publish = step(market, "Publish and tag the marketplace")
        self.assertIn('sh scripts/publish-marketplace.sh "$GITHUB_REF_NAME"\n', script(publish))
        self.assertIn("          ZYGO_MARKETPLACE_DEPLOY_KEY: ${{ secrets.ZYGO_MARKETPLACE_DEPLOY_KEY }}\n", publish)
        self.assertIn("          name: marketplace-pin\n          path: marketplace-pin.toml\n", market)
        self.assertIn("          if-no-files-found: error\n", market)
        self.assertIn("          persist-credentials: false\n", market)

    def test_one_secret_and_no_act101_token(self):
        # MK§6.4: the release holds the deploy key and no other secret; `ACT101_TOKEN` is not read.
        self.assertNotIn("ACT101_TOKEN", self.text)
        self.assertNotIn("act101-ai/act101", self.text)
        self.assertEqual(re.findall(r"secrets\.([A-Z0-9_]+)", self.text), ["ZYGO_MARKETPLACE_DEPLOY_KEY"])
        self.assertNotIn("plugins-wasm", self.text)

    def test_independent_marketplace_tags_do_not_trigger_binary_release(self):
        # D12: release.yml triggers on binary `v*` tags only; `marketplace-v*` tags publish independently.
        self.assertIn("tags: ['v*']\n", self.text)
        self.assertNotIn("tags: ['marketplace-", self.text)

    def test_tag_version_check_runs_in_the_marketplace_job_with_the_crate_version(self):
        run = script(step(job(self.text, "marketplace"), "Tag matches the crate version"))
        root = os.path.join(WORKFLOWS, "..", "..")
        version = subprocess.run(["bash", "-c", run], cwd=root, env=dict(os.environ, GITHUB_REF_NAME="v0.0.0-x"),
                                 capture_output=True, text=True)
        self.assertEqual(version.returncode, 1, run)
        self.assertIn("does not match Cargo.toml version", version.stdout)
        with open(os.path.join(root, "Cargo.toml"), encoding="utf-8") as f:
            current = re.search(r'^version *= *"([^"]+)"', f.read().split("[workspace.package]", 1)[1], re.M).group(1)
        ok = subprocess.run(["bash", "-c", run], cwd=root, env=dict(os.environ, GITHUB_REF_NAME="v" + current))
        self.assertEqual(ok.returncode, 0, run)
        self.assertNotIn("Tag matches the crate version", job(self.text, "build"))

    def test_build_takes_the_pin(self):
        build = job(self.text, "build")
        download = build[build.index("      - uses: actions/download-artifact@"):]
        self.assertTrue(download.startswith(
            "      - uses: actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093 # v4.3.0\n"
            "        with:\n          name: marketplace-pin\n          path: marketplace-pin\n"), download)
        cargo = step(build, "Build")
        self.assertIn("          ZYGO_MARKETPLACE_PIN: ${{ github.workspace }}/marketplace-pin/marketplace-pin.toml\n", cargo)
        self.assertIn("          ZYGO_REQUIRE_PIN: '1'\n", cargo)
        self.assertLess(build.index("name: marketplace-pin"), build.index("- name: Build\n"))

    def test_publish_counts_seven_files_and_attaches_the_pin(self):
        publish = job(self.text, "publish")
        self.assertIn("          name: marketplace-pin\n", publish)
        run = script(step(publish, "Checksums and release"))
        self.assertIn("set -- zygo-* marketplace-pin.toml\n", run)
        self.assertIn('[ "$count" -ne 7 ]', run)
        self.assertIn('gh release create "$GITHUB_REF_NAME" zygo-* marketplace-pin.toml SHA256SUMS VERSION ', run)

    def test_publish_refuses_a_wrong_count_of_files(self):
        run = script(step(job(self.text, "publish"), "Checksums and release"))
        with tempfile.TemporaryDirectory() as work:
            for name in ("zygo-a", "zygo-b", "zygo-c", "zygo-d", "zygo-e", "zygo-f"):
                open(os.path.join(work, name), "w").close()
            # six binaries and no pin file: refused with the count
            bad = subprocess.run(["bash", "-c", run], cwd=work, capture_output=True, text=True)
            self.assertEqual(bad.returncode, 1, bad.stdout + bad.stderr)
            self.assertIn("expected 7 assets", bad.stdout)

    def test_release_repository_check_finds_the_constant(self):
        # The step reads the source file that holds RELEASE_REPO; a move of the constant must move the step (v0.5.1).
        run = script(step(job(self.text, "build"), "Release repository matches the binary"))
        run = run.replace("${{ github.repository }}", "act101-ai/zygo")
        root = os.path.join(WORKFLOWS, "..", "..")
        self.assertEqual(subprocess.run(["bash", "-c", run], cwd=root).returncode, 0, run)

    def test_no_other_job_changed(self):
        publish = job(self.text, "publish")
        self.assertIn("    needs: build\n", publish)
        self.assertIn("    permissions:\n      contents: write\n", publish)
        self.assertIn("\non:\n  push:\n    tags: ['v*']\n", self.text)


if __name__ == "__main__":
    unittest.main(verbosity=2)
