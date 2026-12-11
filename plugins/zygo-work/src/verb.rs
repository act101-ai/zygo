//! The verb `plan` (status line design SL§6.7, SL-D12): the code of `crates/zygo/src/cmd/plan.rs`, moved with the
//! module `plan` (PH-24). The core keeps the command line (its help text, its place, its slash command) and
//! calls the verb with its form first: `cli` or `slash`, then `save` or `-`, then the tokens after the verb (the
//! protocol of `plugins/zygo-workspace/src/verb.rs`).
//!
//! The core's verb seam gives the facts of the call (`work-units.facts`, [`Facts`]): whether the call has a session
//! folder, the clock, and the plan and the report that the core reads (the graph read and the report read stay
//! library code of the core, which the status line frame calls in process).
//!
//! A verb ends with code 0 and its text on stdout, or with its error on stderr: code 2 for a usage error, 1 for any
//! other (the core shows the reply as it shows a core verb's result).

use std::path::Path;

use serde::Deserialize;

use crate::Host;

/// The reply of a verb call.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerbOut {
    pub stdout: String,
    pub stderr: String,
    pub code: i32,
}

impl VerbOut {
    fn ok(text: impl Into<String>) -> VerbOut {
        VerbOut { stdout: text.into(), stderr: String::new(), code: 0 }
    }

    fn err(code: i32, text: impl Into<String>) -> VerbOut {
        VerbOut { stdout: String::new(), stderr: text.into(), code }
    }
}

/// The derived values of one work graph (`zygo_work::plan::Plan`), as the core gives them.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Plan {
    pub program: String,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub done: u32,
    #[serde(default)]
    pub running: Vec<String>,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub ready: Vec<String>,
}

/// One stored report (`zygo_work::plan_report::Report`), as the core reads it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Report {
    pub at: u64,
    pub text: String,
    #[serde(default)]
    pub program: Option<String>,
    #[serde(default)]
    pub round: Option<u8>,
}

/// The facts of the core's verb seam for one call.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Facts {
    /// The call has a session folder (`ZYGO_SESSION_DIR`).
    #[serde(default)]
    pub session: bool,
    /// The clock, Unix seconds.
    #[serde(default)]
    pub now: u64,
    /// `plan`, the show form: the plan of SL§6.6 "Where".
    #[serde(default)]
    pub plan: Option<Plan>,
    /// `plan`, the show form: the report of the session folder.
    #[serde(default)]
    pub report: Option<Report>,
}

/// The name of the verb `plan`.
pub const PLAN: &str = "plan";

/// The verb `name` with the protocol arguments `args` (form, save flag, tokens) and the facts `facts`; `session` is the
/// session folder as the component opens it.
pub fn run(host: &dyn Host, session: &Path, name: &str, args: &[String], facts: &Facts) -> VerbOut {
    let (Some(_), Some(save)) = (args.first(), args.get(1)) else {
        return VerbOut::err(1, format!("zygo {name}: the verb call has no form"));
    };
    let (save, rest) = (save == "save", &args[2..]);
    match name {
        PLAN => plan(host, session, save, rest, facts),
        _ => VerbOut::err(1, format!("zygo-work has no verb {name}")),
    }
}

// ---- plan ----

/// The usage line (SL§6.7, D68 d).
pub const PLAN_USAGE: &str = "zygo plan: usage: plan [report <text> [--program <p>] [--round <n>]|clear]";

/// The line of `report` and `clear` outside a session (SL§6.7 "Outside a session").
pub const PLAN_OUTSIDE: &str = "zygo plan: not in a zygo session";

/// The most ids an id list shows; the rest is `+<n>` (SL§6.9).
const IDS_SHOWN: usize = 3;

/// One parsed command.
#[derive(Debug, PartialEq)]
pub enum Action {
    Show,
    Report { text: String, program: Option<String>, round: Option<i64> },
    Clear,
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
/// is any word after `clear` and any first word other than `report` or `clear`. `Err`: the usage error.
pub fn parse(args: &[String]) -> Result<Action, ()> {
    let (mut program, mut round, mut words) = (None, None, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--program" | "--round" => {
                let v = it.next().filter(|v| !v.starts_with("--")).ok_or(())?;
                if a == "--program" {
                    if program.replace(v.clone()).is_some() {
                        return Err(());
                    }
                } else if round.replace(whole_number(v).ok_or(())?).is_some() {
                    return Err(());
                }
            }
            a if a.starts_with("--") => return Err(()),
            a => words.push(a),
        }
    }
    let flags = program.is_some() || round.is_some();
    match words.split_first() {
        None if !flags => Ok(Action::Show),
        Some((&"report", text)) => Ok(Action::Report { text: text.join(" "), program, round }),
        Some((&"clear", [])) if !flags => Ok(Action::Clear),
        _ => Err(()),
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

/// The age text of a report (SL§6.7 "Age"): `<1m`, `<n>m` below 60 minutes, else `<n>h`; each rounds down. An `at` in
/// the future gives `<1m`.
pub fn age(at: u64, now: u64) -> String {
    let secs = now.saturating_sub(at);
    if secs < 60 {
        "<1m".to_string()
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else {
        format!("{}h", secs / 3600)
    }
}

/// True when the report is older than 30 minutes (SL§6.7 "Age").
pub fn old(at: u64, now: u64) -> bool {
    now.saturating_sub(at) > 1_800
}

/// The `plan:` line and the `report:` line of SL§6.9, each escaped. A part with no content is left out. With a report
/// and no plan: `plan: round <n>`, or no `plan:` line when the report has no round. No plan and no report give an
/// empty list. No cut: the cut is for the width of status line 2.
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
        out.push(crate::text::esc(&format!("plan: {}", parts.join("; "))));
    }
    if let Some(r) = report {
        out.push(crate::text::esc(&format!("report: {} ({})", r.text, age(r.at, now))));
    }
    out
}

/// The verb `plan` (SL§6.7): the parse first (a usage error, exit 2), then the session check of `report` and `clear`
/// (exit 2), then the store or the removal. A refusal of the store is the tool line exactly, exit 1 (D68 d).
fn plan(host: &dyn Host, session: &Path, save: bool, args: &[String], facts: &Facts) -> VerbOut {
    let usage = || VerbOut::err(2, PLAN_USAGE);
    if save {
        return usage();
    }
    let Ok(action) = parse(args) else { return usage() };
    match action {
        Action::Show => {
            let out = lines(facts.plan.as_ref(), facts.report.as_ref(), facts.now);
            VerbOut::ok(if out.is_empty() { "plan: none".to_string() } else { out.join("\n") })
        }
        Action::Report { .. } | Action::Clear if !facts.session => VerbOut::err(2, PLAN_OUTSIDE),
        Action::Report { text, program, round } => {
            match crate::plan_report::store(host, &text, program.as_deref(), round, facts.now, &|t| host.text_secret(t)) {
                Ok(()) => VerbOut::ok("noted"),
                Err(line) => VerbOut::err(1, line),
            }
        }
        Action::Clear => match remove_file(&session.join(crate::plan_report::FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => VerbOut::err(1, e.to_string()),
            _ => VerbOut::ok("plan report cleared"),
        },
    }
}

/// Remove a session file: in the component through the host (`session-files.remove`, D64).
fn remove_file(p: &Path) -> std::io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    return crate::sfs::remove(p);
    #[cfg(not(target_arch = "wasm32"))]
    std::fs::remove_file(p)
}
