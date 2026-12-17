//! Session exit summary and resume command formatting for interactive TTY launches.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use zygo_config::Catalog;
use zygo_core::paths::Paths;
use zygo_core::session_view::Member;
use zygo_core::statusline::Icons;
use zygo_core::tokens::BYTES_PER_TOKEN;
use zygo_core::{esc, Agent};
use zygo_hooks::statusline::render::{color_mode, icon_set_with, ColorMode, IconSet};
use zygo_hooks::statusline::{pct, short};
use zygo_proxy::client::WindowArg;
use zygo_usage::{Filter, Rates, Savings, Store, Summary};

use crate::client::adapter_for;
use crate::env::Env;
use crate::launcher::{resume_argv, AgentSession};

/// Gate for printing the exit summary: only on a TTY after the agent spawned, without SIGTERM/SIGHUP, and never in print mode.
pub fn should_print(tty: bool, spawned: bool, received: bool, is_print: bool) -> bool {
    tty && spawned && !received && !is_print
}

/// Resolves the effective client config directory from `env` and `cwd` using the client descriptor's `config_dir_env`.
pub(crate) fn effective_config_dir(agent: Agent, env: &Env, cwd: &Path) -> Option<PathBuf> {
    let var = agent.spec().config_dir_env?;
    let val = env.get(var).filter(|v| !v.is_empty())?;
    let p = PathBuf::from(val);
    Some(if p.is_absolute() { p } else { cwd.join(p) })
}

/// Resolves the agent's own session id for the resume command in priority order:
/// 1. `restored_agent_session` captured in `RestoreStore` before cleanup (covers OpenCode capture and Claude `/clear` / `-c`)
/// 2. Member record from workspace state (for non-direct workspace pane members)
/// 3. Pre-assigned or resumed session id from `LaunchOpts.agent_session`
/// 4. Explicit session id flag passed in `orig_args`
pub(crate) fn resolve_agent_session(
    agent: Agent,
    session: &str,
    restored_agent_session: Option<String>,
    member: Option<&Member>,
    paths: &Paths,
    launch_agent_session: Option<&AgentSession>,
    orig_args: &[String],
) -> Option<String> {
    let non_empty = |s: String| (!s.is_empty()).then_some(s);

    if let Some(id) = restored_agent_session.and_then(non_empty) {
        return Some(id);
    }
    if let Some(m) = member.filter(|m| !m.direct)
        && let Ok(Some(ws)) = zygo_workspace::state::Store::open(paths, &m.ws_id).read()
        && let Some(rec) = ws.members.get(&m.pane)
        && (rec.zygo_session.as_deref() == Some(session) || rec.pending.as_ref().is_some_and(|p| p.zygo_session == session))
        && let Some(id) = rec.agent_session.clone().and_then(non_empty)
    {
        return Some(id);
    }
    match launch_agent_session {
        Some(AgentSession::Preassign(id) | AgentSession::Resume(id)) if !id.is_empty() => return Some(id.clone()),
        _ => {}
    }
    let id_flags = agent.spec().session_id_flags;
    zygo_workspace::args::occurrences(agent, orig_args)
        .into_iter()
        .find(|o| id_flags.contains(&o.name) && o.values.len() == 1)
        .and_then(|o| o.values.into_iter().next())
        .and_then(non_empty)
}

/// Returns whether a shell argument token can be printed bare without quoting.
fn is_bare_safe(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,".contains(c) || (cfg!(windows) && c == '\\'))
}

