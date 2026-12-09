//! `zygo statusline` and `/zygo:statusline` (status line design SL§6.5, SL§6.2): session, `--save`.
//!
//! With no argument the verb prints each status line setting with its source. `line1`, `drop`, `icons`, `line2` and
//! `color` change one key for this session (`reset` removes it); `--save` also writes user config. A bad value gives
//! exit 2 with its reason and writes nothing (SL-D6 rule 3). The first word of a removed style gives the line of
//! SL§6.2; any other form gives the usage line. The verb is the same in a Claude Code session and in an OpenCode
//! session (SL§6.9: there the values are stored and have no effect).

use zygo_config::Merged;
use zygo_core::module::{segments, Line};
use zygo_core::overrides::Overrides;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::{check_color, check_drop, check_line1, check_program, slot, Fault, Icons, Settings, EXPECTED_ICONS, UNKNOWN_SLOT};

use super::verbs::{base, set_session, SessionChange, Setting, StatuslineChange, VerbCtx};
use super::UsageError;

/// The line of SL§6.2 for an argument of the removed styles.
const REMOVED: &str = "zygo statusline: the compact and verbose styles are removed; type zygo statusline for the settings";

/// The first words of the removed styles (SL§6.2).
const STYLES: [&str; 2] = ["compact", "verbose"];

/// The usage line of SL§6.5.
const USAGE: &str =
    "zygo statusline: usage: statusline [line1 <group>…|drop <id>…|icons auto|nerd|plain|line2 on|off|color <slot> <value>|program <name>|reset]";

/// The two layers of the settings in effect, the source name of each, and the faults of the lower one: in a session
/// `overrides.json` (`session`) over `view.json` (`launch`); outside user config (`user config`) over nothing.
struct Layers {
    top: Settings,
    below: Settings,
    names: [&'static str; 2],
    faults: Vec<Fault>,
}

impl Layers {
    /// The layers of `ctx`; outside a session `m` gives user config, and `None` gives no value.
    fn of(ctx: &VerbCtx, m: Option<&Merged>) -> Layers {
        let read = |v: Option<&serde_json::Value>| v.map(|v| Settings::read(v).0).unwrap_or_default();
        match &ctx.session_dir {
            Some(dir) => {
                let view = SessionView::load(dir).ok();
                Layers {
                    top: read(Overrides::load(dir).statusline.as_ref()),
                    below: read(view.as_ref().and_then(|v| v.statusline.as_ref())),
                    names: ["session", "launch"],
                    faults: vec![],
                }
            }
            None => {
                let (top, faults) = m.map(|m| m.config.statusline.settings()).unwrap_or_default();
                Layers { top, below: Settings::default(), names: ["user config", "default"], faults }
            }
        }
    }

    /// The source of a key that `top` or `below` sets (`is_set`), else `default`.
    fn source(&self, is_set: impl Fn(&Settings) -> bool) -> &'static str {
        if is_set(&self.top) {
            self.names[0]
        } else if is_set(&self.below) {
            self.names[1]
        } else {
            "default"
        }
    }
}

/// The settings in effect and the faults of user config: in a session `overrides.json` over `view.json` (the read of
/// the hook); outside the `[statusline]` keys of `m`, or the default when `m` is `None`. The faults are those of the
/// `[statusline]` keys of `m` in both cases: a bad key of user config is reported whatever the session holds.
pub fn in_effect(ctx: &VerbCtx, m: Option<&Merged>) -> (Settings, Vec<Fault>) {
    let l = Layers::of(ctx, m);
    let faults = if ctx.session_dir.is_some() { m.map(|m| m.config.statusline.settings().1).unwrap_or_default() } else { l.faults };
    (l.top.over(&l.below), faults)
}

/// The `now:` text of `zygo help` (SL§6.2): `changed (<source>)` when a layer sets a key, else `default`; `None`
/// outside a session when the config does not load.
pub(crate) fn now(ctx: &VerbCtx, m: Option<&Merged>) -> Option<String> {
    if ctx.session_dir.is_none() {
        m?;
    }
    let l = Layers::of(ctx, m);
    let changed = [&l.top, &l.below].into_iter().zip(l.names).find(|(s, _)| !s.is_empty());
    Some(changed.map_or_else(|| "default".to_string(), |(_, name)| format!("changed ({name})")))
}

