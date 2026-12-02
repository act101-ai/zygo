//! `zygo plan` and `/zygo:plan` (status line design SL§6.7, SL-D12): the plan lines of SL§6.9 with no window number
//! (H-C4), `report <text> [--program <p>] [--round <n>]` (the store of the tool, with its rules and refusal lines) and
//! `clear`. A verb of the module `base` until FM-26 moves it to the module `plan` (D5); it works with `work_units` off.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::anyhow;
use zygo_work::plan::{self, Plan};
use zygo_work::plan_report::{self, Report};
use zygo_work::repo;

use super::verbs::{VerbCtx, SLASH_MARGIN};
use super::UsageError;

/// The usage line (SL§6.7, D68 d).
const USAGE: &str = "zygo plan: usage: plan [report <text> [--program <p>] [--round <n>]|clear]";

/// The line of `report` and `clear` outside a session (SL§6.7 "Outside a session").
const OUTSIDE: &str = "zygo plan: not in a zygo session";

/// The git budget of `current::resolve` for `main_root` (SL§6.6 "Where"): `repo::BOUND` (`zygo-work/src/repo.rs:14`)
/// is private to its crate, so this is the same 2 s, as `status.rs` has it (D68 a).
const GIT_BUDGET: Duration = Duration::from_secs(2);

/// The most ids an id list shows; the rest is `+<n>` (SL§6.9).
const IDS_SHOWN: usize = 3;

/// One parsed command.
#[derive(Debug, PartialEq)]
enum Action {
    Show,
    Report { text: String, program: Option<String>, round: Option<i64> },
    Clear,
}

fn usage() -> anyhow::Error {
    UsageError(USAGE.to_string()).into()
}

/// A `--round` value: digits with an optional sign. A whole number that does not fit `i64` is clamped, so `store`
/// gives the refusal line of the tool (SL§6.7 "the same rules and replies"). `None` for any other text.
fn whole_number(v: &str) -> Option<i64> {
    let digits = v.strip_prefix(['+', '-']).unwrap_or(v);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(v.parse::<i64>().unwrap_or(if v.starts_with('-') { i64::MIN } else { i64::MAX }))
}

/// The arguments (D68 d): `report` takes the other words as the text; `--program <p>` and `--round <n>` can be before
/// or after it, one time each and only with `report`; any other argument that starts with `--` is a usage error, as
/// is any word after `clear` and any first word other than `report` or `clear`.
fn parse(args: &[String]) -> anyhow::Result<Action> {
    let (mut program, mut round, mut words) = (None, None, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--program" | "--round" => {
                let v = it.next().filter(|v| !v.starts_with("--")).ok_or_else(usage)?;
                if a == "--program" {
                    if program.replace(v.clone()).is_some() {
                        return Err(usage());
                    }
                } else if round.replace(whole_number(v).ok_or_else(usage)?).is_some() {
                    return Err(usage());
                }
            }
            a if a.starts_with("--") => return Err(usage()),
            a => words.push(a),
        }
    }
    let flags = program.is_some() || round.is_some();
    match words.split_first() {
        None if !flags => Ok(Action::Show),
        Some((&"report", text)) => Ok(Action::Report { text: text.join(" "), program, round }),
        Some((&"clear", [])) if !flags => Ok(Action::Clear),
        _ => Err(usage()),
    }
}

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

/// The plan and the report (SL-D10, SL§6.6 "Where"). In a session: the report of the session folder, and the plan by
/// rules 1 to 3 with the reported program and `work` (`ZYGO_WORK`). Outside a session: no report, rule 3 only. The
/// root is `main_root` of the checkout that holds `repo`, found before `git_until`; with no root there is no plan. The
/// graph read ends at `plan::BUDGET` after the root, and not after `git_until` (SL-16 review M1, D72 n).
fn current_with(ctx: &VerbCtx, repo: Option<&Path>, now: u64, work: Option<&str>, git_until: Instant) -> (Option<Plan>, Option<Report>) {
    let report = ctx.session_dir.as_ref().and_then(|d| plan_report::load(d, now));
    let work = ctx.session_dir.as_ref().and(work);
    let reported = report.as_ref().and_then(|r| r.program.as_deref());
    let root = repo.and_then(|r| repo::checkout(r, git_until)).map(|c| c.main_root);
    let plan = root.and_then(|r| plan::select(&r, reported, work, (Instant::now() + plan::BUDGET).min(git_until)));
    (plan, report)
}

