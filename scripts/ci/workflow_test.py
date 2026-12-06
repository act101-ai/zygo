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
LEGS = ("scope", "scope-test", "fmt", "test", "install", "premises", "cache")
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
    """A plan with `crates` on ubuntu, and with install and premises on each system that has them."""
    plan = scope.make_plan([("ubuntu", name, HASH) for name in crates], {})
    return json.dumps(plan, separators=(",", ":"))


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
        self.test_step = step(job(workflow(), "test"), "Test")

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
        code, out = self.run_step(self.test_step, PLAN=plan_of(["a", "b-c", "d"]))
        self.assertEqual(code, 0, out)
        self.assertEqual(self.read(self.log).splitlines(),
                         ["test --locked --no-fail-fast -p " + n for n in ("a", "b-c", "d")])
        self.assertEqual(self.read(self.list, True),
                         ("ubuntu a %s\nubuntu b-c %s\nubuntu d %s\n" % (HASH, HASH, HASH)).encode())
        self.assertEqual(self.read(self.summary), "")

    def test_failed_crate_does_not_stop_the_next_crates(self):
        code, out = self.run_step(self.test_step, PLAN=plan_of(["a", "b", "c"]), STUB_FAIL="b")
        # Three calls in the order of the plan; the list holds the first and the third crate; the step fails.
        self.assertEqual(self.read(self.log).splitlines(),
                         ["test --locked --no-fail-fast -p " + n for n in ("a", "b", "c")])
        self.assertEqual(self.read(self.list), "ubuntu a %s\nubuntu c %s\n" % (HASH, HASH))
        self.assertEqual(code, 1, out)
        self.assertIn("::error::cargo test failed for: b", out)
        self.assertIn('"Re-run all jobs"', self.read(self.summary))

    def test_each_crate_fails(self):
        code, _ = self.run_step(self.test_step, PLAN=plan_of(["a"]), STUB_FAIL="a")
        self.assertEqual(code, 1)
        self.assertEqual(self.read(self.list), "")

    def test_plan_that_cannot_be_read_or_holds_no_crate_is_a_failure(self):
        # The job starts only when the plan holds a crate. A step that tests nothing must not pass.
        for plan in ("", "{", "{}", plan_of([]), '{"ubuntu-latest":{"crates":"x"}}'):
            code, out = self.run_step(self.test_step, PLAN=plan)
            self.assertEqual(code, 1, plan)
            self.assertIn("::error::", out)
            self.assertEqual(self.read(self.log), "")
            self.assertEqual(self.read(self.list), "")

    def test_cargo_cannot_read_the_list_of_crates(self):
        code, out = self.run_step(self.test_step, PLAN=plan_of(["a", "b", "c"]), STUB_READ="1")
        self.assertEqual(code, 0, out)
        self.assertEqual(len(self.read(self.log).splitlines()), 3)

    def stub_build(self, fail=False):
        """scripts/build-plugins.sh in a scratch work folder: it writes its arguments to the cargo log."""
        os.makedirs(os.path.join(self.tmp, "work", "scripts"))
        with open(os.path.join(self.tmp, "work", "scripts", "build-plugins.sh"), "w", encoding="utf-8") as f:
            f.write('echo "build-plugins $*" >> "$STUB_LOG"\nexit %d\n' % (1 if fail else 0))

    def test_plugin_unit_is_built_and_tested_in_the_plugin_workspace(self):
        self.stub_build()
        code, out = self.run_step(self.test_step, PLAN=plan_of(["a", "plugin-zygo-x"]), DEFAULT_SET='["b"]',
                                  WORK=os.path.join(self.tmp, "work"))
        self.assertEqual(code, 0, out)
        self.assertEqual(self.read(self.log).splitlines(), [
            "test --locked --no-fail-fast -p a",
            "build-plugins zygo-x",
            "test --manifest-path plugins/Cargo.toml --locked --no-fail-fast -p zygo-x"])
        self.assertEqual(self.read(self.list), "ubuntu a %s\nubuntu plugin-zygo-x %s\n" % (HASH, HASH))

    def test_default_set_is_built_once_before_its_first_crate(self):
        self.stub_build()
        code, out = self.run_step(self.test_step, PLAN=plan_of(["a", "b", "c"]), DEFAULT_SET='["b","c"]',
                                  WORK=os.path.join(self.tmp, "work"))
        self.assertEqual(code, 0, out)
        self.assertEqual(self.read(self.log).splitlines(), [
            "test --locked --no-fail-fast -p a", "build-plugins ", "test --locked --no-fail-fast -p b",
            "test --locked --no-fail-fast -p c"])

    def test_failed_default_set_build_fails_its_crates_only(self):
        self.stub_build(fail=True)
        code, out = self.run_step(self.test_step, PLAN=plan_of(["a", "b", "c"]), DEFAULT_SET='["b","c"]',
                                  WORK=os.path.join(self.tmp, "work"))
        self.assertEqual(code, 1, out)
        # One build try; the crates that need it fail with no cargo call.
        self.assertEqual(self.read(self.log).splitlines(), ["test --locked --no-fail-fast -p a", "build-plugins "])
        self.assertEqual(self.read(self.list), "ubuntu a %s\n" % HASH)
        self.assertIn("::error::cargo test failed for: b c", out)

    def test_test_step_has_the_plan_and_bash(self):
        self.assertIn("        shell: bash\n", self.test_step)
        self.assertIn("          PLAN: ${{ needs.scope.outputs.plan }}\n", self.test_step)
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
                         ["scope", "scope-test", "fmt", "test", "install", "premises", "cache", "record"])

    def test_test_job_reads_the_shared_cache_and_does_not_save(self):
        text = job(self.text, "test")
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
        self.assertIn("          CARGO_PROFILE_DEV_DEBUG: line-tables-only\n", job(self.text, "test"))
        # The push trigger is for main only, so the job runs for no other branch and for no tag.
        self.assertIn("\non:\n  push:\n    branches: [main]\n", self.text)
        # The record job does not wait for this job.
        self.assertNotIn("cache", job(self.text, "record").split("    steps:\n")[0])

    def test_scope_job_gives_the_plan(self):
        text = job(self.text, "scope")
        self.assertIn("        run: python3 scripts/ci/scope.py plan\n", text)
        self.assertIn("          GH_TOKEN: ${{ github.token }}\n", text)
        self.assertIn("          CI_DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}\n", text)
        for name in ("plan", "test_os", "install_os", "premises_os", "default_set"):
            self.assertIn("      %s: ${{ steps.plan.outputs.%s }}\n" % (name, name), text)
        # The job needs no history, and it has no diff base.
        self.assertNotIn("fetch-depth", self.text)
        self.assertNotIn("github.event.before", self.text)
        self.assertNotIn("base_ref", self.text)

    def test_matrix_jobs_skip_an_empty_list(self):
        # An empty matrix is an error, so each job compares its list with the text of an empty JSON list.
        test = job(self.text, "test")
        self.assertIn("    needs: scope\n    if: needs.scope.outputs.test_os != '[]'\n    runs-on: ubuntu-latest\n", test)
        self.assertNotIn("matrix", test)
        for name in ("install", "premises"):
            text = job(self.text, name)
            self.assertIn("    needs: scope\n    if: needs.scope.outputs.%s_os != '[]'\n" % name, text)
            self.assertIn("      fail-fast: false\n      matrix:\n"
                          "        os: ${{ fromJSON(needs.scope.outputs.%s_os) }}\n" % name, text)
            self.assertIn("    runs-on: ${{ matrix.os }}\n", text)

    def test_cargo_tests_run_on_linux_only(self):
        for name in job_names(self.text):
            if name not in ("test", "cache", "fmt"):
                self.assertNotIn("cargo ", script_lines(job(self.text, name)), name)
        # The fmt job runs the format check and no test.
        self.assertNotIn("cargo test", script_lines(job(self.text, "fmt")))
        # The cache job builds the tests and runs none.
        self.assertIn("--no-run", script_lines(job(self.text, "cache")))

    def test_artifact_names_and_retention(self):
        names = {"test": "ci-result-test-ubuntu-latest-${{ github.run_attempt }}",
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
        text = script(step(job(self.text, "test"), "Test"))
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
        self.assertIn("    needs: [scope, scope-test, test, install, premises]\n", self.text)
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
                     "RECORD_COMMIT: ${{ github.event.pull_request.head.sha || github.sha }}",
                     "RECORD_LISTS: ${{ runner.temp }}/ci-result"):
            self.assertIn("          " + line + "\n", text)
        self.assertIn("          path: ${{ runner.temp }}/ci-result\n", self.text)
        self.assertNotIn("${{", script(text))