/// Why line 2 shows or not in this session (SL§6.2, SL§6.6), as the text after `line2: on (<source>)`: ` · no run open`,
/// or ` · run open` and then ` · plan <program>`, ` · <n> open programs` or ` · no plan found`. Empty outside a session.
/// The plan is read as the status line reads it (`plan::outcome`).
fn line2_why(ctx: &VerbCtx) -> String {
    let Some(dir) = &ctx.session_dir else { return String::new() };
    if !zygo_work::lead_edit::in_run(&dir.root) {
        return " · no run open".into();
    }
    let cwd = std::env::current_dir().ok();
    let found = match super::plan::outcome(ctx, cwd.as_deref(), super::plan::unix_now()) {
        zygo_work::plan::Outcome::Plan(p) => format!("plan {}", zygo_core::esc(&p.program)),
        zygo_work::plan::Outcome::Ambiguous(n) => format!("{n} open programs"),
        zygo_work::plan::Outcome::None => "no plan found".into(),
    };
    format!(" · run open · {found}")
}

/// The source label of the layer that sets `[statusline] program` of the merged config.
fn program_source(layer: zygo_config::layers::Layer) -> &'static str {
    use zygo_config::layers::Layer;
    match layer {
        Layer::User => "user config",
        Layer::Repository => "repository file",
        Layer::Team => "team config",
        _ => "default",
    }
}

/// The no-argument form (SL§6.5): outside a session first one line for each fault of user config, then each setting
/// with its source, the colors, and the declared line-1 segments that the layout does not hold.
fn show(ctx: &VerbCtx) -> anyhow::Result<String> {
    let m = match ctx.session_dir {
        Some(_) => None,
        None => Some(base(ctx, "statusline", None, None)?),
    };
    let l = Layers::of(ctx, m.as_ref());
    let s = l.top.over(&l.below);
    let mut out: Vec<String> = l.faults.iter().map(|f| format!("statusline: {} ignored: {}", f.key, f.reason)).collect();
    let layout = s.layout();
    let groups: Vec<String> = layout.iter().map(|g| g.join(",")).collect();
    out.push(format!("line1: {} ({})", groups.join(" "), l.source(|x| x.line1.is_some())));
    out.push(format!("drop: {} ({})", s.drop_order().join(" "), l.source(|x| x.drop.is_some())));
    out.push(format!("icons: {} ({})", s.icons.unwrap_or(Icons::Auto).as_str(), l.source(|x| x.icons.is_some())));
    let on = s.line2.unwrap_or(true);
    let why = if on { line2_why(ctx) } else { String::new() };
    out.push(format!("line2: {} ({}){why}", if on { "on" } else { "off" }, l.source(|x| x.line2.is_some())));
    // Outside a session `[statusline] program` is not in `settings()`: the merged config holds the layer that wins.
    let program = match &m {
        Some(m) => m.config.statusline.program_pick().ok().flatten().map(|p| (p, program_source(m.source_of("statusline.program")))),
        None => s.program.clone().map(|p| (p, l.source(|x| x.program.is_some()))),
    };
    out.push(match program {
        Some((name, source)) => format!("program: {} ({source})", zygo_core::esc(&name)),
        None => "program: (none)".to_string(),
    });
    let colors: Vec<String> = s.colors.iter().map(|(k, c)| format!("{k}={}", c.text())).collect();
    out.push(format!("colors: {}", if colors.is_empty() { "default".to_string() } else { colors.join(", ") }));
    let hidden: Vec<&str> = segments()
        .into_iter()
        .filter(|(_, d)| d.line == Line::One && !layout.iter().flatten().any(|id| id.as_str() == d.name))
        .map(|(_, d)| d.name)
        .collect();
    out.push(format!("not shown: {}", if hidden.is_empty() { "none".to_string() } else { hidden.join(" ") }));
    Ok(out.join("\n"))
}

