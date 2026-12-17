//! `zygo learn` and `/zygo:learn` (D4, D5, D12): scan transcripts & live `0600` friction captures,
//! redact secrets fail-closed, deduplicate recurring findings, switch `learn.capture`, and clear captures.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::anyhow;
use serde_json::{json, Value};
use zygo_config::Merged;
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::{live, write_atomic, SessionDir};
use zygo_core::session_view::SessionView;
use zygo_redact::cache::{CachePool, SessionCache, SESSION_CAP_BYTES};
use zygo_redact::learn::{compile_for_repo, scan_transcripts, CliErrorKind, FrictionEvent, FrictionKind, LearnStore, TranscriptScanOpts};
use zygo_redact::secret::redact;
use zygo_redact::{Compiled, DeadlinePolicy};
use zygo_work::report::parse_since;

use super::status::repo_top;
use super::verbs::{base, set_session, SessionChange, Setting, VerbCtx};
use super::UsageError;

const USAGE: &str =
    "zygo learn: usage: learn [--all] [--since <YYYY-MM-DD>] [--min-occurrences <n>] [--output <path>] [--json] | clear | capture [on|off|reset]";

/// CLI arguments for `zygo learn`.
#[derive(clap::Args, Clone, Debug, PartialEq, Eq)]
#[command(args_conflicts_with_subcommands = true)]
pub struct LearnArgs {
    /// Scan all local projects instead of only the current repository
    #[arg(long)]
    pub all: bool,
    /// Include findings on or after YYYY-MM-DD (UTC)
    #[arg(long)]
    pub since: Option<String>,
    /// Minimum recurring occurrences required to emit a finding
    #[arg(long, default_value_t = 2)]
    pub min_occurrences: usize,
    /// Write Markdown rules atomically to <path>
    #[arg(long)]
    pub output: Option<PathBuf>,
    /// Output as JSON
    #[arg(long)]
    pub json: bool,
    #[command(subcommand)]
    pub sub: Option<LearnCmd>,
}

impl Default for LearnArgs {
    fn default() -> Self {
        Self { all: false, since: None, min_occurrences: 2, output: None, json: false, sub: None }
    }
}

/// Subcommands for `zygo learn`.
#[derive(clap::Subcommand, Clone, Debug, PartialEq, Eq)]
pub enum LearnCmd {
    /// Delete all local learn/ and learn-state/ capture files
    Clear,
    /// Show or switch live friction capture (on|off|reset)
    Capture {
        /// New state: on, off, or reset
        state: Option<String>,
        /// Also write the change to user config
        #[arg(long)]
        save: bool,
    },
}

enum Parsed {
    Analyze { all: bool, since: Option<String>, min_occurrences: usize, output: Option<PathBuf>, json: bool },
    Clear,
    CaptureStatus,
    CaptureSet(Option<bool>),
}

fn parse(ctx: &VerbCtx, args: &[String]) -> Result<Parsed, UsageError> {
    let bad = || UsageError(USAGE.into());
    if let Some(first) = args.first().map(String::as_str) {
        match first {
            "clear" => {
                if args.len() != 1 || ctx.save {
                    return Err(bad());
                }
                return Ok(Parsed::Clear);
            }
            "capture" => {
                return match args[1..].iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
                    [] => {
                        if ctx.save {
                            Err(bad())
                        } else {
                            Ok(Parsed::CaptureStatus)
                        }
                    }
                    ["on"] => Ok(Parsed::CaptureSet(Some(true))),
                    ["off"] => Ok(Parsed::CaptureSet(Some(false))),
                    ["reset"] => Ok(Parsed::CaptureSet(None)),
                    _ => Err(bad()),
                };
            }
            _ => {}
        }
    }

    if ctx.save {
        return Err(bad());
    }

    let mut parsed = LearnArgs::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) => (f, Some(v.to_string())),
            None => (a.as_str(), None),
        };
        match flag {
            "--all" if inline.is_none() => parsed.all = true,
            "--json" if inline.is_none() => parsed.json = true,
            "--since" => {
                let v = inline.or_else(|| it.next().cloned()).ok_or_else(bad)?;
                if parsed.since.replace(v).is_some() {
                    return Err(bad());
                }
            }
            "--min-occurrences" => {
                let v = inline.or_else(|| it.next().cloned()).ok_or_else(bad)?;
                let n = v.parse::<usize>().ok().filter(|&n| n >= 1).ok_or_else(bad)?;
                parsed.min_occurrences = n;
            }
            "--output" => {
                let v = inline.or_else(|| it.next().cloned()).ok_or_else(bad)?;
                if v.is_empty() || parsed.output.replace(PathBuf::from(v)).is_some() {
                    return Err(bad());
                }
            }
            _ => return Err(bad()),
        }
    }

    Ok(Parsed::Analyze { all: parsed.all, since: parsed.since, min_occurrences: parsed.min_occurrences, output: parsed.output, json: parsed.json })
}

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