/// `current_with` with `ZYGO_WORK` and the git budget: `GIT_BUDGET`, and in a slash verb at most the time left of the
/// hook bound (`verb_time_left`) less `SLASH_MARGIN`, as `lead_edit::reset_at` and `verbs::lock_bound` (D72 n).
pub fn current(ctx: &VerbCtx, repo: Option<&Path>, now: u64) -> (Option<Plan>, Option<Report>) {
    let budget = git_budget(zygo_hooks::prompt::verb_time_left());
    current_with(ctx, repo, now, std::env::var("ZYGO_WORK").ok().as_deref(), Instant::now() + budget)
}

/// The git budget of `current`: `GIT_BUDGET`, or `left` less `SLASH_MARGIN` when that is shorter; `left` None (not a
/// verb thread: the CLI form) gives `GIT_BUDGET`.
fn git_budget(left: Option<Duration>) -> Duration {
    left.map_or(GIT_BUDGET, |t| t.saturating_sub(SLASH_MARGIN).min(GIT_BUDGET))
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The verb (SL§6.7): the parse first (a usage error, exit 2), then the session check of `report` and `clear`
/// (exit 2), then the store or the removal. A refusal of the store is the tool line exactly, exit 1 (D68 d). The
/// show form reads the folder of the process, as `status` does.
pub fn run(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    if ctx.save {
        return Err(usage());
    }
    let action = parse(args)?;
    let now = unix_now();
    let session = || ctx.session_dir.as_ref().ok_or_else(|| anyhow::Error::from(UsageError(OUTSIDE.to_string())));
    match action {
        Action::Show => {
            let cwd = std::env::current_dir().ok();
            let (plan, report) = current(ctx, cwd.as_deref(), now);
            let out = lines(plan.as_ref(), report.as_ref(), now);
            Ok(if out.is_empty() { "plan: none".to_string() } else { out.join("\n") })
        }
        Action::Report { text, program, round } => {
            let dir = session()?;
            let secret = zygo_mcp::tools::plan::session_secret(&ctx.paths, dir);
            plan_report::store(dir, &text, program.as_deref(), round, now, &*secret).map_err(|line| anyhow!(line))?;
            Ok("noted".to_string())
        }
        Action::Clear => {
            plan_report::clear(session()?)?;
            Ok("plan report cleared".to_string())
        }
    }
}

/// The handler of the `VERBS` row.
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    run(ctx, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::compact::tests::ctx;
    use std::process::Command;
    use zygo_core::session_dir::SessionDir;
    use zygo_work::plan_report::Secret;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|t| t.to_string()).collect()
    }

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
        let t0 = Instant::now();
        let (plan, report) = in_verb(SLASH_MARGIN);
        assert!(t0.elapsed() < SLASH_MARGIN, "no git wait: {:?}", t0.elapsed());
        assert_eq!(plan, None);
        assert_eq!(lines(plan.as_ref(), report.as_ref(), 100), ["report: x (<1m)"]);
        let (plan, _) = in_verb(zygo_hooks::prompt::HOOK_DEADLINE);
        assert_eq!(plan.map(|p| p.program).as_deref(), Some("gx"), "time left reads the plan");
        assert_eq!(current(&c, Some(&repo), 100).0.map(|p| p.program).as_deref(), Some("gx"), "the CLI form");
        assert_eq!(git_budget(None), GIT_BUDGET);
        assert_eq!(git_budget(Some(Duration::from_millis(1200))), Duration::from_millis(700));
        assert_eq!(git_budget(Some(Duration::from_millis(400))), Duration::ZERO);
    }

    #[test] // P1, D68 d
    fn planverb_parse_forms() {
        let rep = |t: &str, p: Option<&str>, r: Option<i64>| Action::Report { text: t.into(), program: p.map(str::to_string), round: r };
        assert_eq!(parse(&v(&[])).unwrap(), Action::Show);
        assert_eq!(parse(&v(&["clear"])).unwrap(), Action::Clear);
        assert_eq!(parse(&v(&["report"])).unwrap(), rep("", None, None));
        assert_eq!(parse(&v(&["report", "a", "-x", "b"])).unwrap(), rep("a -x b", None, None));
        assert_eq!(parse(&v(&["--round", "-3", "report", "a"])).unwrap(), rep("a", None, Some(-3)));
        assert_eq!(parse(&v(&["report", "a", "--program", "p", "b"])).unwrap(), rep("a b", Some("p"), None));
        for bad in [
            &["report", "a", "--frob"][..],
            &["--program"],
            &["report", "--program", "--round", "2"],
            &["report", "--round", "1.5"],
            &["report", "--round", "1", "--round", "2"],
            &["clear", "x"],
            &["--program", "p", "clear"],
            &["--round", "2"],
            &["frob"],
            &["report", "a", "--"],
        ] {
            let e = parse(&v(bad)).unwrap_err();
            assert_eq!(e.downcast_ref::<UsageError>().map(|u| u.0.as_str()), Some(USAGE), "{bad:?}");
        }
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
