//! `zygo help [<verb>]` and `/zygo:help` (§17.1): every verb with its arguments and current value.

use std::path::Path;

use zygo_config::{Merged, GUARDS};
use zygo_core::module::Toggles;
use zygo_core::verbs::{Scope, VerbSpec};
use zygo_hooks::statusline::short;
use zygo_plugins::check::esc;
use zygo_proxy::client::WindowArg;

use super::status::{hide_window, merged, repo_top, session_status};
use super::verbs::{Verb, VerbCtx, VERBS};
use super::UsageError;

fn on_off(b: bool) -> &'static str {
    if b {
        "on"
    } else {
        "off"
    }
}

fn scope_text(s: Scope) -> &'static str {
    match s {
        Scope::None => "none",
        Scope::Session => "session",
        Scope::SessionSave => "session, --save",
        Scope::Repository => "repository; session text at next launch",
        Scope::NextLaunch => "next launch",
        Scope::UserConfig => "user config",
    }
}

fn usage(s: &VerbSpec) -> String {
    if s.args.is_empty() {
        s.name.to_string()
    } else {
        format!("{} {}", s.name, s.args)
    }
}

/// The `[features]` key `key` (FM§6.1, HC§6.3; a module key or a plugin key of `PLUGIN_TOGGLES`, PH-16), through
/// `Toggles`. `Module` is opaque outside the registry (HC§6.11), so the toggle is named by its key. D41: the one source is the merged config, which holds the
/// session overrides that `Merged::with_overrides` accepted (layer 7), so a team key keeps its value as before; no
/// separate override or view source.
fn toggle_on(key: &str, m: &Merged) -> bool {
    let config = |k: &str| m.config.features.toggle(k);
    let view = || None;
    let overrides = || None;
    let toggles = Toggles::new(&config, &view, &overrides);
    toggles.key_on(key) == Some(true)
}

/// `compact`: the session asks the proxy; C7 (`hide`) keeps its number out.
pub fn now_compact(ctx: &VerbCtx, _: Option<&Merged>, hide: bool) -> Option<String> {
    let s = session_status(ctx)?.ok()?;
    match (s.compact, hide) {
        (None, true) => None,
        (Some(_), true) => Some("override set".into()),
        (None, false) => Some("on".into()),
        (Some(WindowArg::Off), false) => Some("off".into()),
        (Some(WindowArg::Tokens(n)), false) => Some(short(n)),
    }
}

/// `statusline`: `default`, or `changed (<source>)` when a layer sets a key (status line design SL§6.2).
pub fn now_statusline(ctx: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    super::statusline::now(ctx, m)
}

/// `results`: the module toggle and the trim threshold of the config.
pub fn now_results(_: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    let m = m?;
    Some(format!("{}, threshold {}", on_off(toggle_on("results", m)), m.config.results.trim_threshold_bytes))
}

/// `redaction`: the two redaction switches of the config.
pub fn now_redaction(_: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    let r = &m?.config.features.redaction;
    Some(format!("secrets {}, content {}", on_off(r.secrets), on_off(r.content)))
}

/// `guards`: the level of each guard.
pub fn now_guards(_: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    let c = &m?.config;
    Some(GUARDS.iter().map(|g| format!("{g} {}", c.guards.get(g).unwrap_or_default())).collect::<Vec<_>>().join(", "))
}

/// `units`: the module toggle.
pub fn now_units(_: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    Some(on_off(toggle_on("work_units", m?)).to_string())
}

/// `profile`: the default profile of the user.
pub fn now_profile(_: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    Some(esc(m?.config.user.default_profile.as_deref().unwrap_or("none")))
}

/// `compact-tool`: the module toggle.
pub fn now_compact_tool(_: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    Some(on_off(toggle_on("compact_tool", m?)).to_string())
}

/// `learn`: effective `learn.capture` toggle.
pub fn now_learn(ctx: &VerbCtx, m: Option<&Merged>, _: bool) -> Option<String> {
    let (state, _) = super::learn::capture_status(ctx, m?);
    Some(format!("capture {state}"))
}

/// The `now:` text of the verb row `v`; `None` for a row with no `now` function.
fn value(ctx: &VerbCtx, v: &Verb, m: Option<&Merged>, hide: bool) -> Option<String> {
    v.now.and_then(|now| now(ctx, m, hide))
}

/// A config that does not load leaves the values out.
pub fn run(ctx: &VerbCtx, args: &[String], repo: Option<&Path>, hide: bool) -> anyhow::Result<String> {
    let m = merged(ctx, repo).ok();
    if let Some(name) = args.first() {
        let Some(v) = VERBS.iter().find(|v| v.spec.name == name) else {
            return Err(UsageError(format!("zygo help: unknown verb `{name}`")).into());
        };
        let s = v.spec;
        let mut out = format!("{}\n{}\nscope: {}", usage(s), s.summary, scope_text(s.scope));
        if let Some(now) = value(ctx, v, m.as_ref(), hide) {
            out.push_str(&format!("\nnow: {now}"));
        }
        return Ok(out);
    }
    let mut lines = vec!["zygo verbs: /zygo:<verb> in Claude Code, zygo <verb> in a shell".to_string()];
    for v in VERBS {
        let s = v.spec;
        let mut l = format!("{} — {}", usage(s), s.summary);
        if let Some(now) = value(ctx, v, m.as_ref(), hide) {
            l.push_str(&format!(" (now: {now})"));
        }
        lines.push(l);
    }
    Ok(lines.join("\n"))
}