/// Resolves the effective `learn.capture` state and an optional source label for display.
pub(crate) fn capture_status(ctx: &VerbCtx, m: &Merged) -> (&'static str, Option<&'static str>) {
    if m.with_overrides(&Overrides { learn_capture: Some(true), ..Default::default() }).is_err() {
        return ("off", Some("team lock"));
    }
    if let Some(dir) = &ctx.session_dir {
        if let Some(b) = Overrides::load(dir).learn_capture {
            return (on_off(b), Some("session"));
        }
        if let Ok(v) = SessionView::load(dir) {
            return (on_off(v.learn_capture), Some("launch"));
        }
    }
    let b = zygo_config::resolve_learn_capture(m, m.config.user.default_profile.as_deref(), None, None, &Overrides::default());
    (on_off(b), None)
}

/// Runs `zygo learn` / `/zygo:learn` with an explicit optional `team` layer.
pub fn run(ctx: &VerbCtx, args: &[String], team: Option<toml::Table>) -> anyhow::Result<String> {
    match parse(ctx, args)? {
        Parsed::Clear => {
            let learn_removed = LearnStore::new(ctx.paths.learn_dir()).clear()?;
            let state_removed = clear_learn_state(&ctx.paths, ctx.session_dir.as_ref());
            let total = learn_removed.saturating_add(state_removed);
            Ok(format!("cleared {total} learn capture file(s)"))
        }
        Parsed::CaptureStatus => {
            let repo = repo_top();
            let m = base(ctx, "learn", team, repo.as_deref())?;
            let (state, source) = capture_status(ctx, &m);
            Ok(match source {
                Some(src) => format!("capture {state} ({src})"),
                None => format!("capture {state}"),
            })
        }
        Parsed::CaptureSet(val) => {
            let repo = repo_top();
            let m = base(ctx, "learn", team, repo.as_deref())?;
            let words = match val {
                Some(true) => "capture on".to_string(),
                Some(false) => "capture off".to_string(),
                None => "capture reset".to_string(),
            };
            set_session(ctx, &m, SessionChange { verb: "learn", words, setting: Setting::LearnCapture(val) })
        }
        Parsed::Analyze { all, since, min_occurrences, output, json } => {
            analyze(ctx, team, all, since.as_deref(), min_occurrences, output.as_deref(), json)
        }
    }
}

pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    run(ctx, args, super::verbs::team(ctx, "learn")?)
}

fn analyze(
    ctx: &VerbCtx,
    team: Option<toml::Table>,
    all: bool,
    since: Option<&str>,
    min_occurrences: usize,
    output: Option<&Path>,
    json_out: bool,
) -> anyhow::Result<String> {
    let since_ts = match since {
        Some(s) => Some(parse_since(s).map_err(|_| UsageError(format!("zygo learn: --since takes a date YYYY-MM-DD, not `{}`", zygo_core::esc(s))))?),
        None => None,
    };

    let cwd = std::env::current_dir().ok();
    let repo_root = repo_top();
    let scope_repo = if all { None } else { repo_root.clone().or_else(|| cwd.clone()) };
    let config_repo = repo_root.as_deref().or(cwd.as_deref());

    let m = base(ctx, "learn", team, config_repo)?;
    // Fail closed if the act-lite secret store exists and cannot be read or compiled.
    let compiled = compile_for_repo(&m.config.redaction, config_repo)?;
    let policy = DeadlinePolicy::default();

    let scan_opts = TranscriptScanOpts::from_env(scope_repo.clone(), since_ts);
    let mut events = scan_transcripts(&scan_opts, &compiled, &policy)?;

    let norm_scope = scope_repo.as_deref().map(normalize_path);
    let stored = LearnStore::new(ctx.paths.learn_dir()).read_all()?;
    for ev in stored {
        if since_ts.is_some_and(|cutoff| ev.ts < cutoff) {
            continue;
        }
        if let Some(want) = norm_scope.as_deref() {
            let Some(ref r) = ev.repo else { continue };
            if !path_matches_repo(Path::new(r), want) {
                continue;
            }
        }
        if let Some(redacted) = redact_event_fields(&ev, &compiled, &policy) {
            events.push(redacted);
        }
    }

    let report = aggregate(&events, min_occurrences);
    let md = render_markdown(&report, min_occurrences, all, since);
    let md = redact_final_output(&md, &compiled, &policy)?;

    let out = if json_out {
        let j = render_json(&report, min_occurrences, all, since);
        redact_final_output(&j, &compiled, &policy)?
    } else {
        md.clone()
    };

    if let Some(path) = output {
        write_atomic(path, md.as_bytes()).map_err(|e| anyhow!("zygo learn: cannot write {}: {e}", path.display()))?;
    }

    Ok(out)
}