/// Formats raw bytes as one shell word for copy-paste, escaping control characters and quotes.
pub(crate) fn shell_word(s: &OsStr) -> String {
    let b = s.as_encoded_bytes();
    if let Ok(t) = std::str::from_utf8(b) {
        if is_bare_safe(t) {
            return t.to_string();
        }
        if !cfg!(windows) && esc(t) == t {
            return format!("'{}'", t.replace('\'', r"'\''"));
        }
        if cfg!(windows) {
            let clean = esc(t).replace('"', "\"\"");
            return format!("\"{clean}\"");
        }
    }
    if cfg!(windows) {
        let lossy = String::from_utf8_lossy(b);
        let clean = esc(&lossy).replace('"', "\"\"");
        return format!("\"{clean}\"");
    }
    let mut o = String::from("$'");
    for chunk in b.utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\\' => o.push_str(r"\\"),
                '\'' => o.push_str(r"\'"),
                c if esc(&c.to_string()) != c.to_string() => {
                    for x in c.to_string().bytes() {
                        o.push_str(&format!("\\x{x:02x}"));
                    }
                }
                c => o.push(c),
            }
        }
        for x in chunk.invalid() {
            o.push_str(&format!("\\x{x:02x}"));
        }
    }
    o.push('\'');
    o
}

/// Inputs needed to reconstruct the full `zygo <verb> ...` command to resume a session.
pub struct ResumeInput<'a> {
    pub profile: Option<&'a str>,
    pub server: Option<&'a str>,
    pub compact: Option<WindowArg>,
    pub statusline_program: Option<&'a str>,
    pub learn_capture: Option<bool>,
    pub yolo: bool,
    pub config_dir: Option<&'a Path>,
    pub name: Option<&'a str>,
    pub orig_args: &'a [String],
    pub cwd: &'a Path,
}

/// Builds the full shell command to resume `agent_session` with the launch's configuration and repeatable flags.
pub fn build_resume_command(agent: Agent, agent_session: &str, input: &ResumeInput<'_>) -> String {
    let spec = agent.spec();
    let word = |v: &str| shell_word(OsStr::new(v));
    let mut parts: Vec<String> = Vec::new();

    if let (Some(var), Some(dir)) = (spec.config_dir_env, input.config_dir)
        && spec.id != crate::client::claude_code::ID
    {
        if cfg!(windows) {
            let clean = esc(&dir.to_string_lossy()).replace('"', "\"\"");
            parts.push(format!("set \"{var}={clean}\" &&"));
        } else {
            parts.push(format!("{var}={}", shell_word(dir.as_os_str())));
        }
    }

    parts.push("zygo".to_string());
    parts.push(spec.verb.to_string());

    if let Some(p) = input.profile {
        parts.push("--profile".to_string());
        parts.push(word(p));
    }
    if let Some(s) = input.server {
        parts.push("--server".to_string());
        parts.push(word(s));
    }
    match input.compact {
        Some(WindowArg::Tokens(n)) => {
            parts.push("--compact".to_string());
            parts.push(n.to_string());
        }
        Some(WindowArg::Off) => {
            parts.push("--compact".to_string());
            parts.push("off".to_string());
        }
        None => {}
    }
    if let Some(p) = input.statusline_program {
        parts.push("--statusline-program".to_string());
        parts.push(word(p));
    }
    if let Some(b) = input.learn_capture {
        parts.push("--learn-capture".to_string());
        parts.push(if b { "on" } else { "off" }.to_string());
    }
    if input.yolo {
        parts.push("--yolo".to_string());
    }
    if let Some(dir) = input.config_dir
        && spec.id == crate::client::claude_code::ID
    {
        parts.push("--config-dir".to_string());
        parts.push(shell_word(dir.as_os_str()));
    }
    if let Some(name) = input.name {
        parts.push("--name".to_string());
        parts.push(word(name));
    }

    let kept = zygo_workspace::args::filter_from(agent, input.orig_args, input.cwd).kept;
    let real_adapter = adapter_for(agent, PathBuf::new());
    let (args, inserted) = resume_argv(real_adapter.as_ref(), &kept, agent_session);

    parts.push("--".to_string());
    for (i, a) in args.iter().enumerate() {
        let formatted = match a.split_once('=') {
            Some((f, v)) if inserted.contains(&i) => format!("{f}={}", word(v)),
            _ => word(a),
        };
        parts.push(formatted);
    }

    parts.join(" ")
}