/// `zygo help [<verb>]` with the plugin verbs of the process (`plugin_verbs::help`, PH§6.3 "CLI verb").
pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    super::plugin_verbs::help(ctx, args, &|| run(ctx, args, repo_top().as_deref(), hide_window(ctx)))
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::verbs::VERB_SPECS;

    use super::*;
    use crate::cmd::compact::tests::ctx;
    use crate::cmd::UsageError;

    fn v(s: &[&str]) -> Vec<String> {
        s.iter().map(|t| t.to_string()).collect()
    }

    fn line<'a>(out: &'a str, name: &str) -> &'a str {
        out.lines().find(|l| l.split(' ').next() == Some(name)).unwrap_or_else(|| panic!("{name}: {out}"))
    }

    #[test]
    fn lists_every_verb() {
        let d = TempDir::new().unwrap();
        let out = run(&ctx(d.path(), None), &[], None, false).unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "zygo verbs: /zygo:<verb> in Claude Code, zygo <verb> in a shell");
        assert_eq!(lines.len(), 1 + VERB_SPECS.len());
        for (i, s) in VERB_SPECS.iter().enumerate() {
            assert!(lines[i + 1].starts_with(s.name), "{}", lines[i + 1]);
        }
        assert_eq!(line(&out, "compact"), "compact <tokens|on|off> — Set the compaction window for the session");
    }

    #[test]
    fn shows_current_values() {
        let d = TempDir::new().unwrap();
        std::fs::write(d.path().join("config.toml"), "[features]\ncompact_tool = false\n[user]\ndefault_profile = \"p\"\n").unwrap();
        let out = run(&ctx(d.path(), None), &[], None, false).unwrap();
        assert_eq!(line(&out, "compact-tool"), "compact-tool on|off — The `compact` MCP tool (now: off)");
        assert!(line(&out, "profile").ends_with("(now: p)"), "{out}");
        assert!(line(&out, "units").ends_with("(now: on)"), "{out}");
        let sd = SessionDir::new(d.path().join("s"));
        sd.create().unwrap();
        std::fs::write(sd.overrides_json(), r#"{"work_units":false}"#).unwrap();
        let out = run(&ctx(d.path(), Some(&sd.root)), &[], None, false).unwrap();
        assert!(line(&out, "units").ends_with("(now: off)"), "{out}");
    }

    #[test]
    fn one_verb_and_unknown() {
        let d = TempDir::new().unwrap();
        let c = ctx(d.path(), None);
        assert_eq!(
            run(&c, &v(&["compact"]), None, false).unwrap(),
            "compact <tokens|on|off>\nSet the compaction window for the session\nscope: session"
        );
        let e = run(&c, &v(&["frob"]), None, false).unwrap_err();
        assert!(e.downcast_ref::<UsageError>().is_some());
        assert_eq!(e.to_string(), "zygo help: unknown verb `frob`");
    }

    /// Status line design SL§6.2, the `zygo help` row (SL-7): `default`, then `changed` with the source: `launch`
    /// (view.json), `session` (overrides.json), and outside a session `user config`.
    #[test]
    fn slverb_now_is_default_then_changed_with_the_source() {
        let d = TempDir::new().unwrap();
        let sd = SessionDir::new(d.path().join("s"));
        sd.create().unwrap();
        let now = |c: &VerbCtx| line(&run(c, &[], None, false).unwrap(), "statusline").to_string();
        let inside = ctx(d.path(), Some(&sd.root));
        assert!(now(&inside).ends_with("(now: default)"), "{}", now(&inside));
        let launch = serde_json::json!({ "icons": "plain" });
        zygo_core::session_view::SessionView { session: "S1".into(), statusline: Some(launch), ..Default::default() }.save(&sd).unwrap();
        assert!(now(&inside).ends_with("(now: changed (launch))"), "{}", now(&inside));
        std::fs::write(sd.overrides_json(), r#"{"statusline":{"line2":false}}"#).unwrap();
        assert!(now(&inside).ends_with("(now: changed (session))"), "{}", now(&inside));
        assert!(now(&ctx(d.path(), None)).ends_with("(now: default)"));
        std::fs::write(d.path().join("config.toml"), "[statusline]\nline2 = false\n").unwrap();
        assert!(now(&ctx(d.path(), None)).ends_with("(now: changed (user config))"));
    }
}