// ---- Fail-closed secret redaction helpers ----

fn redact_strings_strict(strings: &mut [&mut String], compiled: &Compiled, policy: &DeadlinePolicy) -> bool {
    if strings.is_empty() {
        return true;
    }
    let mut val = Value::Array(strings.iter().map(|s| Value::String((*s).clone())).collect());
    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut cache = SessionCache::new(CachePool::new(SESSION_CAP_BYTES, SESSION_CAP_BYTES));
        redact(&mut val, compiled, &mut cache, policy)
    }));
    let Ok(Ok(_)) = res else {
        return false;
    };
    let Value::Array(out) = val else {
        return false;
    };
    if out.len() != strings.len() {
        return false;
    }
    for (dst, src) in strings.iter_mut().zip(out) {
        let Value::String(s) = src else {
            return false;
        };
        **dst = s;
    }
    true
}

fn redact_event_fields(ev: &FrictionEvent, compiled: &Compiled, policy: &DeadlinePolicy) -> Option<FrictionEvent> {
    let mut out = ev.clone();
    let mut session = out.session.clone();
    let mut repo = out.repo.clone();
    let ok = match &mut out.kind {
        FrictionKind::CliCorrection { program, failed_command, succeeded_command, .. } => {
            let mut fields: Vec<&mut String> = vec![&mut session, program, failed_command, succeeded_command];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            redact_strings_strict(&mut fields, compiled, policy)
        }
        FrictionKind::ContentRedaction { category, token, .. } => {
            let mut fields: Vec<&mut String> = vec![&mut session, category, token];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            redact_strings_strict(&mut fields, compiled, policy)
        }
        FrictionKind::GuardFriction { guard, level, tool, summary, next_category } => {
            let mut fields: Vec<&mut String> = vec![&mut session, guard, level, tool, summary];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            if let Some(n) = next_category.as_mut() {
                fields.push(n);
            }
            redact_strings_strict(&mut fields, compiled, policy)
        }
        FrictionKind::ShaperReadback { command, shaper, tool, pattern, range_kind } => {
            let mut fields: Vec<&mut String> = vec![&mut session, command, shaper, tool];
            if let Some(r) = repo.as_mut() {
                fields.push(r);
            }
            if let Some(p) = pattern.as_mut() {
                fields.push(p);
            }
            if let Some(rk) = range_kind.as_mut() {
                fields.push(rk);
            }
            redact_strings_strict(&mut fields, compiled, policy)
        }
    };
    if !ok || out.session != session {
        return None;
    }
    out.repo = repo;
    Some(out)
}

fn redact_final_output(text: &str, compiled: &Compiled, policy: &DeadlinePolicy) -> anyhow::Result<String> {
    let mut val = Value::String(text.to_string());
    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut cache = SessionCache::new(CachePool::new(SESSION_CAP_BYTES, SESSION_CAP_BYTES));
        redact(&mut val, compiled, &mut cache, policy)
    }));
    match res {
        Ok(Ok(_)) => match val {
            Value::String(s) => Ok(s),
            _ => Err(anyhow!("zygo learn: secret redaction failed")),
        },
        Ok(Err(e)) => Err(anyhow!("zygo learn: output dropped by secret redaction: {e}")),
        Err(_) => Err(anyhow!("zygo learn: secret redaction panicked")),
    }
}

// ---- Aggregation & rendering ----

