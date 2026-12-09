# SL-1 — The status line and `zygo plan` find the plan of a git worktree

**Spec:** D105; `docs/specs/2026-11-30-status-line-design.md` SL§6.6 "Where (one root for both readers)"
**Files:** `crates/zygo-work/src/plan.rs`, `crates/zygo-hooks/src/statusline/data.rs`, `crates/zygo/src/cmd/plan.rs`, `crates/zygo-hooks/tests/statusline_plan.rs`, `docs/specs/2026-11-30-status-line-design.md`
**Consumes:** —
**Produces:** `zygo_work::plan::select_in(roots: &[&Path], picks: &Picks, until: Instant) -> Outcome` (or an equal change of `select`): the rules of SL-D10 on the first root that gives a plan or an ambiguous scan, then the next root
**Seams:** the status line hook run in a linked git worktree (`crates/zygo-hooks/tests/statusline_plan.rs`, its `child` helper); `zygo plan` in a linked worktree
**Acceptance:** `cargo test -p zygo-hooks --test statusline_plan` → all pass, including new tests that show: (1) in a linked worktree whose own `docs/work/<program>/graph.md` has an open row, and whose main worktree has no `docs/work/`, line 2 shows that program's counts (the plan part, as the existing tests read it); (2) in a linked worktree with no `docs/work/` of its own, line 2 shows the main worktree's plan, as today; (3) when both the worktree and the main worktree hold an open program, the worktree's program wins; (4) a main checkout (not linked) behaves as today; (5) each existing test of the target passes

**Defect.** In a linked worktree the plan root is the main checkout. `root_of` takes the parent of the common git folder (`crates/zygo-work/src/plan.rs:46-54`); the hook calls it with `GitPart.common_dir` (`crates/zygo-hooks/src/statusline/data.rs:946`), and `zygo plan` uses `Checkout.main_root` (`crates/zygo/src/cmd/plan.rs:78`). A program whose graph exists only on the worktree's branch (as `docs/work/phase11/` in `.claude/worktrees/backlog-remediation`) is never found: line 2 shows the `plan_status` text with no counts and no bar.

Required behaviour:

- The plan root list is: the worktree's own top folder, then the main worktree when it is another folder. The rules of SL-D10 run on each root in turn; the first root that gives a plan (or an ambiguous scan) wins. The whole read keeps the one budget of SL§6.6.
- The hook starts no git process for this: `GitPart` gets the top folder from `HudGit.top` (`crates/zygo-work/src/repo.rs:516`), next to `common_dir`. A cached git part of an older zygo with no top folder reads the main root only, as today.
- `zygo plan` takes the top folder from `Checkout.top` (`crates/zygo-work/src/repo.rs:25`).
- SL§6.6 "Where" states the new order and why (a program can live on a worktree branch only); add one `## Changes` row that cites D105.

**Premises:**

- `HudGit.top` is the worktree's top folder in a linked worktree. Holds → use it. Does not hold → derive the top from the hook's cwd part of the git try, and report it.