/// Formats elapsed session duration for the exit summary header.
pub fn format_duration(d: Duration) -> String {
    let total = d.as_secs();
    if total < 60 {
        format!("{total}s")
    } else if total < 3600 {
        format!("{}m {:02}s", total / 60, total % 60)
    } else {
        format!("{}h {:02}m {:02}s", total / 3600, (total % 3600) / 60, total % 60)
    }
}

/// Visual styling of the exit summary, mirroring the status line's `NO_COLOR` and icon-set rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummaryStyle {
    pub color: ColorMode,
    pub icons: IconSet,
}

impl SummaryStyle {
    pub const fn plain() -> Self {
        SummaryStyle { color: ColorMode::Off, icons: IconSet::Plain }
    }

    pub fn from_env(env: &Env, icons: Option<Icons>) -> Self {
        let get = |k: &str| env.get(k).map(OsStr::to_os_string);
        SummaryStyle { color: color_mode(&get), icons: icon_set_with(&get, icons) }
    }
}

/// Session metadata needed to format the exit summary header.
pub struct SummaryInput<'a> {
    pub session: &'a str,
    pub agent: Agent,
    pub profile: Option<&'a str>,
    pub duration: Option<Duration>,
}

fn usd(v: f64) -> String {
    let a = format!("{:.4}", v.abs());
    if v < 0.0 && a != "0.0000" {
        format!("≈-${a}")
    } else {
        format!("≈${a}")
    }
}

fn row(label: &str, value: &str, colored: bool) -> String {
    if colored {
        format!("  \x1b[2m{label:<7}\x1b[0m  {value}")
    } else {
        format!("  {label:<7}  {value}")
    }
}