#[derive(Debug, Default)]
struct Report {
    cli_corrections: Vec<CliFinding>,
    content_allow: Vec<ContentFinding>,
    content_episode: Vec<ContentFinding>,
    guard_friction: Vec<GuardFinding>,
    shaper_calibration: Vec<ShaperFinding>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct CliKey {
    program: String,
    failed_command: String,
    succeeded_command: String,
    error_kind: CliErrorKind,
}

#[derive(Debug, Clone)]
struct CliFinding {
    key: CliKey,
    count: usize,
}

#[derive(Debug, Clone)]
struct ContentFinding {
    token: String,
    categories: BTreeSet<String>,
    count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct GuardKey {
    guard: String,
    level: String,
    tool: String,
    next_category: Option<String>,
}

#[derive(Debug, Clone)]
struct GuardFinding {
    key: GuardKey,
    summary: String,
    count: usize,
}

#[derive(Debug, Clone)]
struct ShaperFinding {
    shaper: String,
    command: String,
    count: usize,
    tools: BTreeSet<String>,
    patterns: BTreeMap<String, usize>,
    ranges: BTreeMap<String, usize>,
}

fn norm_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn error_kind_label(k: CliErrorKind) -> &'static str {
    match k {
        CliErrorKind::UnknownFlag => "unknown_flag",
        CliErrorKind::WrongSubcommand => "wrong_subcommand",
        CliErrorKind::MissingArg => "missing_arg",
        CliErrorKind::WrongPath => "wrong_path",
        CliErrorKind::CommandNotFound => "command_not_found",
        CliErrorKind::Other => "other",
    }
}

fn aggregate(events: &[FrictionEvent], min_occurrences: usize) -> Report {
    let mut cli_map: BTreeMap<CliKey, usize> = BTreeMap::new();

    struct ContentAcc {
        token: String,
        categories: BTreeSet<String>,
        plain_count: usize,
        episode_count: usize,
    }
    let mut content_map: BTreeMap<String, ContentAcc> = BTreeMap::new();

    struct GuardAcc {
        summary: String,
        count: usize,
    }
    let mut guard_map: BTreeMap<GuardKey, GuardAcc> = BTreeMap::new();

    struct ShaperAcc {
        count: usize,
        tools: BTreeSet<String>,
        patterns: BTreeMap<String, usize>,
        ranges: BTreeMap<String, usize>,
    }
    let mut shaper_map: BTreeMap<(String, String), ShaperAcc> = BTreeMap::new();

    for ev in events {
        match &ev.kind {
            FrictionKind::CliCorrection { program, failed_command, succeeded_command, error_kind } => {
                let key = CliKey {
                    program: program.clone(),
                    failed_command: norm_ws(failed_command),
                    succeeded_command: norm_ws(succeeded_command),
                    error_kind: *error_kind,
                };
                *cli_map.entry(key).or_insert(0) += 1;
            }
            FrictionKind::ContentRedaction { category, token, active_episode } => {
                let norm = token.trim().to_ascii_lowercase();
                if norm.is_empty() {
                    continue;
                }
                let entry = content_map.entry(norm).or_insert_with(|| ContentAcc {
                    token: token.trim().to_string(),
                    categories: BTreeSet::new(),
                    plain_count: 0,
                    episode_count: 0,
                });
                entry.categories.insert(category.clone());
                if *active_episode {
                    entry.episode_count += 1;
                } else {
                    entry.plain_count += 1;
                }
            }
            FrictionKind::GuardFriction { guard, level, tool, summary, next_category } => {
                let key = GuardKey { guard: guard.clone(), level: level.clone(), tool: tool.clone(), next_category: next_category.clone() };
                let entry = guard_map.entry(key).or_insert_with(|| GuardAcc { summary: norm_ws(summary), count: 0 });
                entry.count += 1;
            }
            FrictionKind::ShaperReadback { command, shaper, tool, pattern, range_kind } => {
                let entry = shaper_map.entry((shaper.clone(), command.clone())).or_insert_with(|| ShaperAcc {
                    count: 0,
                    tools: BTreeSet::new(),
                    patterns: BTreeMap::new(),
                    ranges: BTreeMap::new(),
                });
                entry.count += 1;
                entry.tools.insert(tool.clone());
                if let Some(p) = pattern.as_deref().map(norm_ws).filter(|s| !s.is_empty()) {
                    *entry.patterns.entry(p).or_insert(0) += 1;
                }
                if let Some(rk) = range_kind.as_deref().filter(|s| !s.is_empty()) {
                    *entry.ranges.entry(rk.to_string()).or_insert(0) += 1;
                }
            }
        }
    }

    let mut cli_corrections: Vec<CliFinding> =
        cli_map.into_iter().filter(|(_, c)| *c >= min_occurrences).map(|(key, count)| CliFinding { key, count }).collect();
    cli_corrections.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));

    let mut content_allow = Vec::new();
    let mut content_episode = Vec::new();
    for acc in content_map.into_values() {
        if acc.episode_count > 0 {
            if acc.episode_count.saturating_add(acc.plain_count) >= min_occurrences {
                content_episode.push(ContentFinding { token: acc.token, categories: acc.categories, count: acc.episode_count + acc.plain_count });
            }
        } else if acc.plain_count >= min_occurrences {
            content_allow.push(ContentFinding { token: acc.token, categories: acc.categories, count: acc.plain_count });
        }
    }
    content_allow.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.token.cmp(&b.token)));
    content_episode.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.token.cmp(&b.token)));

    let mut guard_friction: Vec<GuardFinding> = guard_map
        .into_iter()
        .filter(|(_, acc)| acc.count >= min_occurrences)
        .map(|(key, acc)| GuardFinding { key, summary: acc.summary, count: acc.count })
        .collect();
    guard_friction.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.key.cmp(&b.key)));

    let mut shaper_calibration: Vec<ShaperFinding> = shaper_map
        .into_iter()
        .filter(|(_, acc)| acc.count >= min_occurrences)
        .map(|((shaper, command), acc)| ShaperFinding {
            shaper,
            command,
            count: acc.count,
            tools: acc.tools,
            patterns: acc.patterns,
            ranges: acc.ranges,
        })
        .collect();
    shaper_calibration.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.shaper.cmp(&b.shaper)).then_with(|| a.command.cmp(&b.command)));

    Report { cli_corrections, content_allow, content_episode, guard_friction, shaper_calibration }
}

