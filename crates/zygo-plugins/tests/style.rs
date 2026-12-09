// PS§5, PS§6.4, PS§6.5, PS§6.8, PS§13 items 12 to 15: the output styles of a plugin.

mod common;

use std::collections::HashMap;

use common::*;
use zygo_core::Agent;
use zygo_plugins::check::{check_dir, check_dir_modes, check_external, CodeKind, Rule};
use zygo_plugins::select::{list, selection};
use zygo_plugins::snapshot::delivered_in;
use zygo_plugins::store::{self, StoredEntry};
use zygo_plugins::style::{styles, Style};

const PJ: &str = ".claude-plugin/plugin.json";
const SKILL: &str = "---\nname: hello\ndescription: Says hello\n---\nSay hello.\n";
const MIB: usize = 1_048_576;

// A plugin `name` with the skill of `plugin_files` and `files`, written to `fx/src-<name>`, checked and put in the
// store at `fx/store`. No git.
fn put(fx: &Fx, name: &str, files: &[(&str, &str)]) -> StoredEntry {
    let dir = fx.path(&format!("src-{name}"));
    fx.write(&format!("src-{name}/{PJ}"), format!(r#"{{"name":"{name}","version":"1.0.0","description":"Demo plugin"}}"#));
    fx.write(&format!("src-{name}/skills/hello/SKILL.md"), SKILL);
    for (rel, body) in files {
        fx.write(&format!("src-{name}/{rel}"), body);
    }
    let r = check_dir_modes(&dir, far(), Some(HashMap::new()));
    assert!(r.ok(), "{}", r.render());
    let root = fx.path("store");
    let staged = store::stage(&root, "team", &dir, &r.plugins[0].copied, &HashMap::new(), far()).unwrap();
    store::swap_in(&root, &staged).unwrap();
    staged.entry
}

fn style(name: &str, file: &str, forced: bool) -> Style {
    Style { name: name.to_string(), file: file.to_string(), forced }
}

fn forced_of(fx: &Fx, name: &str, line: &str) -> bool {
    let e = put(fx, name, &[("output-styles/s.md", &format!("---\n{line}\n---\nBe short.\n"))]);
    let s = styles(&fx.path("store"), &e);
    assert_eq!(s.len(), 1, "{line}");
    s[0].forced
}

#[test]
fn style_name_from_frontmatter_and_from_the_file_name() {
    let fx = Fx::new();
    let e = put(
        &fx,
        "demo",
        &[
            ("output-styles/a.md", "---\nname: Fancy\ndescription: Fancy style\n---\nBe fancy.\n"),
            ("output-styles/b.md", "Be plain.\n"),
            ("output-styles/c.md", "---\ndescription: No name\n---\nBe plain.\n"),
            ("output-styles/d.md", "---\nname: |\n  one\n  two\n---\nBe plain.\n"),
        ],
    );
    assert_eq!(
        styles(&fx.path("store"), &e),
        vec![
            style("Fancy", "output-styles/a.md", false),
            style("b", "output-styles/b.md", false),
            style("c", "output-styles/c.md", false),
            style("d", "output-styles/d.md", false),
        ]
    );
}

#[test]
fn style_file_in_a_subfolder_is_a_style() {
    let fx = Fx::new();
    let e = put(&fx, "demo", &[("output-styles/sub/deep.md", "Be deep.\n"), ("output-styles/notes.txt", "notes\n")]);
    assert!(e.files.contains_key("output-styles/notes.txt"));
    assert_eq!(styles(&fx.path("store"), &e), vec![style("deep", "output-styles/sub/deep.md", false)]);
}

#[test]
fn style_two_files_with_one_style_keep_the_first() {
    let fx = Fx::new();
    let e = put(&fx, "demo", &[("output-styles/a.md", "---\nname: x\n---\nA.\n"), ("output-styles/b.md", "---\nname: x\n---\nB.\n")]);
    assert_eq!(styles(&fx.path("store"), &e), vec![style("x", "output-styles/a.md", false)]);
}

#[test]
fn style_forced_value_forms_are_forced_and_false_is_not() {
    let fx = Fx::new();
    for (i, v) in ["true", "yes", "True", "\"true\""].iter().enumerate() {
        assert!(forced_of(&fx, &format!("v{i}"), &format!("force-for-plugin: {v}")), "{v}");
    }
    assert!(!forced_of(&fx, "f1", "force-for-plugin: false"));
    assert!(!forced_of(&fx, "f2", "force-for-plugin: FALSE"));
    // A quoted `false` is `false`, and a quoted key gives the same value.
    assert!(!forced_of(&fx, "f3", "force-for-plugin: \"false\""));
    assert!(!forced_of(&fx, "f4", "'force-for-plugin': 'false'"));
}

// D89, review round 1 (M1 to M3): the forced check errs toward not delivering.
#[test]
fn style_forced_check_errs_toward_not_delivering() {
    let fx = Fx::new();
    // M1: a frontmatter with no closing `---` line.
    let e = put(&fx, "open", &[("output-styles/s.md", "---\nforce-for-plugin: true\nBe forced.\n")]);
    assert_eq!(styles(&fx.path("store"), &e), vec![style("s", "output-styles/s.md", true)]);
    // M2: a double-quoted key with escapes.
    assert!(forced_of(&fx, "esc1", "\"force\\x2dfor\\x2dplugin\": true"));
    assert!(forced_of(&fx, "esc2", "\"force-for-plugin\": true"));
    // M3: only `false`, with at most one pair of enclosing quotes, in any case, is not forced.
    for (i, v) in ["fa lse", "fal\"se\"", "'fal''se'"].iter().enumerate() {
        assert!(forced_of(&fx, &format!("m{i}"), &format!("force-for-plugin: {v}")), "{v}");
    }
    for (i, v) in ["false", "\"false\"", "'False'"].iter().enumerate() {
        assert!(!forced_of(&fx, &format!("n{i}"), &format!("force-for-plugin: {v}")), "{v}");
    }
}

#[test]
fn style_forced_key_forms_are_forced() {
    let fx = Fx::new();
    for (i, k) in ["force-for-plugin", "force_for_plugin", "forceForPlugin", "\"force-for-plugin\"", "'force-for-plugin'"].iter().enumerate() {
        assert!(forced_of(&fx, &format!("k{i}"), &format!("{k}: true")), "{k}");
    }
    let e = put(&fx, "crlf", &[("output-styles/s.md", "---\r\nname: s\r\nforce-for-plugin: false\r\n---\r\nBe short.\r\n")]);
    assert_eq!(styles(&fx.path("store"), &e), vec![style("s", "output-styles/s.md", false)]);
}

#[test]
fn style_plugin_json_with_output_styles_has_no_styles() {
    let fx = Fx::new();
    let e = put(
        &fx,
        "keyed",
        &[(PJ, r#"{"name":"keyed","version":"1.0.0","description":"Demo plugin","outputStyles":"./styles"}"#), ("output-styles/a.md", "Be short.\n")],
    );
    assert!(e.files.contains_key("output-styles/a.md"));
    assert_eq!(styles(&fx.path("store"), &e), vec![]);
}

#[test]
fn style_files_are_stored_and_count_for_the_limits() {
    let fx = Fx::new();
    let e = put(&fx, "demo", &[("output-styles/a.md", "A.\n"), ("output-styles/sub/b.md", "B.\n")]);
    assert!(e.files.contains_key("output-styles/a.md") && e.files.contains_key("output-styles/sub/b.md"), "{:?}", e.files.keys());

    let big = Fx::new();
    big.write(PJ, r#"{"name":"big","version":"1.0.0"}"#);
    big.write("skills/hello/SKILL.md", SKILL);
    big.write("output-styles/a.md", vec![b'a'; MIB + 1]);
    let r = check_dir(&big.0);
    assert!(r.plugins[0].violations.iter().any(|v| v.rule == Rule::FileTooLarge && v.path == "output-styles/a.md"), "{}", r.render());

    let many = Fx::new();
    many.write(PJ, r#"{"name":"many","version":"1.0.0"}"#);
    many.write("skills/hello/SKILL.md", SKILL);
    for n in ["a", "b", "c", "d"] {
        many.write(&format!("output-styles/{n}.md"), vec![b'a'; MIB]);
    }
    let r = check_dir(&many.0);
    assert!(r.plugins[0].violations.iter().any(|v| v.rule == Rule::PluginTooLarge), "{}", r.render());
}

#[test]
fn style_file_of_an_external_plugin_is_an_output_style_item() {
    let fx = Fx::new();
    fx.write(PJ, r#"{"name":"ext","version":"1.0.0"}"#);
    fx.write("skills/hello/SKILL.md", SKILL);
    fx.write("output-styles/a.md", "Be short.\n");
    let p = check_external(&fx.0, far(), Some(HashMap::new()));
    let kinds: Vec<(CodeKind, &str)> = p.code.iter().map(|c| (c.kind, c.path.as_str())).collect();
    assert_eq!(
        kinds,
        vec![(CodeKind::ExternalFile, PJ), (CodeKind::OutputStyle, "output-styles/a.md"), (CodeKind::ExternalFile, "skills/hello/SKILL.md")]
    );
}

#[test]
fn style_snapshot_leaves_out_each_forced_file() {
    let fx = Fx::new();
    let demo = PluginSpec::new("demo")
        .file("output-styles/a.md", "Be short.\n")
        .file("output-styles/off.md", "---\nforce-for-plugin: false\n---\nOff.\n")
        .file("output-styles/forced/v1.md", "---\nforce-for-plugin: true\n---\nV1.\n")
        .file("output-styles/forced/v2.md", "---\nforce-for-plugin: yes\n---\nV2.\n")
        .file("output-styles/forced/v3.md", "---\nforce-for-plugin: True\n---\nV3.\n")
        .file("output-styles/forced/v4.md", "---\nforce-for-plugin: \"true\"\n---\nV4.\n")
        .file("output-styles/forced/k1.md", "---\nforce_for_plugin: true\n---\nK1.\n")
        .file("output-styles/forced/k2.md", "---\nforceForPlugin: true\n---\nK2.\n")
        .file("output-styles/forced/k3.md", "---\n\"force-for-plugin\": true\n---\nK3.\n")
        .file("output-styles/forced/k4.md", "---\n'force-for-plugin': true\n---\nK4.\n");
    let (paths, cfg) = stored(&fx, &[demo], "");
    approve(&paths, "team", "demo");
    let session = fx.path("session");
    let s = snap(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    let e = entry_of(&paths, "team", "demo");
    let got = tree(&session.join("plugins/demo"));
    for rel in ["output-styles/a.md", "output-styles/off.md"] {
        assert!(got.contains(rel), "{got:?}");
        assert_eq!(std::fs::read(session.join("plugins/demo").join(rel)).unwrap(), store::read_verified(&paths.plugin_store, &e, rel).unwrap());
    }
    assert!(got.contains("skills/hello/SKILL.md"), "{got:?}");
    assert!(!got.iter().any(|r| r.starts_with("output-styles/forced/")), "{got:?}");
    let d = s.plugins.iter().find(|p| p.name == "demo").unwrap();
    let mut want = vec![style("a", "output-styles/a.md", false)];
    for n in ["k1", "k2", "k3", "k4", "v1", "v2", "v3", "v4"] {
        want.push(style(n, &format!("output-styles/forced/{n}.md"), true));
    }
    want.push(style("off", "output-styles/off.md", false));
    assert_eq!(d.styles, want);
}

#[test]
fn style_snapshot_with_no_forced_file_writes_each_style_file() {
    let fx = Fx::new();
    let demo = PluginSpec::new("demo").file("output-styles/a.md", "Be short.\n").file("output-styles/sub/b.md", "---\nname: Bee\n---\nBe brief.\n");
    let (paths, cfg) = stored(&fx, &[demo], "");
    approve(&paths, "team", "demo");
    let session = fx.path("session");
    let s = snap(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    let e = entry_of(&paths, "team", "demo");
    assert_eq!(tree(&session.join("plugins/demo")), e.files.keys().cloned().collect::<std::collections::BTreeSet<String>>());
    let d = s.plugins.iter().find(|p| p.name == "demo").unwrap();
    assert_eq!(d.styles, vec![style("a", "output-styles/a.md", false), style("Bee", "output-styles/sub/b.md", false)]);
}

#[test]
fn style_list_shows_the_four_forms() {
    let fx = Fx::new();
    let two = PluginSpec::new("two").file("output-styles/a.md", "A.\n").file("output-styles/b.md", "B.\n");
    let named = PluginSpec::new("named").file("output-styles/n.md", "---\nname: Fancy\n---\nN.\n");
    let forced = PluginSpec::new("forced").file("output-styles/f.md", "---\nforce-for-plugin: true\n---\nF.\n");
    let keyed = PluginSpec::new("keyed")
        .file(PJ, r#"{"name":"keyed","version":"1.0.0","description":"Demo plugin","outputStyles":"./styles"}"#)
        .file("output-styles/k.md", "K.\n");
    let plain = PluginSpec::new("plain");
    let (paths, cfg) = stored(&fx, &[two, named, forced, keyed, plain], "");
    let rows = list(&cfg, None, &paths, None);
    let row = |p: &str| rows.iter().find(|r| r.starts_with(&format!("team:{p} "))).unwrap_or_else(|| panic!("{rows:?}")).clone();
    assert!(row("two").contains(" · styles: a, b · "), "{rows:?}");
    assert!(row("named").contains(" · styles: Fancy · "), "{rows:?}");
    assert!(row("forced").contains(" · styles: f (forced, not delivered) · "), "{rows:?}");
    assert!(row("keyed").contains(" · styles: - · "), "{rows:?}");
    assert!(row("plain").contains(" · styles: - · "), "{rows:?}");
}

#[test]
fn style_only_plugin_is_not_delivered_before_approval() {
    let fx = Fx::new();
    let demo = PluginSpec::new("demo").file("output-styles/a.md", "Be short.\n");
    let (paths, cfg) = stored(&fx, &[demo], "");
    let sel = selection(&cfg, None);
    {
        let d = delivered_in(&paths, &sel, None, far()).unwrap();
        assert!(d.plugins.is_empty(), "{:?}", d.lines);
        assert_eq!(d.lines, vec!["plugin team:demo: code needs approval; run zygo plugins approve team:demo".to_string()]);
    }
    approve(&paths, "team", "demo");
    let d = delivered_in(&paths, &sel, None, far()).unwrap();
    assert_eq!(d.plugins.iter().map(|p| p.id.to_string()).collect::<Vec<_>>(), ["team:demo"]);
}

// ---- PS-3: the choice of the output style (PS§6.6, PS§6.7, PS§6.8; items 17, 18, 21, 25-27) ----

use zygo_config::style_name::StyleName;
use zygo_plugins::select::{StyleRequest, DEFAULT_STYLE_PLUGIN};
use zygo_plugins::snapshot::SnapshotPlugin;
use zygo_plugins::style::{choose, opencode_line, Choice};

fn sp(m: &str, name: &str, styles: &[(&str, bool)]) -> SnapshotPlugin {
    SnapshotPlugin {
        marketplace: m.to_string(),
        name: name.to_string(),
        dir: None,
        skills: vec![],
        agents: vec![],
        commands: vec![],
        mcp: vec![],
        styles: styles.iter().map(|(n, f)| style(n, &format!("output-styles/{n}.md"), *f)).collect(),
    }
}

fn named(text: &str) -> StyleRequest {
    StyleRequest::Named { text: text.to_string(), key: "plugins.output_style".to_string() }
}

fn not_applied(name: &str, reason: &str) -> Choice {
    Choice::NotApplied(format!("output style {name}: not applied, {reason}"))
}

#[test]
fn choose_off_gives_none() {
    assert_eq!(choose(&StyleRequest::Off, &[sp("team", "p", &[("a", false)])]), Choice::None);
}

#[test]
fn choose_default_with_one_style_applies_the_client_value() {
    assert_eq!(DEFAULT_STYLE_PLUGIN, ("zygo", "structured-dialog"));
    let plugins = [sp("zygo", "structured-dialog", &[("structured-dialog", false)])];
    assert_eq!(choose(&StyleRequest::DefaultStyle, &plugins), Choice::Apply("structured-dialog:structured-dialog".into()));
}

#[test]
fn choose_default_with_two_styles_gives_the_doctor_reason() {
    let plugins = [sp("zygo", "structured-dialog", &[("a", false), ("b", false)])];
    assert_eq!(
        choose(&StyleRequest::DefaultStyle, &plugins),
        not_applied("zygo:structured-dialog (default)", "plugin zygo:structured-dialog has 2 styles (a, b); write zygo:structured-dialog:<style>")
    );
}

#[test]
fn choose_default_with_two_styles_one_forced_still_gives_the_list_reason() {
    let plugins = [sp("zygo", "structured-dialog", &[("a", true), ("b", false)])];
    let Choice::NotApplied(l) = choose(&StyleRequest::DefaultStyle, &plugins) else { panic!("not a line") };
    assert!(l.contains("has 2 styles (a, b)"), "{l}");
}

#[test]
fn choose_default_other_cases_give_none() {
    let cases = [
        vec![],
        vec![sp("zygo", "structured-dialog", &[])],
        vec![sp("zygo", "structured-dialog", &[("structured-dialog", true)])],
        vec![sp("team", "structured-dialog", &[("structured-dialog", false)])],
    ];
    for plugins in cases {
        assert_eq!(choose(&StyleRequest::DefaultStyle, &plugins), Choice::None, "{plugins:?}");
    }
}

#[test]
fn choose_bad_form_names_the_key_path() {
    let r = StyleRequest::Named { text: "nope".into(), key: "profile.rust.output_style".into() };
    assert_eq!(choose(&r, &[]), Choice::NotApplied("output style: not applied, profile.rust.output_style is not a style name".into()));
}

#[test]
fn choose_plugin_not_delivered() {
    assert_eq!(choose(&named("team:p"), &[sp("team", "q", &[("a", false)])]), not_applied("team:p", "plugin team:p is not delivered"));
}

#[test]
fn choose_short_form_one_style_applies() {
    assert_eq!(choose(&named("team:p"), &[sp("team", "p", &[("a", false)])]), Choice::Apply("p:a".into()));
}

#[test]
fn choose_short_form_two_styles_gives_the_list_line() {
    let plugins = [sp("team", "p", &[("a", false), ("b", false)])];
    assert_eq!(choose(&named("team:p"), &plugins), not_applied("team:p", "plugin team:p has 2 styles (a, b); write team:p:<style>"));
}

#[test]
fn choose_short_form_no_style_line() {
    assert_eq!(choose(&named("team:p"), &[sp("team", "p", &[])]), not_applied("team:p", "plugin team:p has no output style"));
}

#[test]
fn choose_long_form_selects_the_named_style() {
    let two = [sp("team", "p", &[("a", false), ("b", false)])];
    assert_eq!(choose(&named("team:p:b"), &two), Choice::Apply("p:b".into()));
    assert_eq!(choose(&named("team:p:a"), &[sp("team", "p", &[("a", false)])]), Choice::Apply("p:a".into()));
    assert_eq!(choose(&named("team:p:z"), &two), not_applied("team:p:z", "plugin team:p has no such style"));
}

#[test]
fn choose_forced_style_line() {
    let plugins = [sp("team", "p", &[("a", false), ("f", true)])];
    assert_eq!(choose(&named("team:p:f"), &plugins), not_applied("team:p:f", "the style sets force-for-plugin"));
    assert_eq!(choose(&named("team:p"), &[sp("team", "p", &[("f", true)])]), not_applied("team:p", "the style sets force-for-plugin"));
}

#[test]
fn choose_escapes_each_printed_name() {
    let plugins = [sp("team", "p", &[("a\u{1b}[31m", false), ("b", false)])];
    for text in ["team:p", "team:p:\u{202e}x"] {
        let Choice::NotApplied(line) = choose(&named(text), &plugins) else { panic!("{text:?}") };
        assert!(!line.contains('\u{1b}') && !line.contains('\u{202e}'), "{line:?}");
    }
}

#[test]
fn choose_request_follows_the_profile_then_plugins_then_default() {
    let fx = Fx::new();
    let req = |user: &str, profile: Option<&str>| {
        let cfg = merged(&fx, user, None);
        let p = zygo_config::profile::select(&cfg, profile);
        selection(&cfg, p.as_ref()).output_style
    };
    let prof = |v: &str| format!("[profile.r]\noutput_style = \"{v}\"\n");
    assert_eq!(
        req(&format!("[plugins]\noutput_style = \"none\"\n{}", prof("team:p")), Some("r")),
        StyleRequest::Named { text: "team:p".into(), key: "profile.r.output_style".into() }
    );
    assert_eq!(req(&format!("[plugins]\noutput_style = \"team:p\"\n{}", prof("none")), Some("r")), StyleRequest::Off);
    assert_eq!(req("[plugins]\noutput_style = \"team:p\"\n[profile.r]\nprompt = \"x\"\n", Some("r")), named("team:p"));
    assert_eq!(req("[plugins]\noutput_style = \"none\"\n", None), StyleRequest::Off);
    assert_eq!(req("", None), StyleRequest::DefaultStyle);
    assert_eq!(zygo_plugins::select::Selection::default().output_style, StyleRequest::Off);
}

#[test]
fn choose_opencode_line_is_for_an_explicit_request_only() {
    assert_eq!(opencode_line(&named("team:p")).as_deref(), Some("output style team:p: not applied, OpenCode has no output styles"));
    let bad = StyleRequest::Named { text: "bad".into(), key: "plugins.output_style".into() };
    assert_eq!(opencode_line(&bad).as_deref(), Some("output style: not applied, plugins.output_style is not a style name"));
    assert_eq!(opencode_line(&StyleRequest::Off), None);
    assert_eq!(opencode_line(&StyleRequest::DefaultStyle), None);
}

#[test]
fn choose_name_rule_matches_valid_name() {
    let long = "a".repeat(64);
    let longer = "a".repeat(65);
    let names = [
        "a",
        "act101",
        "structured-dialog",
        "a-b-c",
        "0",
        long.as_str(),
        "",
        "-a",
        "a-",
        "a--b",
        "A",
        "a_b",
        "a.b",
        "a b",
        "\u{e9}",
        longer.as_str(),
        "x1-y2",
        "9-9",
        "z\u{7}",
        "Ab-c",
    ];
    for n in names {
        assert_eq!(StyleName::parse(&format!("m:{n}")).is_some(), zygo_plugins::check::valid_name(n), "{n:?}");
    }
}

#[test]
fn choose_list_marks_the_selected_style_and_prints_the_line() {
    let fx = Fx::new();
    let two = PluginSpec::new("two").file("output-styles/a.md", "A.\n").file("output-styles/b.md", "B.\n");
    let one = PluginSpec::new("one").file("output-styles/s.md", "S.\n");
    let (paths, _) = stored(&fx, &[two, one], "");
    let block = mp("team", &origin_src(&fx), "v1.0.0", None, &["two", "one"]);
    let rows_of = |style: &str| {
        let cfg = merged(&fx, &format!("{block}[plugins]\noutput_style = \"{style}\"\n"), None);
        list(&cfg, None, &paths, None)
    };
    let row = |rows: &[String], p: &str| rows.iter().find(|r| r.starts_with(&format!("team:{p} "))).unwrap_or_else(|| panic!("{rows:?}")).clone();
    let rows = rows_of("team:one");
    assert!(row(&rows, "one").contains(" · styles: s (selected) · "), "{rows:?}");
    assert_eq!(rows.last().map(String::as_str), Some("  output style team:one: not applied, plugin team:one is not delivered"), "{rows:?}");
    approve(&paths, "team", "one");
    approve(&paths, "team", "two");
    let rows = rows_of("team:one");
    assert!(row(&rows, "one").contains(" · styles: s (selected) · "), "{rows:?}");
    assert!(!rows.iter().any(|r| r.starts_with("  output style")), "{rows:?}");
    let rows = rows_of("team:two");
    assert!(!rows.iter().any(|r| r.contains("(selected)")), "{rows:?}");
    assert_eq!(
        rows.last().map(String::as_str),
        Some("  output style team:two: not applied, plugin team:two has 2 styles (a, b); write team:two:<style>"),
        "{rows:?}"
    );
    let rows = rows_of("team:two:b");
    assert!(row(&rows, "two").contains(" · styles: a, b (selected) · "), "{rows:?}");
    assert!(!row(&rows, "one").contains("(selected)"), "{rows:?}");
}
