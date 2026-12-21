//! `zygo status` and `/zygo:status` (§17, §17.1), and the plan lines (SL§6.9).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zygo_config::Merged;
use zygo_core::session_view::SessionView;
use zygo_core::tokens::BYTES_PER_TOKEN;
use zygo_core::update_state::{read_client, read_zygo, ClientResult, Zygo};
use zygo_core::ClientSpec;
use zygo_hooks::statusline::phase;
use zygo_hooks::statusline::render::{run_time_text, spend_text};
use zygo_hooks::statusline::{pct, short, trimmed};
use zygo_plugins::check::esc;
use zygo_proxy::client::{ClientError, SessionClient, SessionStatus, WindowArg};
use zygo_work::policy::Policy;
use zygo_work::{current, repo};

use super::compact::client_timeout;
use super::verbs::VerbCtx;

/// The top of the checkout holding the working directory, found within 2 s.
pub fn repo_top() -> Option<PathBuf> {
    let cwd = std::env::current_dir().ok()?;
    repo::checkout(&cwd, Instant::now() + Duration::from_secs(2)).map(|c| c.top)
}

/// C7: the CLI form inside a session (a session dir, where the window comes from; §8.4) prints no window number.
pub fn hide_window(ctx: &VerbCtx) -> bool {
    !ctx.slash && ctx.session_dir.is_some()
}

/// The config with the team layer (§14 note 2026-11-19: every config-reading verb) and the session overrides (layer 7),
/// each applied on its own ([`super::verbs::with_session`]). Errors start `zygo status: `.
pub(crate) fn merged(ctx: &VerbCtx, repo: Option<&Path>) -> anyhow::Result<Merged> {
    let m = super::verbs::base(ctx, "status", super::verbs::team(ctx, "status")?, repo)?;
    Ok(super::verbs::with_session(m, ctx.session_dir.as_ref()).0)
}

/// `None` outside a session.
pub(crate) fn session_status(ctx: &VerbCtx) -> Option<Result<SessionStatus, ClientError>> {
    let dir = ctx.session_dir.as_ref()?;
    Some(SessionClient::from_session_dir(&dir.root).and_then(|c| c.timeout(client_timeout(ctx.slash)).status()))
}