fn code_span(s: &str) -> String {
    if !s.contains('`') {
        format!("`{s}`")
    } else {
        format!("`` {s} ``")
    }
}

fn render_markdown(r: &Report, min_occurrences: usize, all: bool, since: Option<&str>) -> String {
    let mut o = String::new();
    let scope = if all { "all projects" } else { "current repository" };
    let since_note = since.map_or_else(String::new, |d| format!(", since {d}"));
    let _ = writeln!(o, "# zygo learn ({scope}{since_note}, min-occurrences: {min_occurrences})\n");

    let _ = writeln!(o, "## 1. CLI corrections");
    if r.cli_corrections.is_empty() {
        let _ = writeln!(o, "_No recurring CLI corrections._\n");
    } else {
        for f in &r.cli_corrections {
            let _ = writeln!(
                o,
                "- **{}** ({}, {}x): avoid {} -> use {}",
                f.key.program,
                error_kind_label(f.key.error_kind),
                f.count,
                code_span(&f.key.failed_command),
                code_span(&f.key.succeeded_command),
            );
        }
        o.push('\n');
    }

    let _ = writeln!(o, "## 2. Content-redaction candidates");
    if r.content_allow.is_empty() && r.content_episode.is_empty() {
        let _ = writeln!(o, "_No recurring content-redaction findings._\n");
    } else {
        if !r.content_allow.is_empty() {
            let _ = writeln!(o, "False-positive candidates (no active loop/guard episode):");
            for f in &r.content_allow {
                let cats: Vec<_> = f.categories.iter().cloned().collect();
                let _ = writeln!(o, "- {} ({}, {}x)", code_span(&f.token), cats.join(", "), f.count);
            }
            let allow_list: Vec<String> = r.content_allow.iter().map(|f| format!("{:?}", f.token)).collect();
            let _ = writeln!(o, "\n```toml\n[redaction.content]\nallow = [{}]\n```", allow_list.join(", "));
        }
        if !r.content_episode.is_empty() {
            let _ = writeln!(o, "Episode-correlated tokens (do not auto-allow without review):");
            for f in &r.content_episode {
                let cats: Vec<_> = f.categories.iter().cloned().collect();
                let _ = writeln!(o, "- {} ({}, {}x during active episode)", code_span(&f.token), cats.join(", "), f.count);
            }
        }
        o.push('\n');
    }

    let _ = writeln!(o, "## 3. Guard friction");
    if r.guard_friction.is_empty() {
        let _ = writeln!(o, "_No recurring guard friction findings._\n");
    } else {
        for f in &r.guard_friction {
            let resolution = f.key.next_category.as_deref().unwrap_or("none");
            let summary_note = if f.summary.is_empty() { String::new() } else { format!(" — {}", f.summary) };
            let _ = writeln!(
                o,
                "- **{}** ({} on {}, {}x): resolved via {}{}",
                f.key.guard,
                f.key.level,
                f.key.tool,
                f.count,
                code_span(resolution),
                summary_note,
            );
        }
        o.push('\n');
    }

    let _ = writeln!(o, "## 4. Shaper calibration");
    if r.shaper_calibration.is_empty() {
        let _ = writeln!(o, "_No recurring shaper read-back findings._");
    } else {
        for f in &r.shaper_calibration {
            let mut details = Vec::new();
            if !f.patterns.is_empty() {
                let mut pats: Vec<_> = f.patterns.iter().collect();
                pats.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
                let list: Vec<String> = pats.into_iter().map(|(p, c)| format!("{} ({c}x)", code_span(p))).collect();
                details.push(format!("searched: {}", list.join(", ")));
            }
            if !f.ranges.is_empty() {
                let list: Vec<String> = f.ranges.iter().map(|(rk, c)| format!("{rk} ({c}x)")).collect();
                details.push(format!("ranges: {}", list.join(", ")));
            }
            let tail = if details.is_empty() { String::new() } else { format!(" — {}", details.join("; ")) };
            let _ = writeln!(o, "- **{}** ({}, {}x){}", f.shaper, f.command, f.count, tail);
        }
    }

    o.trim_end().to_string()
}

