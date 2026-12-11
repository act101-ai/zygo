//! `zygo plan` and `/zygo:plan` (status line design SL§6.7, SL-D12): the verb `plan` of the plugin `zygo-work`
//! (PH-24; `plugins/zygo-work/src/verb.rs`), ungated (D56): the plan lines of SL§6.9 with no window number (H-C4),
//! `report <text> [--program <p>] [--round <n>]` (the store of the tool, with its rules and refusal lines) and `clear`.
//! The core's verb seam gives the facts: the session fact, the clock and, for the show form, the plan and the report
//! (`current`). `current` and `lines` stay here: `zygo status` shows the plan lines in process.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zygo_work::plan::{self, Outcome, Picks, Plan};
use zygo_work::plan_report::{self, Report};
use zygo_work::repo;

use super::verbs::{VerbCtx, SLASH_MARGIN};

/// The git budget of `current::resolve` for `main_root` (SL§6.6 "Where"): `repo::BOUND` (`zygo-work/src/repo.rs:14`)
/// is private to its crate, so this is the same 2 s, as `status.rs` has it (D68 a).
const GIT_BUDGET: Duration = Duration::from_secs(2);

/// The most ids an id list shows; the rest is `+<n>` (SL§6.9).
const IDS_SHOWN: usize = 3;

/// `ids` with at most `IDS_SHOWN` ids, then `+<n>` for the rest.
fn id_list(ids: &[String]) -> String {
    let mut parts: Vec<String> = ids.iter().take(IDS_SHOWN).cloned().collect();
    if ids.len() > IDS_SHOWN {
        parts.push(format!("+{}", ids.len() - IDS_SHOWN));
    }
    parts.join(" ")
}

/// The `plan:` line and the `report:` line of SL§6.9, each escaped (`zygo_core::esc`). A part with no content is left
/// out. With a report and no plan: `plan: round <n>`, or no `plan:` line when the report has no round. No plan and no
/// report give an empty list. No cut: the cut is for the width of status line 2.
pub fn lines(plan: Option<&Plan>, report: Option<&Report>, now: u64) -> Vec<String> {
    let mut parts = Vec::new();
    if let Some(p) = plan {
        parts.push(if p.total == 0 { p.program.clone() } else { format!("{} {}/{}", p.program, p.done, p.total) });
        for (word, ids) in [("running", &p.running), ("blocked", &p.blocked), ("next", &p.ready)] {
            if !ids.is_empty() {
                parts.push(format!("{word} {}", id_list(ids)));
            }
        }
    }
    if let Some(n) = report.and_then(|r| r.round) {
        parts.push(format!("round {n}"));
    }
    let mut out = Vec::new();
    if !parts.is_empty() {
        out.push(zygo_core::esc(&format!("plan: {}", parts.join("; "))));
    }
    if let Some(r) = report {
        out.push(zygo_core::esc(&format!("report: {} ({})", r.text, plan_report::age(r.at, now))));
    }
    out
}

/// The outcome of the plan selection and the report (SL-D10, SL§6.6 "Where"). In a session: the report of the session
/// folder, and the plan by the rules with the reported program, the session pick (`zygo statusline program`), the graph
/// of the run record and `work` (`ZYGO_WORK`). Outside a session: no report, the scan only. The roots are the top folder, then `main_root`, of
/// the checkout that holds `repo`, found before `git_until` (SL§6.6 "Where"); with no root there is no plan. The graph read ends at
/// `plan::BUDGET` after the root, and not after `git_until` (SL-16 review M1, D72 n).
fn outcome_with(ctx: &VerbCtx, repo: Option<&Path>, now: u64, work: Option<&str>, git_until: Instant) -> (Outcome, Option<Report>) {
    let report = ctx.session_dir.as_ref().and_then(|d| plan_report::load(d, now));
    let work = ctx.session_dir.as_ref().and(work);
    let (picked, run_graph) = match &ctx.session_dir {
        Some(d) => {
            let settings = zygo_hooks::statusline::settings(
                &zygo_core::overrides::Overrides::load(d),
                zygo_core::session_view::SessionView::load(d).ok().as_ref(),
            );
            (settings.program, zygo_work::run::run_graph(&d.root))
        }
        None => (None, None),
    };
    let picks =
        Picks { reported: report.as_ref().and_then(|r| r.program.as_deref()), picked: picked.as_deref(), run_graph: run_graph.as_deref(), work };
    let roots = repo
        .and_then(|r| repo::checkout(r, git_until))
        .map(|c| {
            let main = plan::root_of(&c.common_dir);
            plan::roots_of(Some(&c.top), main.as_deref())
        })
        .unwrap_or_default();
    let refs: Vec<&Path> = roots.iter().map(PathBuf::as_path).collect();
    let outcome = plan::select_in(&refs, &picks, (Instant::now() + plan::BUDGET).min(git_until));
    (outcome, report)
}