pub fn run(ctx: &VerbCtx, repo: Option<&Path>, hide: bool, now: u64) -> anyhow::Result<String> {
    let m = merged(ctx, repo)?;
    let mut lines = vec![match &m.config.server.url {
        Some(u) => format!("mode: serve {u}"),
        None => "mode: local".to_string(),
    }];
    let tokens = |v: Option<u64>| v.map_or_else(|| "-".to_string(), short);
    let mut session = Vec::new();
    // T§2.5: inside a session only; the T§2.2 start is local, so it needs no proxy; no start gives no line.
    let view = ctx.session_dir.as_ref().and_then(|d| SessionView::load(d).ok());
    let runtime =
        view.as_ref().and_then(|v| phase::start(&ctx.paths, v)).map(|start| format!("runtime: {}", run_time_text(now.saturating_sub(start))));
    // D52 (b): inside a session, the version that the launcher wrote into the view (the HUD compare).
    let running = view.as_ref().and_then(|v| v.zygo_version.clone()).unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    if let Some(v) = &view {
        lines.push(format!(
            "transport: {}",
            match v.transport {
                zygo_core::Transport::Proxy => "proxy",
                zygo_core::Transport::LocalOnly => "local-only",
            }
        ));
    }
    let local = view.as_ref().filter(|v| v.transport == zygo_core::Transport::LocalOnly);
    let (profile, work) = if let Some(v) = local {
        session.push(format!("session: {}", esc(&v.session)));
        session.push(format!("client: {}", esc(v.agent.spec().id)));
        session.extend(runtime);
        let live = repo.and_then(|r| current::resolve_unit(r, &m.config.work)).map(|w| w.unit());
        (v.profile.clone(), live.or_else(|| v.work_item.as_ref().map(|w| w.unit.clone())))
    } else {
        match session_status(ctx) {
            Some(Ok(s)) => {
                session.push(format!("session: {}", esc(&s.session)));
                session.extend(runtime);
                if hide {
                    session.push(format!("context: {}", tokens(s.used_context)));
                    session.push(format!("compact: {}", if s.compact.is_some() { "override set" } else { "none" }));
                } else {
                    session.push(format!("context: {}/{}", tokens(s.used_context), tokens(s.effective_window)));
                    session.push(format!(
                        "compact: {}",
                        match s.compact {
                            Some(WindowArg::Tokens(n)) => short(n),
                            Some(WindowArg::Off) => "off".to_string(),
                            None => "none".to_string(),
                        }
                    ));
                }
                // AU26, OP1: the trimmed bytes as estimated tokens, `ceil(bytes ÷ BYTES_PER_TOKEN)` (H§6.6).
                let t = tokens(trimmed(&ctx.paths.usage_db, &s.session).map(|bytes| bytes.div_ceil(BYTES_PER_TOKEN)));
                session.push(format!("savings: cache {}, trimmed {t} tok", pct(s.cache_read_share)));
                // AU26: the session spend in the AU15 forms; a reply with no `spend_usd` (an old server) gives no line.
                if let Some(spend) = spend_text(s.spend_usd, s.spend_notional, s.requests_total, s.requests_priced) {
                    session.push(format!("spend: {spend}"));
                }
                // D6: the item of the checkout now; the session's value (fixed at launch) when none resolves.
                let live = repo.and_then(|r| current::resolve_unit(r, &m.config.work)).map(|w| w.unit());
                (s.profile, live.or(s.work))
            }
            outside => {
                if let Some(Err(e)) = outside {
                    session.push(format!("session: unreachable ({})", esc(&e.to_string())));
                    session.extend(runtime);
                }
                let work = repo.and_then(|r| current::resolve(r, &m.config.work)).map(|w| w.unit());
                (m.config.user.default_profile.clone(), work)
            }
        }
    };
    lines.push(format!("profile: {}", esc(profile.as_deref().unwrap_or("none"))));
    lines.push(format!("work: {}", esc(work.as_deref().unwrap_or("none"))));
    lines.push(Policy::resolve(&m, repo.unwrap_or(Path::new(""))).describe());
    lines.extend(session);
    lines.extend(update_line(&read_zygo(&ctx.paths.cache_dir), &running));
    // D91: inside a session, the client update line (the view's flag on) and the ungraded line, after the zygo line.
    lines.extend(view.as_ref().map(|v| client_lines(v, &ctx.paths.cache_dir)).unwrap_or_default());
    // SL§6.9 (SL-16): the plan lines last, after the update line of UP-4; none with no plan and no report. Each line
    // is escaped in `plan::lines`; the git budget of `plan::current` gives no `plan:` line and no error (SL-16 P2).
    let (plan, report) = super::plan::current(ctx, repo, now);
    lines.extend(super::plan::lines(plan.as_ref(), report.as_ref(), now));
    Ok(lines.join("\n"))
}

/// The zygo update line of `zygo status` and `zygo doctor` (K§6.5.5, D52 (a)): `latest` when it is newer than
/// `running` by the one compare and not skipped; each value through `esc`.
pub fn update_line(state: &Zygo, running: &str) -> Option<String> {
    let new = state.pending(running, &super::update::newer)?;
    Some(format!("update: zygo {} is available (you have {}); run zygo update", esc(new), esc(running)))
}

/// The client update line of `zygo status` and `zygo doctor` (K§6.5.4 "Notice", K§6.5.5, D91):
/// `update: <client> <new> available (zygo graded <pinned>)` when the client has a release source and `latest` is newer
/// than the running client version by the one compare; each value through `esc`.
pub fn client_update_line(spec: &ClientSpec, state: &ClientResult, running: &str) -> Option<String> {
    spec.release_source?;
    let new = state.pending(running, &super::update::newer)?;
    Some(format!("update: {} {} available (zygo graded {})", esc(spec.name), esc(new), esc(spec.min_version)))
}

