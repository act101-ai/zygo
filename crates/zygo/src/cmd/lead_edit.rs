//! `/zygo:lead-edit reset` (lead quick-edit design L§6.11): the present count of the checkout that holds the `cwd` of
//! the prompt hook input becomes its base until the next commit. Only the slash form resets; the shell form
//! `zygo lead-edit` is refused (L§6.11 "Who can reset"; the exception to the one rule of base spec §17.1).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use zygo_core::session_view::SessionView;
use zygo_work::lead_edit::{self, Base};

use super::verbs::VerbCtx;
use super::UsageError;

/// The line of the refused shell form (L§6.11 "Who can reset"), without the final newline.
pub const SHELL_REFUSED: &str = "zygo lead-edit: type /zygo:lead-edit reset in the session";
const USAGE: &str = "usage: /zygo:lead-edit reset";
const OFF: &str = "lead edit is off for this session; nothing to reset";
const OUTSIDE: &str = "the directory is not in a git repository; nothing to reset";
const NO_CWD: &str = "the hook input has no cwd";
/// The time kept free before the end of the prompt hook bound, for the write and the reply.
const MARGIN: Duration = Duration::from_millis(500);

/// The count of one checkout: `lead_edit::checkout_count`, or a fake one in a test.
type CountFn = fn(&Path, Instant) -> Result<Option<(PathBuf, Base)>, String>;

/// The slash form (L§6.11). The shell form (`ctx.slash` false) is a `UsageError` with the refusal line. In this order:
/// `--save` or any argument other than the one word `reset` gives the usage reply; quick edit off for the session (no
/// session directory, no readable view, or `SessionView::lead_quick_edit` false; L§6.8) gives the off reply; no
/// absolute `cwd` in the hook input gives the no-cwd reply. Else `reset` runs with a deadline 500 ms before the end of
/// the hook bound, and at most `lead_edit::BOUND`. None of these replies but the reset writes a file.
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    if !ctx.slash {
        return Err(UsageError(SHELL_REFUSED.to_string()).into());
    }
    if ctx.save || args.len() != 1 || args[0] != "reset" {
        return Ok(USAGE.to_string());
    }
    let on = |dir: &&zygo_core::session_dir::SessionDir| SessionView::load(dir).is_ok_and(|v| v.lead_quick_edit());
    let Some(dir) = ctx.session_dir.as_ref().filter(on) else { return Ok(OFF.to_string()) };
    let Some(cwd) = zygo_hooks::prompt::verb_cwd().filter(|c| c.is_absolute()) else { return Ok(not_reset(NO_CWD)) };
    Ok(reset_at(&dir.root, &cwd, Instant::now(), zygo_hooks::prompt::verb_time_left(), lead_edit::checkout_count))
}

/// `reset` with the deadline `now` + `left` − `MARGIN`, at most `now` + `lead_edit::BOUND`; `left` is the time left of
/// the hook bound (`verb_time_left`), and None (not a verb thread) gives `now` + `lead_edit::BOUND`.
fn reset_at(session_dir: &Path, cwd: &Path, now: Instant, left: Option<Duration>, count: CountFn) -> String {
    let left = left.map_or(lead_edit::BOUND, |t| t.saturating_sub(MARGIN).min(lead_edit::BOUND));
    reset(session_dir, cwd, now + left, count)
}

fn not_reset(why: &str) -> String {
    format!("lead edit count not reset: {why}")
}

/// L§6.11 "What a reset does": counts the checkout of `cwd` with `count`, then writes its base in `session_dir`. No
/// file is written when `cwd` is in no work tree, when the count fails, or when `deadline` passed after the count, so
/// that a reply of the hook bound ("did not finish") never comes with a written file.
fn reset(session_dir: &Path, cwd: &Path, deadline: Instant, count: CountFn) -> String {
    match count(cwd, deadline) {
        Ok(None) => OUTSIDE.to_string(),
        Err(why) => not_reset(&why),
        Ok(Some(_)) if Instant::now() >= deadline => not_reset(lead_edit::TIMED_OUT),
        Ok(Some((top, base))) => match lead_edit::write_base(session_dir, &top, &base) {
            Ok(()) => format!("lead edit count reset: {} changed lines in {} files are not counted until the next commit", base.lines, base.files),
            Err(e) => not_reset(&e.to_string()),
        },
    }
}

#[cfg(test)]
mod tests {
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::Agent;

    use super::*;

    fn base() -> Base {
        Base { head: "0123456789abcdef0123456789abcdef01234567".into(), lines: 60, files: 6 }
    }

    fn counted(_: &Path, _: Instant) -> Result<Option<(PathBuf, Base)>, String> {
        Ok(Some((PathBuf::from(if cfg!(windows) { r"C:\w" } else { "/w" }), base())))
    }

    fn not_counted(_: &Path, _: Instant) -> Result<Option<(PathBuf, Base)>, String> {
        Err("git diff: failed".into())
    }

    fn outside(_: &Path, _: Instant) -> Result<Option<(PathBuf, Base)>, String> {
        Ok(None)
    }

    fn cwd() -> PathBuf {
        PathBuf::from(if cfg!(windows) { r"C:\w" } else { "/w" })
    }

    fn later() -> Instant {
        Instant::now() + Duration::from_secs(3600)
    }