/// [`outcome_with`] as the plan and the report: no plan for `Ambiguous`.
fn current_with(ctx: &VerbCtx, repo: Option<&Path>, now: u64, work: Option<&str>, git_until: Instant) -> (Option<Plan>, Option<Report>) {
    let (outcome, report) = outcome_with(ctx, repo, now, work, git_until);
    (if let Outcome::Plan(p) = outcome { Some(p) } else { None }, report)
}

/// [`outcome_with`] with `ZYGO_WORK` and the git budget of [`current`].
pub fn outcome(ctx: &VerbCtx, repo: Option<&Path>, now: u64) -> Outcome {
    let budget = git_budget(zygo_hooks::prompt::verb_time_left());
    outcome_with(ctx, repo, now, std::env::var("ZYGO_WORK").ok().as_deref(), Instant::now() + budget).0
}

/// `current_with` with `ZYGO_WORK` and the git budget: `GIT_BUDGET`, and in a slash verb at most the time left of the
/// hook bound (`verb_time_left`) less `SLASH_MARGIN`, as `verbs::lock_bound` (D72 n).
pub fn current(ctx: &VerbCtx, repo: Option<&Path>, now: u64) -> (Option<Plan>, Option<Report>) {
    let budget = git_budget(zygo_hooks::prompt::verb_time_left());
    current_with(ctx, repo, now, std::env::var("ZYGO_WORK").ok().as_deref(), Instant::now() + budget)
}

/// The git budget of `current`: `GIT_BUDGET`, or `left` less `SLASH_MARGIN` when that is shorter; `left` None (not a
/// verb thread: the CLI form) gives `GIT_BUDGET`.
fn git_budget(left: Option<Duration>) -> Duration {
    left.map_or(GIT_BUDGET, |t| t.saturating_sub(SLASH_MARGIN).min(GIT_BUDGET))
}