/// The ungraded line (K§6.5.4 "Ungraded notice", D91): `client: <client> <running> ungraded` when the running client
/// version is newer than the pin; a local compare, no network.
pub fn ungraded_line(spec: &ClientSpec, running: &str) -> Option<String> {
    super::update::newer(running, spec.min_version).then(|| format!("client: {} {} ungraded", esc(spec.name), esc(running)))
}

/// The client lines of a session view (D91): the client update line when the view's flag is on, then the ungraded
/// line; none when the view has no client version. `update-clients.json` is read only with the flag on.
pub fn client_lines(view: &SessionView, cache_dir: &Path) -> Vec<String> {
    let (spec, Some(running)) = (view.agent.spec(), view.agent_version.as_deref()) else { return Vec::new() };
    let mut out = Vec::new();
    if view.announce_client_updates {
        out.extend(client_update_line(spec, &read_client(cache_dir, spec.id), running));
    }
    out.extend(ungraded_line(spec, running));
    out
}

pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    let json = match args {
        [] => false,
        [a] if a == "--json" => true,
        _ => return Err(super::UsageError("usage: zygo status [--json]".into()).into()),
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let text = run(ctx, repo_top().as_deref(), hide_window(ctx), now)?;
    if !json {
        return Ok(text);
    }
    let mut fields = serde_json::Map::new();
    let mut updates = Vec::new();
    let mut plan_lines = Vec::new();
    for line in text.lines() {
        if let Some((k, v)) = line.split_once(": ") {
            match k {
                "update" => updates.push(serde_json::Value::String(v.to_string())),
                "plan" => plan_lines.push(serde_json::Value::String(v.to_string())),
                _ => {
                    fields.insert(k.to_string(), serde_json::Value::String(v.to_string()));
                }
            }
        }
    }
    if !updates.is_empty() {
        fields.insert("updates".into(), serde_json::Value::Array(updates));
    }
    if !plan_lines.is_empty() {
        fields.insert("plan".into(), serde_json::Value::Array(plan_lines));
    }
    Ok(serde_json::to_string_pretty(&serde_json::Value::Object(fields))?)
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use zygo_proxy::client::{SessionClient, WindowArg};

    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};

    use super::*;
    use crate::cmd::compact::tests::{canned_session, ctx, dead_session, proxy};

    #[test]
    fn outside_a_session() {
        let d = TempDir::new().unwrap();
        assert_eq!(run(&ctx(d.path(), None), None, false, 0).unwrap(), "mode: local\nprofile: none\nwork: none\nrepo policy: defaults");
        std::fs::write(d.path().join("config.toml"), "[server]\nurl = \"https://zygo.example\"\n").unwrap();
        let e = run(&ctx(d.path(), None), None, false, 0).unwrap_err().to_string();
        assert_eq!(e, "zygo status: serve mode needs a team token: [server] token is not set or names an empty value");
        let dir = d.path().join("s");
        std::fs::create_dir_all(&dir).unwrap();
        let out = run(&ctx(d.path(), Some(&dir)), None, false, 0).unwrap();
        assert_eq!(out.lines().next(), Some("mode: serve https://zygo.example"));
        assert!(!out.contains("spend:"), "{out}"); // AU26: no spend line outside a session
    }

    #[test]
    fn inside_a_session() {
        let d = TempDir::new().unwrap();
        let (_h, id, dir) = proxy(d.path());
        SessionClient::from_session_dir(&dir).unwrap().set_compact(WindowArg::Tokens(600_000)).unwrap();
        let c = ctx(d.path(), Some(&dir));
        let out = run(&c, None, false, 0).unwrap();
        let session = format!("session: {id}");
        // No usage store yet: the trimmed count is unknown. No request yet: the spend is `$0.00` (AU15).
        for l in ["profile: none", "work: ENG-42", &session, "context: -/600k", "compact: 600k", "savings: cache -, trimmed - tok", "spend: $0.00"] {
            assert!(out.lines().any(|x| x == l), "{l}: {out}");
        }
        assert!(out.ends_with("\nsavings: cache -, trimmed - tok\nspend: $0.00"), "{out}");
        let out = run(&c, None, true, 0).unwrap();
        for l in ["context: -", "compact: override set"] {
            assert!(out.lines().any(|x| x == l), "{l}: {out}");
        }
        assert!(!out.contains("600k"), "{out}");
        // C7 hides the window number only: the savings and the spend stay.
        for l in ["savings: cache -, trimmed - tok", "spend: $0.00"] {
            assert!(out.lines().any(|x| x == l), "{l}: {out}");
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git").args(args).current_dir(dir).env("GIT_CONFIG_GLOBAL", "/dev/null").status().unwrap().success();
        assert!(ok, "git {args:?}");
    }

    /// D6: inside a session, `work:` is the item of the checkout now, else the session's value from launch.
    #[test]
    fn inside_a_session_the_work_line_is_the_live_item() {
        let d = TempDir::new().unwrap();
        let (_h, _id, dir) = proxy(d.path());
        let c = ctx(d.path(), Some(&dir));
        let repo = d.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "feature-x"]);
        let work = |repo: Option<&Path>| run(&c, repo, false, 0).unwrap().lines().find(|l| l.starts_with("work:")).unwrap().to_string();
        assert_eq!(work(Some(&repo)), "work: branch:feature-x");
        assert_eq!(work(None), "work: ENG-42");
        // Detached HEAD: no source gives an id, so the session's value stays.
        git(&repo, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "x"]);
        git(&repo, &["checkout", "-q", "--detach"]);
        assert_eq!(work(Some(&repo)), "work: ENG-42");
        // Not a checkout: the session's value stays.
        let plain = d.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(work(Some(&plain)), "work: ENG-42");
    }

    /// A status reply with the OP13 numbers (H§14 #3) and `extra` merged over them.
    fn reply(id: &str, extra: serde_json::Value) -> String {
        let mut st = serde_json::json!({
            "session": id, "profile": null, "work": null, "used_context": 196_000, "effective_window": null, "compact": null,
            "cache_read_share": 0.92, "expires_at": "", "spend_usd": 3.41, "spend_notional": false, "requests_total": 12,
            "requests_priced": 12
        });
        for (k, v) in extra.as_object().unwrap() {
            st[k] = v.clone();
        }
        st.to_string()
    }

    fn trim(d: &Path, session: &str, stored_bytes: u64, view_bytes: u64) {
        let store = zygo_usage::Store::open(&crate::cmd::compact::tests::paths(d).usage_db).unwrap();
        store.insert_trim(&zygo_usage::TrimRow { session: session.into(), stored_bytes, view_bytes, ..Default::default() }).unwrap();
    }

    /// H§14 #18, AU26: 92,160 trimmed bytes print as `trimmed 23k tok`, and a session prints `spend: $3.41`.
    #[test]
    fn h14_18_trimmed_in_tokens_and_the_spend_line() {
        let d = TempDir::new().unwrap();
        let dir = canned_session(d.path(), "S1", 200, reply("S1", serde_json::json!({})));
        trim(d.path(), "S1", 100_000, 7_840);
        trim(d.path(), "other", 4_000, 0);
        for hide in [false, true] {
            let out = run(&ctx(d.path(), Some(&dir)), None, hide, 0).unwrap();
            assert!(out.ends_with("\nsavings: cache 92%, trimmed 23k tok\nspend: $3.41"), "{out}");
            assert!(!out.contains("bytes"), "{out}");
        }
        // Estimated tokens are `ceil(bytes ÷ 4)`: 5 bytes are 2 tokens.
        let dir = canned_session(d.path(), "S2", 200, reply("S2", serde_json::json!({})));
        trim(d.path(), "S2", 5, 0);
        let out = run(&ctx(d.path(), Some(&dir)), None, false, 0).unwrap();
        assert!(out.lines().any(|l| l == "savings: cache 92%, trimmed 2 tok"), "{out}");
    }

    /// AU26 with the AU15 forms: `≈` in front of a notional spend, `+` and `$?` for requests with no price, and no
    /// `spend:` line when the reply has no `spend_usd` (an old server).
    #[test]
    fn spend_line_forms() {
        let d = TempDir::new().unwrap();
        let cases = [
            ("N1", serde_json::json!({ "spend_usd": 1.84, "spend_notional": true }), Some("spend: ≈$1.84")),
            ("N2", serde_json::json!({ "requests_priced": 11 }), Some("spend: $3.41+")),
            ("N3", serde_json::json!({ "spend_usd": 0.0, "requests_priced": 0 }), Some("spend: $?")),
            ("N4", serde_json::json!({ "spend_usd": 0.0, "requests_total": 0, "requests_priced": 0 }), Some("spend: $0.00")),
            ("N5", serde_json::json!({ "spend_usd": 123.4 }), Some("spend: $123")),
            ("N6", serde_json::json!({ "spend_usd": null }), None),
        ];
        for (id, extra, want) in cases {
            let dir = canned_session(d.path(), id, 200, reply(id, extra));
            let out = run(&ctx(d.path(), Some(&dir)), None, false, 0).unwrap();
            let spend: Vec<&str> = out.lines().filter(|l| l.starts_with("spend:")).collect();
            assert_eq!(spend, want.into_iter().collect::<Vec<_>>(), "{id}: {out}");
        }
    }

    #[test]
    fn unreachable_session() {
        let d = TempDir::new().unwrap();
        let dir = dead_session(d.path(), "S1");
        let out = run(&ctx(d.path(), Some(&dir)), None, false, 0).unwrap();
        assert!(out.lines().any(|l| l.starts_with("session: unreachable (zygo proxy unreachable")), "{out}");
        assert!(!out.contains("spend:") && !out.contains("savings:"), "{out}");
    }

    #[test]
    fn server_text_cannot_forge_a_status_line() {
        // N70: status.rs:50, :71, :78
        let d = TempDir::new().unwrap();
        let st = serde_json::json!({
            "session": "S1\u{1b}[31m", "profile": null, "work": "one\ntwo\u{1b}[31m", "used_context": null,
            "effective_window": null, "compact": null, "cache_read_share": null, "expires_at": ""
        })
        .to_string();
        let dir = canned_session(d.path(), "S1", 200, st);
        assert_eq!(
            run(&ctx(d.path(), Some(&dir)), None, false, 0).unwrap(),
            "mode: local\nprofile: none\nwork: one\\ntwo\\u{1b}[31m\nrepo policy: defaults\nsession: S1\\u{1b}[31m\n\
             context: -/-\ncompact: none\nsavings: cache -, trimmed - tok"
        );
        let body = serde_json::json!({ "error": { "type": "bad", "message": "one\ntwo\u{1b}[31m" } }).to_string();
        let dir = canned_session(d.path(), "S2", 400, body);
        assert_eq!(
            run(&ctx(d.path(), Some(&dir)), None, false, 0).unwrap(),
            "mode: local\nprofile: none\nwork: none\nrepo policy: defaults\nsession: unreachable (bad: one\\ntwo\\u{1b}[31m)"
        );
    } // mutations: `esc` removed at :50, :71 or :78

    // ---- the `runtime:` line (session run time design T§2.5, T§7 items 3 and 8) ----

    /// A ULID whose time is 1_800_000_000 s.
    const SID: &str = "01MCC5RM000000000000000000";
    const START: u64 = 1_800_000_000;

    fn save_view(dir: &Path, view: SessionView) {
        view.save(&SessionDir::new(dir.to_path_buf())).unwrap();
    }

    /// The line right after the first line that starts with `prefix`.
    fn after<'a>(out: &'a str, prefix: &str) -> Option<&'a str> {
        let mut it = out.lines().skip_while(|l| !l.starts_with(prefix));
        it.next()?;
        it.next()
    }

    #[test] // T§7 item 8: right after `session:`, with and without C7
    fn runtime_line_follows_the_session_line() {
        let d = TempDir::new().unwrap();
        let dir = canned_session(d.path(), SID, 200, reply(SID, serde_json::json!({})));
        save_view(&dir, SessionView { session: SID.into(), ..Default::default() });
        for hide in [false, true] {
            let out = run(&ctx(d.path(), Some(&dir)), None, hide, START + 187_200).unwrap();
            assert_eq!(after(&out, "session: "), Some("runtime: 2d04h"), "{out}");
            assert_eq!(out.lines().filter(|l| l.starts_with("runtime:")).count(), 1, "{out}");
        }
    }

    #[test] // T§2.5: the start is local, so the line also follows `session: unreachable (…)`
    fn runtime_line_follows_an_unreachable_session() {
        let d = TempDir::new().unwrap();
        let dir = dead_session(d.path(), SID);
        save_view(&dir, SessionView { session: SID.into(), ..Default::default() });
        let out = run(&ctx(d.path(), Some(&dir)), None, false, START + 187_200).unwrap();
        assert!(out.lines().any(|l| l.starts_with("session: unreachable (")), "{out}");
        assert_eq!(after(&out, "session: unreachable ("), Some("runtime: 2d04h"), "{out}");
    }

    #[test] // T§7 item 3: start > now gives `0m`
    fn runtime_line_clock_behind_start_is_0m() {
        let d = TempDir::new().unwrap();
        let dir = dead_session(d.path(), SID);
        save_view(&dir, SessionView { session: SID.into(), ..Default::default() });
        let out = run(&ctx(d.path(), Some(&dir)), None, false, START - 1).unwrap();
        assert_eq!(after(&out, "session: unreachable ("), Some("runtime: 0m"), "{out}");
    }

    #[test] // T§2.5: no line outside a session, and none with no start (T§2.2)
    fn runtime_line_absent_outside_a_session_or_with_no_start() {
        let d = TempDir::new().unwrap();
        let out = run(&ctx(d.path(), None), None, false, START + 187_200).unwrap();
        assert!(!out.contains("runtime:"), "{out}");
        // No `view.json`; then a `session` that is not a ULID; then a member whose `workspace.json` is missing.
        let dir = dead_session(d.path(), "S1");
        let out = run(&ctx(d.path(), Some(&dir)), None, false, START + 187_200).unwrap();
        assert!(!out.contains("runtime:"), "{out}");
        save_view(&dir, SessionView { session: "S1".into(), ..Default::default() });
        let out = run(&ctx(d.path(), Some(&dir)), None, false, START + 187_200).unwrap();
        assert!(!out.contains("runtime:"), "{out}");
        let member = Member { ws_id: "0123456789abcdef".into(), pane: "kabcd2345".into(), ..Default::default() };
        let workspace = Some(ViewWorkspace { member, resume_note: None, ..Default::default() });
        save_view(&dir, SessionView { session: SID.into(), workspace, ..Default::default() });
        let out = run(&ctx(d.path(), Some(&dir)), None, false, START + 187_200).unwrap();
        assert!(!out.contains("runtime:"), "{out}");
    }

    #[test] // T§2.1: a member's line counts from `first_started_at`, through the one T§2.2 function
    fn runtime_line_of_a_member_uses_first_started_at() {
        let d = TempDir::new().unwrap();
        let dir = dead_session(d.path(), SID);
        let member = Member { ws_id: "0123456789abcdef".into(), pane: "kabcd2345".into(), ..Default::default() };
        let workspace = Some(ViewWorkspace { member, resume_note: None, ..Default::default() });
        save_view(&dir, SessionView { session: SID.into(), workspace, ..Default::default() });
        let ws = crate::cmd::compact::tests::paths(d.path()).workspaces_dir().join("0123456789abcdef");
        std::fs::create_dir_all(&ws).unwrap();
        let body = serde_json::json!({
            "version": 1, "phase": "up", "members": { "kabcd2345": { "zygo_session": SID, "first_started_at": START - 86_400 } }
        });
        std::fs::write(ws.join("workspace.json"), body.to_string()).unwrap();
        let out = run(&ctx(d.path(), Some(&dir)), None, false, START + 187_200).unwrap();
        assert_eq!(after(&out, "session: unreachable ("), Some("runtime: 3d04h"), "{out}");
    }

    // ---- UP-4: the zygo update line (K§6.5.5, D52 (a) to (c)) ----

    fn update_json(d: &Path, latest: &str, skip: Option<&str>) {
        let cache = crate::cmd::compact::tests::paths(d).cache_dir;
        std::fs::create_dir_all(&cache).unwrap();
        let body = serde_json::json!({ "checked_at": 1, "latest": latest, "skip": skip });
        std::fs::write(cache.join("update.json"), body.to_string()).unwrap();
    }

    const OUTSIDE: &str = "mode: local\nprofile: none\nwork: none\nrepo policy: defaults";

    #[test]
    fn update_line_zygo_status_prints_it_when_pending() {
        let d = TempDir::new().unwrap();
        update_json(d.path(), "9999.0.0", None);
        let out = run(&ctx(d.path(), None), None, false, 0).unwrap();
        let line = format!("update: zygo 9999.0.0 is available (you have {}); run zygo update", env!("CARGO_PKG_VERSION"));
        assert_eq!(out, format!("{OUTSIDE}\n{line}"));
    }

    #[test]
    fn update_line_zygo_status_prints_none_otherwise() {
        let d = TempDir::new().unwrap();
        update_json(d.path(), env!("CARGO_PKG_VERSION"), None);
        assert_eq!(run(&ctx(d.path(), None), None, false, 0).unwrap(), OUTSIDE, "equal");
        update_json(d.path(), "9999.0.0", Some("9999.0.0"));
        assert_eq!(run(&ctx(d.path(), None), None, false, 0).unwrap(), OUTSIDE, "skipped");
        std::fs::remove_file(crate::cmd::compact::tests::paths(d.path()).cache_dir.join("update.json")).unwrap();
        assert_eq!(run(&ctx(d.path(), None), None, false, 0).unwrap(), OUTSIDE, "no file");
    }

    #[test] // D52 (b): inside a session the running version is the view's `zygo_version`
    fn update_line_zygo_status_in_a_session_compares_the_view_version() {
        let d = TempDir::new().unwrap();
        let dir = dead_session(d.path(), SID);
        save_view(&dir, SessionView { session: SID.into(), zygo_version: Some("0.0.1".into()), ..Default::default() });
        update_json(d.path(), "0.0.2", None);
        let out = run(&ctx(d.path(), Some(&dir)), None, false, 0).unwrap();
        assert_eq!(out.lines().last(), Some("update: zygo 0.0.2 is available (you have 0.0.1); run zygo update"), "{out}");
    }

    #[test] // D52 (c): `/zygo:status` prints the line too
    fn update_line_zygo_status_slash_form() {
        let d = TempDir::new().unwrap();
        update_json(d.path(), "9999.0.0", None);
        let mut c = ctx(d.path(), None);
        c.slash = true;
        let out = run(&c, None, false, 0).unwrap();
        let line = format!("update: zygo 9999.0.0 is available (you have {}); run zygo update", env!("CARGO_PKG_VERSION"));
        assert_eq!(out.lines().last(), Some(line.as_str()), "{out}");
    }

    // ---- UP-8: the client update and ungraded lines (K§6.5.4, K§6.5.5, D91) ----

    /// `<cache>/update-clients.json` with the Claude Code `latest`.
    fn clients_json(d: &Path, latest: &str) {
        let cache = crate::cmd::compact::tests::paths(d).cache_dir;
        std::fs::create_dir_all(&cache).unwrap();
        let body = serde_json::json!({ "claude-code": { "checked_at": 1, "latest": latest } });
        std::fs::write(cache.join("update-clients.json"), body.to_string()).unwrap();
    }

    /// A dead session `id` whose view has the client version `running` (Claude Code) and the flag `announce`.
    fn client_session(d: &Path, id: &str, running: &str, announce: bool) -> PathBuf {
        let dir = dead_session(d, id);
        let view = SessionView { session: id.into(), agent_version: Some(running.into()), announce_client_updates: announce, ..Default::default() };
        save_view(&dir, view);
        dir
    }

    #[test] // K§11 item 48: flag on: `zygo status` prints the client line, last; flag off: no client line
    fn client_update_zygo_status_prints_the_line_with_the_flag_on_only() {
        let d = TempDir::new().unwrap();
        clients_json(d.path(), "2.2.0");
        let on = run(&ctx(d.path(), Some(&client_session(d.path(), "C1", "2.1.332", true))), None, false, 0).unwrap();
        assert_eq!(on.lines().last(), Some("update: Claude Code 2.2.0 available (zygo graded 2.1.332)"), "{on}");
        let off = run(&ctx(d.path(), Some(&client_session(d.path(), "C2", "2.1.332", false))), None, false, 0).unwrap();
        assert!(!off.contains("available"), "{off}");
    }

    #[test] // K§11 item 49: a zygo update and a client update both pending: `zygo status` prints both, the zygo line first
    fn client_update_zygo_status_prints_both_pending_lines() {
        let d = TempDir::new().unwrap();
        clients_json(d.path(), "2.2.0");
        update_json(d.path(), "9999.0.0", None);
        let out = run(&ctx(d.path(), Some(&client_session(d.path(), "C1", "2.1.332", true))), None, false, 0).unwrap();
        let zygo = format!("update: zygo 9999.0.0 is available (you have {}); run zygo update", env!("CARGO_PKG_VERSION"));
        let tail: Vec<&str> = out.lines().rev().take(2).collect();
        assert_eq!(tail, ["update: Claude Code 2.2.0 available (zygo graded 2.1.332)", zygo.as_str()], "{out}");
    }

    #[test] // K§11 item 51: a client version newer than the pin gives the ungraded line, whatever the flag, with no request
    fn ungraded_zygo_status_prints_the_running_version_and_makes_no_request() {
        let d = TempDir::new().unwrap();
        let fixture = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        fixture.set_nonblocking(true).unwrap();
        let out = run(&ctx(d.path(), Some(&client_session(d.path(), "C1", "2.1.400", false))), None, false, 0).unwrap();
        assert_eq!(out.lines().last(), Some("client: Claude Code 2.1.400 ungraded"), "{out}");
        assert_eq!(fixture.accept().map_err(|e| e.kind()).err(), Some(std::io::ErrorKind::WouldBlock), "the fixture server saw a request");
    }

    #[test] // K§6.5.4: the pin and an older version are not ungraded
    fn ungraded_zygo_status_prints_nothing_at_or_below_the_pin() {
        let d = TempDir::new().unwrap();
        for (id, running) in [("C1", "2.1.332"), ("C2", "2.1.0")] {
            let out = run(&ctx(d.path(), Some(&client_session(d.path(), id, running, false))), None, false, 0).unwrap();
            assert!(!out.contains("ungraded"), "{running}: {out}");
        }
    }
}