    /// A session directory whose view is a lead session with quick edit on when `on`.
    fn session(on: bool) -> (tempfile::TempDir, SessionDir) {
        let d = tempfile::tempdir().unwrap();
        let sd = SessionDir::new(d.path().join("s"));
        sd.create().unwrap();
        let view = SessionView {
            session: "S1".into(),
            agent: "claude-code".parse::<Agent>().unwrap(),
            main_role: "lead".into(),
            effective_role: on.then(|| "lead".to_string()),
            lead_edit_lines: 40,
            lead_edit_files: 5,
            ..Default::default()
        };
        view.save(&sd).unwrap();
        (d, sd)
    }

    fn ctx(slash: bool, save: bool, session_dir: Option<SessionDir>) -> VerbCtx {
        VerbCtx { slash, save, session_dir, paths: Paths::from_env() }
    }

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    /// L§6.11 "Who can reset": the shell form is refused before any other check, also with a session that is on.
    #[test]
    fn shell_form_is_a_usage_error() {
        let (_d, sd) = session(true);
        let err = verb(&ctx(false, false, Some(sd)), &args(&["reset"])).unwrap_err();
        assert!(err.downcast_ref::<UsageError>().is_some(), "{err:#}");
        assert_eq!(err.to_string(), SHELL_REFUSED);
    }

    /// The usage reply comes before the off check; the off check before the `cwd` check. Outside a `run_with` verb
    /// thread there is no `cwd`, so a session that is on gives the no-cwd reply and writes nothing.
    #[test]
    fn usage_then_off_then_cwd() {
        let (_d, on) = session(true);
        let (_e, off) = session(false);
        for (a, save) in [(&[][..], false), (&["frob"], false), (&["reset", "now"], false), (&["reset"], true)] {
            assert_eq!(verb(&ctx(true, save, None), &args(a)).unwrap(), USAGE, "{a:?} {save}");
        }
        assert_eq!(verb(&ctx(true, false, None), &args(&["reset"])).unwrap(), OFF);
        assert_eq!(verb(&ctx(true, false, Some(off.clone())), &args(&["reset"])).unwrap(), OFF);
        assert_eq!(verb(&ctx(true, false, Some(on.clone())), &args(&["reset"])).unwrap(), "lead edit count not reset: the hook input has no cwd");
        assert!(!on.root.join(lead_edit::BASE_FILE).exists());
    }

    #[test]
    fn reset_writes_the_base_and_replies() {
        let (_d, sd) = session(true);
        let reply = reset(&sd.root, &cwd(), later(), counted);
        assert_eq!(reply, "lead edit count reset: 60 changed lines in 6 files are not counted until the next commit");
        assert_eq!(lead_edit::read_base(&sd.root, &cwd()), Some(base()));
    }

    /// Plan D-c: the count gets the deadline `now` + the time left of the hook minus `MARGIN`, at most
    /// `lead_edit::BOUND`; with no hook deadline (not a verb thread), `now` + `lead_edit::BOUND`.
    #[test]
    fn count_gets_the_hook_bound_minus_the_margin() {
        static GOT: std::sync::Mutex<Vec<Instant>> = std::sync::Mutex::new(Vec::new());
        fn recorded(_: &Path, deadline: Instant) -> Result<Option<(PathBuf, Base)>, String> {
            GOT.lock().unwrap().push(deadline);
            Ok(None)
        }
        let (_d, sd) = session(true);
        let now = Instant::now();
        let left = zygo_hooks::prompt::HOOK_DEADLINE;
        assert_eq!(reset_at(&sd.root, &cwd(), now, Some(left), recorded), OUTSIDE);
        assert_eq!(reset_at(&sd.root, &cwd(), now, None, recorded), OUTSIDE);
        assert_eq!(*GOT.lock().unwrap(), [now + left - MARGIN, now + lead_edit::BOUND]);
    }

    /// Plan D-c: when the deadline passed after the count, the reply is the timeout and no file is written.
    #[test]
    fn reset_after_the_deadline_writes_no_file() {
        let (_d, sd) = session(true);
        let reply = reset(&sd.root, &cwd(), Instant::now(), counted);
        assert_eq!(reply, "lead edit count not reset: timed out");
        assert!(!sd.root.join(lead_edit::BASE_FILE).exists());
    }

    #[test]
    fn reset_without_a_count_writes_no_file() {
        let (_d, sd) = session(true);
        assert_eq!(reset(&sd.root, &cwd(), later(), not_counted), "lead edit count not reset: git diff: failed");
        assert_eq!(reset(&sd.root, &cwd(), later(), outside), OUTSIDE);
        assert!(!sd.root.join(lead_edit::BASE_FILE).exists());
    }

    /// Plan D-d: a write that fails is a reply, not an internal error.
    #[test]
    fn reset_with_a_failed_write_replies() {
        let (_d, sd) = session(true);
        std::fs::create_dir(sd.root.join(lead_edit::BASE_FILE)).unwrap();
        std::fs::write(sd.root.join(lead_edit::BASE_FILE).join("x"), "x").unwrap();
        let reply = reset(&sd.root, &cwd(), later(), counted);
        assert!(reply.starts_with("lead edit count not reset: "), "{reply}");
        assert!(sd.root.join(lead_edit::BASE_FILE).is_dir());
    }
}