pub(crate) fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The handler of the `VERBS` row: the verb `plan` of `zygo-work` (`super::work_text`). The plugin parses the
/// arguments (a usage error, exit 2), checks the session of `report` and `clear` (exit 2), and stores or removes the
/// report; a refusal of the store is the tool line exactly, exit 1 (D68 d). Only the show form (no argument) reads the
/// plan and the report here, from the folder of the process, as `status` does.
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    let now = unix_now();
    let (plan, report) = if args.is_empty() && !ctx.save {
        let cwd = std::env::current_dir().ok();
        current(ctx, cwd.as_deref(), now)
    } else {
        (None, None)
    };
    let facts = serde_json::json!({ "session": ctx.session_dir.is_some(), "now": now, "plan": plan, "report": report });
    super::work_text(ctx, "plan", args, facts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::compact::tests::ctx;
    use std::process::Command;
    use zygo_core::session_dir::SessionDir;
    use zygo_work::plan_report::Secret;

    const GRAPH: &str = "# gx\n\n<!-- work-graph -->\n\n## Nodes\n\n| ID | Node | Depends | State | Capability | Refs |\n|----|------|---------|-------|------------|------|\n| G-1 | Open | — | TODO | implementation | — |\n";

    fn program(root: &Path, name: &str) {
        let d = root.join("docs/work").join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("graph.md"), GRAPH).unwrap();
    }

    fn git_init(root: &Path) {
        let mut c = Command::new("git");
        for (k, _) in std::env::vars_os() {
            if k.to_str().is_some_and(|k| k.starts_with("GIT_")) {
                c.env_remove(k);
            }
        }
        let o = c.env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" }).env("GIT_CONFIG_NOSYSTEM", "1");
        let o = o.args(["init", "-q", "-b", "main"]).arg(root).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }

    #[test] // P4: the git budget is past: no derived part, and the report lines still print
    fn planverb_git_budget_past_gives_the_report_lines_only() {
        let d = tempfile::tempdir().unwrap();
        let (repo, sd) = (d.path().join("repo"), d.path().join("session"));
        std::fs::create_dir_all(&sd).unwrap();
        git_init(&repo);
        program(&repo, "gx");
        plan_report::store(&SessionDir::new(sd.clone()), "x", Some("gx"), None, 100, &|_| Secret::Clear).unwrap();
        let c = ctx(d.path(), Some(&sd));
        let past = Instant::now().checked_sub(Duration::from_secs(1)).unwrap_or_else(Instant::now);
        let (plan, report) = current_with(&c, Some(&repo), 100, None, past);
        assert_eq!(plan, None);
        assert_eq!(lines(plan.as_ref(), report.as_ref(), 100), ["report: x (<1m)"]);
        let (plan, _) = current_with(&c, Some(&repo), 100, None, Instant::now() + GIT_BUDGET);
        assert_eq!(plan.map(|p| p.program).as_deref(), Some("gx"), "the same call with time reads the plan");
    }

    #[test] // D72 n (SL-16 review M1): in a slash verb the git deadline is the time left less `SLASH_MARGIN`
    fn planverb_git_deadline_follows_the_slash_verb_time_left() {
        let d = tempfile::tempdir().unwrap();
        let (repo, sd) = (d.path().join("repo"), d.path().join("session"));
        std::fs::create_dir_all(&sd).unwrap();
        git_init(&repo);
        program(&repo, "gx");
        plan_report::store(&SessionDir::new(sd.clone()), "x", Some("gx"), None, 100, &|_| Secret::Clear).unwrap();
        let c = ctx(d.path(), Some(&sd));
        let in_verb = |left: Duration| zygo_hooks::prompt::with_verb_deadline(Instant::now() + left, || current(&c, Some(&repo), 100));
        let (plan, report) = in_verb(SLASH_MARGIN);
        assert_eq!(plan, None);
        assert_eq!(lines(plan.as_ref(), report.as_ref(), 100), ["report: x (<1m)"]);
        let (plan, _) = in_verb(zygo_hooks::prompt::HOOK_DEADLINE);
        assert_eq!(plan.map(|p| p.program).as_deref(), Some("gx"), "time left reads the plan");
        assert_eq!(current(&c, Some(&repo), 100).0.map(|p| p.program).as_deref(), Some("gx"), "the CLI form");
        assert_eq!(git_budget(None), GIT_BUDGET);
        assert_eq!(git_budget(Some(Duration::from_millis(1200))), Duration::from_millis(700));
        assert_eq!(git_budget(Some(Duration::from_millis(400))), Duration::ZERO);
    }

    #[test] // SL§6.7 "Outside a session": rule 3 only (no `ZYGO_WORK`, no report)
    fn planverb_outside_a_session_uses_rule_3_only() {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("repo");
        git_init(&repo);
        program(&repo, "gx");
        let until = || Instant::now() + GIT_BUDGET;
        let outside = ctx(d.path(), None);
        let (plan, report) = current_with(&outside, Some(&repo), 0, Some("work-graph:hx/H-1"), until());
        assert_eq!((plan.map(|p| p.program), report), (Some("gx".to_string()), None));
        program(&repo, "hx");
        assert_eq!(current_with(&outside, Some(&repo), 0, Some("work-graph:hx/H-1"), until()), (None, None));
        let sd = d.path().join("session");
        std::fs::create_dir_all(&sd).unwrap();
        let inside = ctx(d.path(), Some(&sd));
        let (plan, _) = current_with(&inside, Some(&repo), 0, Some("work-graph:hx/H-1"), until());
        assert_eq!(plan.map(|p| p.program).as_deref(), Some("hx"), "rule 2 in a session");
    }
}