/// Formats the session exit summary lines and optional resume command line.
pub fn format_summary(input: &SummaryInput<'_>, summary: &Summary, savings: &Savings, resume: Option<&str>, style: SummaryStyle) -> Vec<String> {
    let colored = style.color != ColorMode::Off;
    let logo = if style.icons == IconSet::Nerd { "\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}" } else { "zygo" };
    let verb = input.agent.spec().verb;

    let mut header = if colored {
        format!("\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m \x1b[1;97m{logo}\x1b[0m  \x1b[1m{verb}\x1b[0m")
    } else {
        format!("{logo}  {verb}")
    };
    if let Some(p) = input.profile {
        if colored {
            header.push_str(&format!(" \x1b[2m·\x1b[0m \x1b[36mprofile {}\x1b[0m", esc(p)));
        } else {
            header.push_str(&format!(" · profile {}", esc(p)));
        }
    }
    if let Some(d) = input.duration {
        if colored {
            header.push_str(&format!(" \x1b[2m·\x1b[0m {}", format_duration(d)));
        } else {
            header.push_str(&format!(" · {}", format_duration(d)));
        }
    }
    if colored {
        header.push_str(&format!(" \x1b[2m· {}\x1b[0m", esc(input.session)));
    } else {
        header.push_str(&format!(" · {}", esc(input.session)));
    }

    let mut lines = vec![String::new(), header];

    let usage_val = if summary.requests == 0 {
        if colored {
            "\x1b[2m0 requests\x1b[0m".to_string()
        } else {
            "0 requests".to_string()
        }
    } else {
        let sep = if colored { " \x1b[2m·\x1b[0m " } else { " · " };
        let reqs = if summary.requests == 1 { "1 request".to_string() } else { format!("{} requests", summary.requests) };
        let mut val = format!("{reqs}{sep}{} in, {} out", short(summary.input_tokens), short(summary.output_tokens));
        if summary.cache_read_tokens > 0 && summary.cache_write_tokens > 0 {
            val.push_str(&format!(
                "{sep}{} cache ({}), {} write",
                short(summary.cache_read_tokens),
                pct(Some(summary.cache_read_share)),
                short(summary.cache_write_tokens)
            ));
        } else if summary.cache_read_tokens > 0 {
            val.push_str(&format!("{sep}{} cache ({})", short(summary.cache_read_tokens), pct(Some(summary.cache_read_share))));
        } else if summary.cache_write_tokens > 0 {
            val.push_str(&format!("{sep}{} cache write", short(summary.cache_write_tokens)));
        }
        if colored {
            val.push_str(&format!("{sep}\x1b[1m${:.4}\x1b[0m", summary.estimated_usd));
        } else {
            val.push_str(&format!("{sep}${:.4}", summary.estimated_usd));
        }
        val
    };
    lines.push(row("usage", &usage_val, colored));

    if !summary.by_role_model.is_empty() {
        let mut by_model: BTreeMap<&str, u64> = BTreeMap::new();
        for r in &summary.by_role_model {
            *by_model.entry(r.model.as_str()).or_default() += r.requests;
        }
        let mut sorted: Vec<(&str, u64)> = by_model.into_iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let list: Vec<String> =
            sorted.into_iter().map(|(m, n)| if colored { format!("{} \x1b[2m({n})\x1b[0m", esc(m)) } else { format!("{} ({n})", esc(m)) }).collect();
        lines.push(row("models", &list.join(", "), colored));
    }

    if summary.bytes_trimmed > 0 || savings.kept_out_tokens > 0 || savings.views > 0 {
        if savings.kept_out_tokens > 0 {
            let tok = short(savings.kept_out_tokens as u64);
            let mut val = if colored { format!("\x1b[32m{tok} tokens kept out\x1b[0m") } else { format!("{tok} tokens kept out") };
            if savings.spend_usd.abs() >= 0.00005 {
                if colored {
                    val.push_str(&format!(" \x1b[2m({} avoided)\x1b[0m", usd(savings.spend_usd)));
                } else {
                    val.push_str(&format!(" ({} avoided)", usd(savings.spend_usd)));
                }
            }
            lines.push(row("savings", &val, colored));
        } else if summary.bytes_trimmed > 0 {
            let tok = short(summary.bytes_trimmed.div_ceil(BYTES_PER_TOKEN));
            let val = if colored { format!("\x1b[32m{tok} tokens trimmed\x1b[0m") } else { format!("{tok} tokens trimmed") };
            lines.push(row("savings", &val, colored));
        }
    }

    let total_guards: u64 = summary.guard_events.values().flat_map(|m| m.values()).copied().sum();
    if summary.compactions_observed > 0 || total_guards > 0 {
        let mut parts = Vec::new();
        if summary.compactions_observed > 0 {
            let n = summary.compactions_observed;
            parts.push(if n == 1 { "1 compaction".to_string() } else { format!("{n} compactions") });
        }
        if total_guards > 0 {
            parts.push(if total_guards == 1 { "1 guard event".to_string() } else { format!("{total_guards} guard events") });
        }
        let joined = parts.join(", ");
        let val = if colored { format!("\x1b[33m{joined}\x1b[0m") } else { joined };
        lines.push(row("events", &val, colored));
    }

    if let Some(cmd) = resume {
        let val = if colored { format!("\x1b[36m{cmd}\x1b[0m") } else { cmd.to_string() };
        lines.push(row("resume", &val, colored));
    }

    lines
}

/// Pricing lookup matching `zygo usage` (`crates/zygo/src/cmd/usage.rs::rates`).
fn catalog_rates(catalog: &Catalog, model: &str, provider: &str, prompt: u64) -> Option<Rates> {
    let row = catalog.get(model)?;
    let p = row
        .provider
        .iter()
        .find(|p| p.name == provider)
        .and_then(|p| p.price_usd_per_mtok.as_ref())
        .or_else(|| row.provider.iter().find_map(|p| p.price_usd_per_mtok.as_ref()))?;
    Some(match &p.long_context {
        Some(l) if prompt > l.above => Rates { input: l.input, cache_read: l.cache_read, write: l.cache_write_5m.unwrap_or(l.cache_write) },
        _ => Rates { input: p.input, cache_read: p.cache_read, write: p.cache_write_5m.unwrap_or(p.cache_write) },
    })
}

