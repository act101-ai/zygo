# AL-1 — A `main` of act-lite that zygo's plugin check refuses cannot merge

**Spec:** design.md §4.10 items 1 and 2; D102 (replaces D94)
**Files:** in the repository `act101-ai/act-lite` (not this repository): `.github/workflows/plugin-check.yml` (new); the ruleset `main checks` (id 28630750)
**Consumes:** —
**Produces:** the GitHub check `plugin check` of `act101-ai/act-lite`, required on `main`
**Seams:** the check runs of the head of `main` of `act101-ai/act-lite`; the ruleset `main checks`
**Acceptance:** `gh api "repos/act101-ai/act-lite/commits/main/check-runs?check_name=plugin%20check" --jq '[.check_runs[] | select(.conclusion == "success")] | length > 0'` → prints `true`

**Item 1 is in place.** The ruleset `default` (id 26632574) of `act101-ai/act-lite` holds the rules `deletion` and `non_fast_forward` on `~DEFAULT_BRANCH` (read 2026-12-08 with `gh api repos/act101-ai/act-lite/rulesets/26632574`). It also requires a pull request, squash merge only. AL-1 does not change it.

**Item 2 is missing.** No workflow of act-lite runs zygo (`.github/workflows/ci.yml`, `release.yml`, `skills.yml`). The ruleset `main checks` (id 28630750) requires only `floor` and `skill tests`.

Required behaviour:

- A new workflow `.github/workflows/plugin-check.yml` runs on each pull request and each push to `main`, with no path filter: a change under `plugin/skills/` changes the plugin folder too, and `ci.yml` skips that path on push.
- One job, named `plugin check`, on `ubuntu-latest`. It downloads the Linux x86_64 asset of the latest zygo release of `act101-ai/zygo` (public; v0.8.5 on 2026-12-08). It does not run `scripts/install.sh` of zygo: that script also installs act-lite (`scripts/install.sh:146`). Then it runs `zygo plugin check plugin` from the repository root. Exit 0 passes (`crates/zygo/src/cmd/plugin.rs:1-10`).
- Add `plugin check` to the required checks of the ruleset `main checks`. Keep `floor` and `skill tests`.
- Deliver through a pull request in act-lite, which the ruleset `default` requires. The lead merges it with squash when its checks pass. D102 authorizes this merge.

**Premises:**

- The head of `main` passes `zygo plugin check plugin` with the latest zygo release. Pass → continue. Fail → the failure is a defect of act-lite's plugin folder. Fix it in the same act-lite pull request, and add one line to `docs/backlog.md` of zygo that names the fault.
- The latest zygo release has a Linux x86_64 asset. Present → use it. Absent → build zygo from the tag with `cargo build --release -p zygo` in the job.