/// The reply words and the change of one form (SL§6.5); a bad value gives its reason, any other shape the usage line.
fn parse(first: &str, rest: &[String]) -> anyhow::Result<(String, StatuslineChange)> {
    let usage = || anyhow::Error::from(UsageError(USAGE.into()));
    let bad = |f: Fault| anyhow::Error::from(UsageError(format!("zygo statusline: {}", f.reason)));
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    let reset = rest == ["reset"];
    // `reset` takes no word after it: for `color` after the slot, for each other form after the key.
    let after_key = if first == "color" { rest.get(1..).unwrap_or_default() } else { rest.as_slice() };
    if after_key.len() > 1 && after_key[0] == "reset" {
        return Err(usage());
    }
    let (key, change) = match (first, rest.as_slice()) {
        ("line1", _) if reset => ("line1".to_string(), StatuslineChange::Line1(None)),
        ("line1", args) => {
            let groups: Vec<Vec<String>> =
                args.iter().map(|a| if a.is_empty() { vec![] } else { a.split(',').map(str::to_string).collect() }).collect();
            check_line1(&groups).map_err(bad)?;
            ("line1".to_string(), StatuslineChange::Line1(Some(groups)))
        }
        ("drop", _) if reset => ("drop".to_string(), StatuslineChange::Drop(None)),
        ("drop", ids) => {
            let ids: Vec<String> = ids.iter().map(|id| id.to_string()).collect();
            check_drop(&ids).map_err(bad)?;
            ("drop".to_string(), StatuslineChange::Drop(Some(ids)))
        }
        ("icons", [w]) => {
            let icons = match *w {
                "reset" => None,
                w => Some(
                    [Icons::Auto, Icons::Nerd, Icons::Plain]
                        .into_iter()
                        .find(|i| i.as_str() == w)
                        .ok_or_else(|| anyhow::Error::from(UsageError(format!("zygo statusline: {EXPECTED_ICONS}"))))?,
                ),
            };
            ("icons".to_string(), StatuslineChange::Icons(icons))
        }
        ("line2", [w]) => {
            let on = match *w {
                "reset" => None,
                "on" => Some(true),
                "off" => Some(false),
                _ => return Err(usage()),
            };
            ("line2".to_string(), StatuslineChange::Line2(on))
        }
        ("program", [w]) => {
            let name = match *w {
                "reset" => None,
                w => Some(check_program(w).map_err(|reason| bad(Fault { key: "program".into(), reason: reason.into() }))?.to_string()),
            };
            ("program".to_string(), StatuslineChange::Program(name))
        }
        ("color", [name, value @ ..]) if !value.is_empty() => {
            let value = value.join(" ");
            let color = if value == "reset" {
                if slot(name).is_none() {
                    return Err(UsageError(format!("zygo statusline: {UNKNOWN_SLOT}")).into());
                }
                None
            } else {
                Some(check_color(name, &value).map_err(bad)?)
            };
            (format!("color {name}"), StatuslineChange::Color { slot: name.to_string(), value: color })
        }
        _ => return Err(usage()),
    };
    let words = if change.is_reset() { format!("{key} reset") } else { key };
    Ok((words, change))
}

pub fn run(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    let Some((first, rest)) = args.split_first() else { return show(ctx) };
    if STYLES.contains(&first.as_str()) {
        return Err(UsageError(REMOVED.into()).into());
    }
    let (words, change) = parse(first, rest)?;
    let m = base(ctx, "statusline", None, None)?;
    set_session(ctx, &m, SessionChange { verb: "statusline", words, setting: Setting::Statusline(change) })
}