fn render_json(r: &Report, min_occurrences: usize, all: bool, since: Option<&str>) -> String {
    let cli: Vec<Value> = r
        .cli_corrections
        .iter()
        .map(|f| {
            json!({
                "program": f.key.program,
                "error_kind": error_kind_label(f.key.error_kind),
                "failed_command": f.key.failed_command,
                "succeeded_command": f.key.succeeded_command,
                "occurrences": f.count,
            })
        })
        .collect();
    let allow: Vec<Value> = r
        .content_allow
        .iter()
        .map(|f| {
            json!({
                "token": f.token,
                "categories": f.categories.iter().collect::<Vec<_>>(),
                "occurrences": f.count,
            })
        })
        .collect();
    let episode: Vec<Value> = r
        .content_episode
        .iter()
        .map(|f| {
            json!({
                "token": f.token,
                "categories": f.categories.iter().collect::<Vec<_>>(),
                "occurrences": f.count,
            })
        })
        .collect();
    let guards: Vec<Value> = r
        .guard_friction
        .iter()
        .map(|f| {
            json!({
                "guard": f.key.guard,
                "level": f.key.level,
                "tool": f.key.tool,
                "next_category": f.key.next_category,
                "summary": f.summary,
                "occurrences": f.count,
            })
        })
        .collect();
    let shapers: Vec<Value> = r
        .shaper_calibration
        .iter()
        .map(|f| {
            json!({
                "shaper": f.shaper,
                "command": f.command,
                "occurrences": f.count,
                "tools": f.tools.iter().collect::<Vec<_>>(),
                "patterns": f.patterns,
                "ranges": f.ranges,
            })
        })
        .collect();

    let body = json!({
        "scope": if all { "all" } else { "repo" },
        "since": since,
        "min_occurrences": min_occurrences,
        "cli_corrections": cli,
        "content_redaction": {
            "allow_candidates": allow,
            "episode_correlated": episode,
        },
        "guard_friction": guards,
        "shaper_calibration": shapers,
    });
    serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into())
}

// ---- Path matching ----

fn normalize_path(p: &Path) -> PathBuf {
    let lex = lexical_normalize(p);
    if let Ok(c) = zygo_core::paths::canonical(&lex) {
        return c;
    }
    for anc in lex.ancestors().skip(1) {
        if let Ok(c) = zygo_core::paths::canonical(anc)
            && let Ok(rel) = lex.strip_prefix(anc)
        {
            return c.join(rel);
        }
    }
    lex
}

fn lexical_normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

fn path_matches_repo(candidate: &Path, repo_root: &Path) -> bool {
    let cand = normalize_path(candidate);
    cand == repo_root || cand.starts_with(repo_root)
}

// ---- learn & learn-state cleanup (for `learn clear` and `zygo gc`) ----

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LearnGcStats {
    pub learn_files: usize,
    pub learn_bytes: u64,
    pub state_dirs: usize,
    pub state_bytes: u64,
}