/// Queries the usage database fail-open for `input.session` and formats the exit summary and resume command.
pub fn collect_and_format(
    paths: &Paths,
    catalog: &Catalog,
    input: &SummaryInput<'_>,
    resume_input: &ResumeInput<'_>,
    agent_session: Option<&str>,
    style: SummaryStyle,
) -> Vec<String> {
    let price = |m: &str, pv: &str, n: u64| catalog_rates(catalog, m, pv, n);
    let f = Filter { session: Some(input.session.to_string()), since: None };
    let (summary, savings) = if paths.usage_db.exists() {
        Store::open_read_only(&paths.usage_db).and_then(|st| st.report(&f, &price)).unwrap_or_default()
    } else {
        (Summary::default(), Savings::default())
    };
    let resume = agent_session.map(|id| build_resume_command(input.agent, id, resume_input));
    format_summary(input, &summary, &savings, resume.as_deref(), style)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zygo_usage::RoleModel;

    fn claude() -> Agent {
        "claude-code".parse().unwrap()
    }

    fn opencode() -> Agent {
        "opencode".parse().unwrap()
    }

    #[test]
    fn gate_requires_tty_spawned_no_signal_and_not_print_mode() {
        assert!(should_print(true, true, false, false));
        assert!(!should_print(false, true, false, false));
        assert!(!should_print(true, false, false, false));
        assert!(!should_print(true, true, true, false));
        assert!(!should_print(true, true, false, true));
    }

    #[test]
    fn duration_formats_seconds_minutes_and_hours() {
        assert_eq!(format_duration(Duration::from_secs(0)), "0s");
        assert_eq!(format_duration(Duration::from_secs(42)), "42s");
        assert_eq!(format_duration(Duration::from_secs(60)), "1m 00s");
        assert_eq!(format_duration(Duration::from_secs(252)), "4m 12s");
        assert_eq!(format_duration(Duration::from_secs(3600)), "1h 00m 00s");
        assert_eq!(format_duration(Duration::from_secs(3665)), "1h 01m 05s");
    }

    #[test]
    fn shell_word_keeps_safe_tokens_bare_and_quotes_special_chars() {
        assert_eq!(shell_word(OsStr::new("fast")), "fast");
        assert_eq!(shell_word(OsStr::new("https://example.invalid")), "https://example.invalid");
        assert_eq!(shell_word(OsStr::new("abc-123_def")), "abc-123_def");
        if !cfg!(windows) {
            assert_eq!(shell_word(OsStr::new("/a b/c")), "'/a b/c'");
            assert_eq!(shell_word(OsStr::new("it's")), "'it'\\''s'");
            assert_eq!(shell_word(OsStr::new("bad\n\u{1b}[31m")), "$'bad\\x0a\\x1b[31m'");
        }
    }

    #[test]
    fn build_resume_command_claude_bare_and_with_all_flags() {
        let bare = ResumeInput {
            profile: None,
            server: None,
            compact: None,
            statusline_program: None,
            learn_capture: None,
            yolo: false,
            config_dir: None,
            name: None,
            orig_args: &[],
            cwd: Path::new("/tmp"),
        };
        assert_eq!(build_resume_command(claude(), "abc-123", &bare), "zygo claude -- --resume=abc-123");

        let orig = vec![
            "--model".into(),
            "opus".into(),
            "--session-id".into(),
            "old-id".into(),
            "-r".into(),
            "older".into(),
            "-c".into(),
            "fix the bug".into(),
        ];
        let full = ResumeInput {
            profile: Some("fast"),
            server: Some("https://s.invalid"),
            compact: Some(WindowArg::Tokens(600_000)),
            statusline_program: Some("hub"),
            learn_capture: Some(false),
            yolo: true,
            config_dir: Some(Path::new("/tmp/my acct")),
            name: Some("dev"),
            orig_args: &orig,
            cwd: Path::new("/tmp"),
        };
        let cmd = build_resume_command(claude(), "new-id", &full);
        if !cfg!(windows) {
            assert_eq!(
                cmd,
                "zygo claude --profile fast --server https://s.invalid --compact 600000 --statusline-program hub --learn-capture off --yolo --config-dir '/tmp/my acct' --name dev -- --resume=new-id --model opus"
            );
        }
    }

    #[test]
    fn build_resume_command_opencode_places_session_and_strips_old_flags() {
        let orig = vec!["-s".into(), "old_s".into(), "--model".into(), "gpt-5".into()];
        let input = ResumeInput {
            profile: Some("fast"),
            server: None,
            compact: Some(WindowArg::Off),
            statusline_program: None,
            learn_capture: Some(true),
            yolo: false,
            config_dir: None,
            name: None,
            orig_args: &orig,
            cwd: Path::new("/tmp"),
        };
        assert_eq!(
            build_resume_command(opencode(), "ses_1", &input),
            "zygo opencode --profile fast --compact off --learn-capture on -- --session=ses_1 --model gpt-5"
        );
    }

    #[test]
    fn format_summary_zero_requests_plain() {
        let input = SummaryInput { session: "01JXYZ", agent: claude(), profile: None, duration: Some(Duration::from_secs(5)) };
        let lines = format_summary(&input, &Summary::default(), &Savings::default(), Some("zygo claude -- --resume=abc"), SummaryStyle::plain());
        assert_eq!(lines, ["", "zygo  claude · 5s · 01JXYZ", "  usage    0 requests", "  resume   zygo claude -- --resume=abc",]);
        assert!(!lines.join("\n").contains('\x1b'));
    }

    #[test]
    fn format_summary_full_plain_with_models_savings_events_and_escaping() {
        let input = SummaryInput { session: "01JXYZ\n", agent: claude(), profile: Some("fast\u{1b}"), duration: Some(Duration::from_secs(252)) };
        let mut guard_events = BTreeMap::new();
        let mut levels = BTreeMap::new();
        levels.insert("warn".to_string(), 2);
        guard_events.insert("diff".to_string(), levels);
        let summary = Summary {
            requests: 12,
            input_tokens: 45_200,
            output_tokens: 8_100,
            cache_read_tokens: 310_400,
            cache_write_tokens: 1_200,
            cache_read_share: 0.87,
            estimated_usd: 0.4215,
            bytes_trimmed: 16_000,
            compaction_signals: 0,
            compactions_observed: 1,
            by_role_model: vec![
                RoleModel { role: "review".into(), model: "claude-haiku".into(), requests: 3, ..Default::default() },
                RoleModel { role: "lead".into(), model: "claude-sonnet".into(), requests: 9, ..Default::default() },
            ],
            guard_events,
        };
        let savings = Savings { kept_out_tokens: 18_400, spend_usd: 0.1234, ..Default::default() };
        let lines = format_summary(&input, &summary, &savings, Some("zygo claude --profile fast -- --resume=abc"), SummaryStyle::plain());
        assert_eq!(
            lines,
            [
                "",
                "zygo  claude · profile fast\\u{1b} · 4m 12s · 01JXYZ\\n",
                "  usage    12 requests · 45k in, 8k out · 310k cache (87%), 1k write · $0.4215",
                "  models   claude-sonnet (9), claude-haiku (3)",
                "  savings  18k tokens kept out (≈$0.1234 avoided)",
                "  events   1 compaction, 2 guard events",
                "  resume   zygo claude --profile fast -- --resume=abc",
            ]
        );
        assert!(!lines.join("\n").contains('\x1b'));
    }

    #[test]
    fn format_summary_colored_nerd_includes_brand_stripe_and_clean_resume_cmd() {
        let input = SummaryInput { session: "01JXYZ", agent: claude(), profile: Some("fast"), duration: Some(Duration::from_secs(90)) };
        let mut guard_events = BTreeMap::new();
        let mut levels = BTreeMap::new();
        levels.insert("block".to_string(), 1);
        guard_events.insert("diff".to_string(), levels);
        let summary = Summary {
            requests: 2,
            input_tokens: 2_000,
            output_tokens: 500,
            cache_read_tokens: 4_000,
            cache_read_share: 0.67,
            estimated_usd: 0.015,
            compactions_observed: 1,
            by_role_model: vec![RoleModel { role: "lead".into(), model: "claude-sonnet".into(), requests: 2, ..Default::default() }],
            guard_events,
            ..Default::default()
        };
        let savings = Savings { kept_out_tokens: 3_000, spend_usd: 0.01, ..Default::default() };
        let style = SummaryStyle { color: ColorMode::Ansi256, icons: IconSet::Nerd };
        let resume_cmd = "zygo claude --profile fast -- --resume=abc";
        let lines = format_summary(&input, &summary, &savings, Some(resume_cmd), style);
        assert_eq!(lines[0], "");
        assert!(lines[1].starts_with("\x1b[31m▌\x1b[33m▌\x1b[36m▌\x1b[0m \x1b[1;97m\u{1d607}\u{1d606}\u{1d5f4}\u{1d5fc}\x1b[0m"), "{}", lines[1]);
        assert!(lines[1].contains("\x1b[36mprofile fast\x1b[0m"), "{}", lines[1]);
        assert!(lines[2].contains("\x1b[1m$0.0150\x1b[0m"), "{}", lines[2]);
        assert!(lines[4].contains("\x1b[32m3k tokens kept out\x1b[0m"), "{}", lines[4]);
        assert!(lines[5].contains("\x1b[33m1 compaction, 1 guard event\x1b[0m"), "{}", lines[5]);
        assert_eq!(lines[6], format!("  \x1b[2mresume \x1b[0m  \x1b[36m{resume_cmd}\x1b[0m"));
    }

    #[test]
    fn format_summary_falls_back_to_bytes_trimmed_when_kept_out_is_zero() {
        let input = SummaryInput { session: "01JXYZ", agent: opencode(), profile: None, duration: None };
        let summary = Summary { requests: 1, input_tokens: 500, output_tokens: 100, bytes_trimmed: 40_000, ..Default::default() };
        let lines = format_summary(&input, &summary, &Savings::default(), None, SummaryStyle::plain());
        assert_eq!(lines, ["", "zygo  opencode · 01JXYZ", "  usage    1 request · 500 in, 100 out · $0.0000", "  savings  10k tokens trimmed",]);
    }

    #[test]
    fn summary_style_from_env_respects_no_color_nerd_font_and_config_icons() {
        let env = |pairs: &[(&str, &str)]| Env(pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect());

        let s = SummaryStyle::from_env(&env(&[("NO_COLOR", "1")]), None);
        assert_eq!(s.color, ColorMode::Off);

        let s = SummaryStyle::from_env(&env(&[("ZYGO_NERD_FONT", "0")]), Some(Icons::Nerd));
        assert_eq!(s.icons, IconSet::Plain);

        let s = SummaryStyle::from_env(&env(&[("ZYGO_NERD_FONT", "1")]), Some(Icons::Plain));
        assert_eq!(s.icons, IconSet::Nerd);

        let s = SummaryStyle::from_env(&env(&[]), Some(Icons::Plain));
        assert_eq!(s.icons, IconSet::Plain);

        let s = SummaryStyle::from_env(&env(&[]), Some(Icons::Nerd));
        assert_eq!(s.icons, IconSet::Nerd);
    }
}