pub fn verb(ctx: &VerbCtx, args: &[String]) -> anyhow::Result<String> {
    run(ctx, args)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use tempfile::TempDir;
    use zygo_core::overrides::Overrides;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::SessionView;
    use zygo_core::statusline::{Color, Fg, Icons, Settings, Weight};

    use super::*;
    use crate::cmd::compact::tests::ctx;
    use crate::cmd::verbs::tests::{cfg, ov, sd, usage_text, v};

    /// The no-argument form with no value in any layer: `LINE_1`, the derived drop order, the optional segments.
    const DEFAULT: &str = "line1: phase,name,mail,work,worktree model,profile ctx,bar,threshold tokens spend,quota,quota.reset cache trimmed runtime stale,marker update (default)\ndrop: quota.reset update trimmed cache runtime tokens threshold spend quota profile model bar stale worktree ctx work (default)\nicons: auto (default)\nline2: on (default)\nprogram: (none)\ncolors: default\nnot shown: git effort mode percent";

    /// The session settings of `overrides.json` in `dir`, read by the rule of the hook.
    fn session(dir: &Path) -> Settings {
        ov(dir).statusline.map(|s| Settings::read(&s).0).unwrap_or_default()
    }

    /// `run` with the words of `line`, divided by one space.
    fn said(c: &VerbCtx, line: &str) -> anyhow::Result<String> {
        run(c, &v(&line.split(' ').collect::<Vec<_>>()))
    }

    /// SL§6.2 row "zygo statusline compact and verbose", D59 (j), (x): a first word of a removed style, in a session,
    /// outside one and with `--save`, gives the line and writes nothing.
    #[test]
    fn twoline_every_argument_exits_2_with_the_removed_line() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let saved = |c: VerbCtx| VerbCtx { save: true, ..c };
        for c in [ctx(d.path(), Some(&dir)), ctx(d.path(), None), saved(ctx(d.path(), None)), saved(ctx(d.path(), Some(&dir)))] {
            for a in [&["compact"][..], &["verbose"], &["verbose", "x"]] {
                assert_eq!(
                    usage_text(run(&c, &v(a))),
                    "zygo statusline: the compact and verbose styles are removed; type zygo statusline for the settings",
                    "{a:?}"
                );
            }
        }
        assert!(!dir.join("overrides.json").exists());
        assert!(!d.path().join("config.toml").exists());
    }

    /// SL§6.5 "The verb", SL§13 item 16: in a session each form sets its key in `overrides.json` and replies with the
    /// key; `reset` removes the key; user config is not written.
    #[test]
    fn slverb_each_form_sets_the_session_value_and_reset_removes_it() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let c = ctx(d.path(), Some(&dir));
        let forms = [
            ("line1 work,worktree model ctx,bar marker", "line1"),
            ("drop model bar", "drop"),
            ("icons plain", "icons"),
            ("line2 off", "line2"),
            ("color ctx bold blue", "color ctx"),
            ("program ranch", "program"),
        ];
        for (line, key) in forms {
            assert_eq!(said(&c, line).unwrap(), format!("statusline {key} set for this session"), "{line}");
        }
        let want = Settings {
            line1: Some(vec![v(&["work", "worktree"]), v(&["model"]), v(&["ctx", "bar"]), v(&["marker"])]),
            drop: Some(v(&["model", "bar"])),
            icons: Some(Icons::Plain),
            line2: Some(false),
            colors: [("ctx".to_string(), Color { weight: Weight::Bold, fg: Fg::Base(4) })].into(),
            program: Some("ranch".into()),
        };
        assert_eq!(session(&dir), want);
        for (_, key) in forms {
            assert_eq!(said(&c, &format!("{key} reset")).unwrap(), format!("statusline {key} reset for this session"), "{key}");
        }
        assert_eq!(ov(&dir).statusline, None);
        assert!(!d.path().join("config.toml").exists());
    }

    /// SL§13 item 16, `--save` in a session: the session value and the key of user config; `reset --save` removes
    /// both, and the tables that the removal leaves empty go.
    #[test]
    fn slverb_save_in_a_session_writes_both_and_reset_removes_both() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let c = VerbCtx { save: true, ..ctx(d.path(), Some(&dir)) };
        let forms = [
            ("line1 work model", "line1"),
            ("drop model", "drop"),
            ("icons nerd", "icons"),
            ("line2 on", "line2"),
            ("color bar.low cyan", "color bar.low"),
        ];
        for (line, key) in forms {
            assert_eq!(said(&c, line).unwrap(), format!("statusline {key} set for this session; saved to user config"), "{line}");
        }
        assert_eq!(serde_json::to_value(&cfg(d.path())["statusline"]).unwrap(), session(&dir).to_value());
        for (_, key) in forms {
            let reply = said(&c, &format!("{key} reset")).unwrap();
            assert_eq!(reply, format!("statusline {key} reset for this session; saved to user config"), "{key}");
        }
        assert_eq!(ov(&dir).statusline, None);
        assert!(cfg(d.path()).is_empty(), "{:?}", cfg(d.path()));
    }

    /// SL§13 item 16 outside a session: without `--save` exit 2 with today's line and no write; with `--save` user
    /// config only. `reset --save` removes the key, keeps the other bytes, and removes a table that it leaves empty.
    #[test]
    fn slverb_outside_a_session_needs_save_and_save_writes_user_config_only() {
        let d = TempDir::new().unwrap();
        let file = d.path().join("config.toml");
        let c = ctx(d.path(), None);
        assert_eq!(usage_text(said(&c, "icons plain")), "zygo statusline: not in a zygo session; add --save to change user config");
        assert!(!file.exists());
        let c = VerbCtx { save: true, ..c };
        std::fs::write(&file, "[statusline]\nstyle = \"verbose\"\nline2 = false\n").unwrap();
        assert_eq!(said(&c, "color ctx default").unwrap(), "statusline color ctx saved to user config");
        assert_eq!(cfg(d.path())["statusline"]["colors"]["ctx"].as_str(), Some("default"));
        assert_eq!(said(&c, "line2 reset").unwrap(), "statusline line2 reset saved to user config");
        assert_eq!(said(&c, "color ctx reset").unwrap(), "statusline color ctx reset saved to user config");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "[statusline]\nstyle = \"verbose\"\n");
        assert!(!c.paths.sessions_dir.exists());
    }

    /// SL-D6 rule 3, SL§13 items 11 and 14 (the verb): each bad value gives exit 2 with `zygo statusline: <reason>`
    /// and changes no file, here in a session with `--save`.
    #[test]
    fn slverb_bad_values_exit_2_with_the_reason_and_write_nothing() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        std::fs::write(d.path().join("config.toml"), "").unwrap();
        let c = VerbCtx { save: true, ..ctx(d.path(), Some(&dir)) };
        for (args, reason) in [
            (&["line1", "work", "modle"][..], "unknown segment \"modle\""),
            (&["line1", "work,model", "model"][..], "two times in the list"),
            (&["line1", "work", ""][..], "empty group"),
            (&["line1"][..], "expected at least one group"),
            (&["drop", "update", "phase"][..], "pinned; a pinned segment is never removed"),
            (&["icons", "fancy"][..], "expected auto, nerd or plain"),
            (&["color", "ctx", "\u{1b}[31m"][..], "a control character"),
            (&["color", "nope", "red"][..], "unknown slot"),
            (&["color", "nope", "reset"][..], "unknown slot"),
            (&["color", "work", "bold", "red", "blue"][..], "more than two words"),
        ] {
            assert_eq!(usage_text(run(&c, &v(args))), format!("zygo statusline: {reason}"), "{args:?}");
        }
        assert!(!dir.join("overrides.json").exists());
        assert_eq!(std::fs::read_to_string(d.path().join("config.toml")).unwrap(), "");
    }

    /// SL§6.5: any other form gives exit 2 with the usage line and writes nothing.
    #[test]
    fn slverb_other_forms_give_the_usage_line() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let c = ctx(d.path(), Some(&dir));
        let forms = [
            &["wide"][..],
            &["icons"],
            &["icons", "plain", "nerd"],
            &["line2"],
            &["line2", "maybe"],
            &["color"],
            &["color", "ctx"],
            &["line1", "reset", "model"],
            &["color", "ctx", "reset", "x"],
        ];
        for a in forms {
            assert_eq!(usage_text(run(&c, &v(a))), USAGE, "{a:?}");
        }
        assert!(!dir.join("overrides.json").exists());
    }

    /// SL§13 item 16: `color ctx default` sets the default foreground, a value and not a reset; `color ctx reset`
    /// removes it.
    #[test]
    fn slverb_color_default_is_a_value_and_reset_removes_it() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let c = ctx(d.path(), Some(&dir));
        said(&c, "color ctx default").unwrap();
        assert_eq!(session(&dir).colors.get("ctx"), Some(&Color { weight: Weight::Normal, fg: Fg::Default }));
        said(&c, "color ctx reset").unwrap();
        assert_eq!(session(&dir).colors.get("ctx"), None);
    }

    /// SL§6.5, the no-argument form: each line with its source; in a session `session` (overrides.json), `launch`
    /// (view.json) and `default`; outside `user config` and `default`, after one line for each fault of user config.
    #[test]
    fn slverb_no_argument_prints_each_setting_with_its_source() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        // In a session the `line2:` line also tells why line 2 shows or not (SL§6.6); outside it is as before.
        assert_eq!(run(&ctx(d.path(), Some(&dir)), &[]).unwrap(), DEFAULT.replace("line2: on (default)", "line2: on (default) · no run open"));
        assert_eq!(run(&ctx(d.path(), None), &[]).unwrap(), DEFAULT);
        let s = SessionDir::new(dir.clone());
        let launch = serde_json::json!({ "icons": "nerd", "line2": false, "colors": { "model": "cyan" } });
        SessionView { session: "S1".into(), statusline: Some(launch), ..Default::default() }.save(&s).unwrap();
        std::fs::write(s.overrides_json(), r#"{"statusline":{"line1":[["work","model"]],"icons":"plain","colors":{"ctx":"bold blue"}}}"#).unwrap();
        assert_eq!(
            run(&ctx(d.path(), Some(&dir)), &[]).unwrap(),
            "line1: work,model (session)\ndrop: model work (default)\nicons: plain (session)\nline2: off (launch)\nprogram: (none)\ncolors: ctx=bold blue, model=cyan\nnot shown: trimmed name mail phase worktree profile ctx bar threshold tokens spend quota quota.reset cache runtime stale marker update git effort mode percent"
        );
        // The program line: the layer that sets it names the source (SL§6.6).
        let program = |launch: &str, session: &str| {
            let sv = SessionView { session: "S1".into(), statusline: serde_json::from_str(launch).ok(), ..Default::default() };
            sv.save(&s).unwrap();
            std::fs::write(s.overrides_json(), session).unwrap();
            run(&ctx(d.path(), Some(&dir)), &[]).unwrap().lines().find(|l| l.starts_with("program:")).unwrap().to_string()
        };
        assert_eq!(program("null", "{}"), "program: (none)");
        assert_eq!(program(r#"{"program":"ranch"}"#, "{}"), "program: ranch (launch)");
        assert_eq!(program(r#"{"program":"ranch"}"#, r#"{"statusline":{"program":"mine"}}"#), "program: mine (session)");
        std::fs::write(d.path().join("config.toml"), "[statusline]\nline2 = false\nicons = 7\nprogram = \"mine\"\n").unwrap();
        let out = run(&ctx(d.path(), None), &[]).unwrap();
        assert_eq!(out.lines().next(), Some("statusline: icons ignored: expected auto, nerd or plain"), "{out}");
        assert!(out.lines().any(|l| l == "line2: off (user config)") && out.lines().any(|l| l == "icons: auto (default)"), "{out}");
        assert!(out.lines().any(|l| l == "program: mine (user config)"), "{out}");
        // SL-7 review M2 (R8): `--save` with no argument prints the same lines and writes nothing, in a session and
        // outside one.
        let files = || (std::fs::read(d.path().join("config.toml")).unwrap(), std::fs::read(s.overrides_json()).unwrap());
        let before = files();
        for at in [Some(&dir), None] {
            let plain = run(&ctx(d.path(), at.map(|p| p.as_path())), &[]).unwrap();
            let saved = VerbCtx { save: true, ..ctx(d.path(), at.map(|p| p.as_path())) };
            assert_eq!(run(&saved, &[]).unwrap(), plain, "{at:?}");
        }
        assert_eq!(files(), before);
    }

    /// SL-7 review L2 (D78 z, R9): bare `drop` sets the empty drop order, in the session and with `--save` in user
    /// config.
    #[test]
    fn slverb_bare_drop_sets_the_empty_list() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let c = VerbCtx { save: true, ..ctx(d.path(), Some(&dir)) };
        assert_eq!(said(&c, "drop").unwrap(), "statusline drop set for this session; saved to user config");
        assert_eq!(session(&dir).drop, Some(vec![]));
        assert_eq!(std::fs::read_to_string(d.path().join("config.toml")).unwrap(), "[statusline]\ndrop = []\n");
    }

    /// SL§13 item 18, the read of the hook (`zygo_hooks::statusline::settings`): after the verb, the session value wins
    /// over the view for each of the five keys, and for one color slot while the other slot comes from the view.
    #[test]
    fn slverb_session_value_wins_over_the_view_for_each_key_and_one_slot() {
        let d = TempDir::new().unwrap();
        let dir = sd(d.path());
        let c = ctx(d.path(), Some(&dir));
        for line in ["line1 model", "drop model", "icons plain", "line2 off", "color ctx red"] {
            said(&c, line).unwrap();
        }
        let launch =
            serde_json::json!({ "line1": [["work"]], "drop": ["work"], "icons": "nerd", "line2": true, "colors": { "ctx": "dim", "model": "cyan" } });
        let view = SessionView { session: "S1".into(), statusline: Some(launch), ..Default::default() };
        view.save(&SessionDir::new(dir.clone())).unwrap();
        let s = zygo_hooks::statusline::settings(&Overrides::load(&SessionDir::new(dir)), Some(&view));
        // SL-7 review L5: the verb's read of the layers agrees with the hook's.
        assert_eq!(in_effect(&c, None), (s.clone(), vec![]));
        assert_eq!((s.line1, s.drop, s.icons, s.line2), (Some(vec![v(&["model"])]), Some(v(&["model"])), Some(Icons::Plain), Some(false)));
        assert_eq!((s.colors["ctx"], s.colors["model"]), (Color::parse("red").unwrap(), Color::parse("cyan").unwrap()));
    }
}