fn is_real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.file_type().is_symlink() && m.file_type().is_dir())
}

fn dir_stats_no_follow(dir: &Path) -> (usize, u64, SystemTime) {
    fn walk(dir: &Path) -> (usize, u64, Option<SystemTime>) {
        let mut files = 0usize;
        let mut bytes = 0u64;
        let mut newest: Option<SystemTime> = None;
        let Ok(rd) = fs::read_dir(dir) else {
            return (0, 0, None);
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(m) = fs::symlink_metadata(&p) else { continue };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.file_type().is_dir() {
                let (f, b, t) = walk(&p);
                files = files.saturating_add(f);
                bytes = bytes.saturating_add(b);
                if let Some(t) = t {
                    newest = Some(newest.map_or(t, |cur| cur.max(t)));
                }
            } else if m.file_type().is_file() {
                files = files.saturating_add(1);
                bytes = bytes.saturating_add(m.len());
                if let Ok(t) = m.modified() {
                    newest = Some(newest.map_or(t, |cur| cur.max(t)));
                }
            }
        }
        (files, bytes, newest)
    }

    let (files, bytes, newest_file) = walk(dir);
    let newest = newest_file.unwrap_or_else(|| fs::symlink_metadata(dir).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH));
    (files, bytes, newest)
}

fn remove_dir_contents_no_follow(dir: &Path) -> usize {
    if !is_real_dir(dir) {
        return 0;
    }
    let mut removed = 0usize;
    let Ok(rd) = fs::read_dir(dir) else { return 0 };
    for entry in rd.flatten() {
        let p = entry.path();
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.file_type().is_symlink() {
            continue;
        }
        if m.file_type().is_dir() {
            removed = removed.saturating_add(remove_dir_contents_no_follow(&p));
            let _ = fs::remove_dir(&p);
        } else if m.file_type().is_file() && fs::remove_file(&p).is_ok() {
            removed = removed.saturating_add(1);
        }
    }
    let _ = fs::remove_dir(dir);
    removed
}

/// Removes `learn-state/` inside every non-symlink session directory under `paths.sessions_dir` and `current_session`.
pub(crate) fn clear_learn_state(paths: &Paths, current_session: Option<&SessionDir>) -> usize {
    let mut removed = 0usize;
    if is_real_dir(&paths.sessions_dir)
        && let Ok(rd) = fs::read_dir(&paths.sessions_dir)
    {
        for entry in rd.flatten() {
            let sdir = entry.path();
            if is_real_dir(&sdir) {
                removed = removed.saturating_add(remove_dir_contents_no_follow(&sdir.join("learn-state")));
            }
        }
    }
    if let Some(sd) = current_session
        && is_real_dir(&sd.root)
    {
        removed = removed.saturating_add(remove_dir_contents_no_follow(&sd.root.join("learn-state")));
    }
    removed
}