class Release(unittest.TestCase):
    def setUp(self):
        self.text = workflow("release.yml")

    def test_ci_job_calls_ci_yml(self):
        self.assertEqual(job_names(self.text), ["ci", "plugins", "build", "publish"])
        self.assertEqual(job(self.text, "ci"), "  ci:\n    uses: ./.github/workflows/ci.yml\n"
                                               "    permissions:\n      contents: write\n")

    def test_ci_job_permission_follows_the_store(self):
        # With the ref store, the record job of the called workflow needs the write permission.
        self.assertEqual(scope.STORE, "refs")
        self.assertIn("      contents: write\n", job(self.text, "ci"))
        self.assertIn("\npermissions:\n  contents: read\n", self.text)

    def test_build_needs_ci_and_runs_whatever_the_plugins_result(self):
        # results.md, result.p3 = yes: skipped jobs in the called workflow give the result `success`. PH§13: a failed
        # publish of the plugins blocks the pin, not the build, so `build` waits for `plugins` and reads only `ci`.
        self.assertTrue(job(self.text, "build").startswith(
            "  build:\n    needs: [ci, plugins]\n"
            "    if: ${{ !cancelled() && needs.ci.result == 'success' }}\n    strategy:\n"))
        self.assertIn("    if: ${{ !cancelled() && needs.build.result == 'success' }}\n", job(self.text, "publish"))

    def test_plugins_job_builds_the_wasm_files_and_opens_the_act101_change_before_the_build(self):
        # PH§6.10 steps 1 and 2 (D23); the pin (step 3) is not part of the workflow.
        plugins = job(self.text, "plugins")
        self.assertTrue(plugins.startswith("  plugins:\n    needs: ci\n    runs-on: ubuntu-latest\n"
                                           "    permissions:\n      contents: read\n"), plugins)
        self.assertLess(job_names(self.text).index("plugins"), job_names(self.text).index("build"))
        self.assertEqual(script(step(plugins, "Build plugins")), "sh scripts/build-plugins.sh\n")
        self.assertIn("          name: plugins-wasm\n          path: target/plugins\n", plugins)
        # The publish job downloads `zygo-*` and counts 6 assets: the plugin artifact is not one of them.
        self.assertIn("          pattern: zygo-*\n", job(self.text, "publish"))
        opener = step(plugins, "Open the act101 change")
        self.assertIn("          GH_TOKEN: ${{ secrets.ACT101_TOKEN }}\n", opener)
        self.assertNotIn("sh scripts/pin-builtin-marketplace.sh", script(opener))
        self.assertNotIn("${{", script(opener))
        self.assertLess(plugins.index("- name: Build plugins"), plugins.index("- name: Open the act101 change"))

    def run_opener(self, market):
        """The script of the step "Open the act101 change" in a scratch folder: `target/plugins` holds the built plugin
        `zygo-x`; the clone copies the local repository `market`; `gh` and `git push` write their arguments to a log."""
        tmp = tempfile.mkdtemp()
        self.addCleanup(lambda: subprocess.run(["rm", "-rf", tmp]))
        work, bin_dir, log = os.path.join(tmp, "work"), os.path.join(tmp, "bin"), os.path.join(tmp, "log")
        built = os.path.join(work, "target", "plugins", "zygo-x")
        for d in (os.path.join(built, ".claude-plugin"), os.path.join(built, "zygo"), bin_dir):
            os.makedirs(d)
        files = {".claude-plugin/plugin.json": '{"name": "zygo-x", "version": "1.2.3", "description": "X."}\n',
                 "zygo/plugin.toml": 'name = "zygo-x"\n', "zygo/plugin.wasm": "wasm"}
        for rel, text in files.items():
            with open(os.path.join(built, rel), "w", encoding="utf-8") as f:
                f.write(text)
        real = subprocess.run(["bash", "-c", "command -v git"], capture_output=True, text=True).stdout.strip()
        stubs = {
            "gh": 'echo "gh $*" >> "$STUB_LOG"\n',
            "git": ('case " $* " in\n'
                    '  *" clone "*) for a; do d=$a; done; cp -R "$STUB_MARKET" "$d" ;;\n'
                    '  *" push "*) echo "git $*" >> "$STUB_LOG" ;;\n'
                    '  *) exec "%s" "$@" ;;\nesac\n' % real),
        }
        for name, body in stubs.items():
            path = os.path.join(bin_dir, name)
            with open(path, "w", encoding="utf-8") as f:
                f.write("#!/bin/sh\n" + body)
            os.chmod(path, 0o755)
        env = dict(os.environ, PATH=bin_dir + os.pathsep + os.environ["PATH"], STUB_LOG=log, STUB_MARKET=market,
                   GH_TOKEN="t", ACT101_REPO="act101-ai/act101", GITHUB_REF_NAME="v9.9.9",
                   GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        run = script(step(job(self.text, "plugins"), "Open the act101 change"))
        code = subprocess.run(["bash", "-c", run], cwd=work, env=env).returncode
        with open(log, encoding="utf-8") as f:
            return code, f.read().splitlines(), os.path.join(work, "act101")

    def market(self, plugins):
        tmp = tempfile.mkdtemp()
        self.addCleanup(lambda: subprocess.run(["rm", "-rf", tmp]))
        os.makedirs(os.path.join(tmp, ".claude-plugin"))
        with open(os.path.join(tmp, ".claude-plugin", "marketplace.json"), "w", encoding="utf-8") as f:
            json.dump({"name": "act101-marketplace", "plugins": plugins}, f)
        git = ["git", "-C", tmp, "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"]
        env = dict(os.environ, GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1")
        for args in (["init", "-q", "-b", "main"], ["add", "-A"], ["commit", "-q", "-m", "first"]):
            subprocess.run(git + args, check=True, env=env)
        return tmp

    def test_opener_adds_each_plugin_folder_and_entry_and_opens_one_pull_request(self):
        lite = {"name": "act-lite", "source": "./plugin-act-lite", "version": "1.0.0"}
        code, log, repo = self.run_opener(self.market([lite]))
        self.assertEqual(code, 0)
        with open(os.path.join(repo, ".claude-plugin", "marketplace.json"), encoding="utf-8") as f:
            plugins = json.load(f)["plugins"]
        self.assertEqual(plugins, [lite, {"name": "zygo-x", "source": "./plugin-zygo-x", "description": "X.", "version": "1.2.3"}])
        with open(os.path.join(repo, "plugin-zygo-x", "zygo", "plugin.wasm"), encoding="utf-8") as f:
            self.assertEqual(f.read(), "wasm")
        self.assertEqual(log[0], "gh auth setup-git")
        self.assertIn("git -C act101 push --force origin zygo-plugins-v9.9.9", log)
        self.assertTrue(log[-1].startswith("gh pr create --repo act101-ai/act101 --head zygo-plugins-v9.9.9 "), log)

    def test_opener_replaces_the_entry_of_a_plugin_that_is_there(self):
        old = {"name": "zygo-x", "source": "./plugin-zygo-x", "description": "Old.", "version": "1.0.0", "category": "c"}
        code, _, repo = self.run_opener(self.market([old]))
        self.assertEqual(code, 0)
        with open(os.path.join(repo, ".claude-plugin", "marketplace.json"), encoding="utf-8") as f:
            self.assertEqual(json.load(f)["plugins"], [dict(old, description="X.", version="1.2.3")])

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