/// Prunes stale `learn/*.jsonl` and `sessions/*/learn-state` older than `max_age` on non-live sessions.
pub(crate) fn prune_learn_and_state(paths: &Paths, now: SystemTime, max_age: Duration, dry_run: bool) -> LearnGcStats {
    let mut stats = LearnGcStats::default();
    let cutoff = now.checked_sub(max_age).unwrap_or(SystemTime::UNIX_EPOCH);

    let learn_dir = paths.learn_dir();
    if is_real_dir(&learn_dir)
        && let Ok(rd) = fs::read_dir(&learn_dir)
    {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(m) = fs::symlink_metadata(&p) else { continue };
            if m.file_type().is_symlink() || !m.file_type().is_file() {
                continue;
            }
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                && live(&paths.sessions_dir.join(stem))
            {
                continue;
            }
            let modified = m.modified().unwrap_or(now);
            if modified < cutoff {
                let sz = m.len();
                if dry_run || fs::remove_file(&p).is_ok() {
                    stats.learn_files += 1;
                    stats.learn_bytes = stats.learn_bytes.saturating_add(sz);
                }
            }
        }
        if !dry_run {
            let _ = fs::remove_dir(&learn_dir);
        }
    }

    if is_real_dir(&paths.sessions_dir)
        && let Ok(rd) = fs::read_dir(&paths.sessions_dir)
    {
        for entry in rd.flatten() {
            let sdir = entry.path();
            if !is_real_dir(&sdir) || live(&sdir) {
                continue;
            }
            let ls_dir = sdir.join("learn-state");
            if !is_real_dir(&ls_dir) {
                continue;
            }
            let (_, bytes, newest) = dir_stats_no_follow(&ls_dir);
            if newest < cutoff {
                if dry_run {
                    stats.state_dirs += 1;
                    stats.state_bytes = stats.state_bytes.saturating_add(bytes);
                } else {
                    let _ = remove_dir_contents_no_follow(&ls_dir);
                    if !ls_dir.exists() {
                        stats.state_dirs += 1;
                        stats.state_bytes = stats.state_bytes.saturating_add(bytes);
                    }
                }
            }
        }
    }

    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cmd::compact::tests::ctx;
    use crate::cmd::verbs::tests::{usage_text, v};

    #[test]
    fn parse_rejects_bad_flags_and_accepts_valid_forms() {
        let d = tempfile::tempdir().unwrap();
        let c = ctx(d.path(), None);
        assert!(matches!(parse(&c, &v(&[])).unwrap(), Parsed::Analyze { all: false, min_occurrences: 2, .. }));
        assert!(matches!(
            parse(&c, &v(&["--all", "--min-occurrences=3", "--json"])).unwrap(),
            Parsed::Analyze { all: true, min_occurrences: 3, json: true, .. }
        ));
        assert!(matches!(parse(&c, &v(&["clear"])).unwrap(), Parsed::Clear));
        assert!(matches!(parse(&c, &v(&["capture"])).unwrap(), Parsed::CaptureStatus));
        assert!(matches!(parse(&c, &v(&["capture", "on"])).unwrap(), Parsed::CaptureSet(Some(true))));
        assert!(matches!(parse(&c, &v(&["capture", "off"])).unwrap(), Parsed::CaptureSet(Some(false))));
        assert!(matches!(parse(&c, &v(&["capture", "reset"])).unwrap(), Parsed::CaptureSet(None)));

        for bad in [&["--min-occurrences", "0"][..], &["capture", "maybe"], &["clear", "extra"], &["--bogus"]] {
            assert!(parse(&c, &v(bad)).is_err(), "{bad:?}");
        }
        let with_save = VerbCtx { save: true, ..ctx(d.path(), None) };
        assert!(parse(&with_save, &v(&["clear"])).is_err());
        assert!(parse(&with_save, &v(&["capture"])).is_err());
        assert!(parse(&with_save, &v(&[])).is_err());
        assert!(parse(&with_save, &v(&["capture", "on"])).is_ok());
    }

    #[test]
    fn capture_round_trip_and_usage_errors() {
        let d = tempfile::tempdir().unwrap();
        let (h, sid, dir) = crate::cmd::compact::tests::proxy(d.path());
        let c = ctx(d.path(), Some(&dir));
        assert_eq!(run(&c, &v(&["capture", "on"]), None).unwrap(), "learn capture on for this session");
        assert_eq!(Overrides::load(&SessionDir::new(dir.clone())).learn_capture, Some(true));
        assert!(h.session(&sid).unwrap().learn_capture());
        assert_eq!(run(&c, &v(&["capture"]), None).unwrap(), "capture on (session)");
        assert_eq!(run(&c, &v(&["capture", "reset"]), None).unwrap(), "learn capture reset for this session");
        assert_eq!(Overrides::load(&SessionDir::new(dir)).learn_capture, None);
        assert!(!h.session(&sid).unwrap().learn_capture());
        assert_eq!(
            usage_text(run(&ctx(d.path(), None), &v(&["capture", "on"]), None)),
            "zygo learn: not in a zygo session; add --save to change user config"
        );
    }

    #[test]
    fn fail_closed_on_block_secret_in_output() {
        let mut cfg = zygo_redact::learn::default_redaction_config();
        cfg.pattern.push(zygo_config::RedactionPattern {
            id: "blk".into(),
            pattern: "SECRETBLK_[0-9]{4}".into(),
            action: zygo_config::Action::Block,
            description: String::new(),
        });
        let compiled = zygo_redact::compile(&cfg).unwrap();
        let blk = format!("SECRETBLK_{}", 9876);
        assert!(redact_final_output(&format!("ok {blk}"), &compiled, &DeadlinePolicy::default()).is_err());
        assert_eq!(redact_final_output("clean text", &compiled, &DeadlinePolicy::default()).unwrap(), "clean text");
    }
}
