//! SL-3: the status line settings (status line design SL§6.5, SL-C3, SL-D6 rules 2 and 4).

use serde_json::{json, Value};
use std::collections::BTreeMap;
use zygo_core::module::order::{LINE_1, LINE_1_DROPS};
use zygo_core::module::segments;
use zygo_core::statusline::{check_color, check_drop, check_line1, slot, Color, Fault, Fg, Icons, Settings, Weight};

/// SL-D6: a value that is not an object gives the default and one fault with an empty key.
#[test]
fn slset_read_of_a_value_that_is_not_an_object_gives_the_default() {
    for v in [json!(7), json!([]), Value::Null, json!("verbose")] {
        assert_eq!(Settings::read(&v), (Settings::default(), vec![Fault { key: "".into(), reason: "expected an object".into() }]), "{v}");
    }
}

/// SL§6.5: `line2` is read; a key that is not known is ignored with no fault.
#[test]
fn slset_read_takes_line2_and_ignores_an_unknown_key() {
    assert_eq!(Settings::read(&json!({"glyphs": 7, "line2": false})), (Settings { line2: Some(false), ..Default::default() }, vec![]));
    assert_eq!(Settings::read(&json!({})), (Settings::default(), vec![]));
}

/// SL-D6: a `line2` that is not a boolean is left out with one fault.
#[test]
fn slset_read_leaves_out_a_bad_line2_with_one_fault() {
    for v in [json!({"line2": "no"}), json!({"line2": null}), json!({"line2": 1}), json!({"line2": {}})] {
        assert_eq!(Settings::read(&v), (Settings::default(), vec![Fault { key: "line2".into(), reason: "expected a boolean".into() }]), "{v}");
    }
}

/// SL§6.6: `program` is a program name (1 to 48 of `[A-Za-z0-9._-]`, the first not `.`, as the picker); a bad one is left out with one fault; `over` and `to_value`
/// keep it.
#[test]
fn slprogram_read_over_and_to_value() {
    let ok = Settings { program: Some("ranch-hub-mvp".into()), ..Default::default() };
    assert_eq!(Settings::read(&json!({"program": "ranch-hub-mvp"})), (ok.clone(), vec![]));
    for name in ["a..b", "v1.2_x", "A", &"x".repeat(48)] {
        assert_eq!(Settings::read(&json!({"program": name})).1, vec![], "{name}");
    }
    // One rule with the picker (`zygo_work::plan::program_name`).
    assert!(zygo_core::statusline::program_name("a..b") && !zygo_core::statusline::program_name("a/b"));
    for (v, reason) in [
        (json!(""), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!("a/b"), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!(".."), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!("a b"), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!(".hidden"), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!("é"), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!("x".repeat(49)), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!("a:b"), "expected a program name: 1 to 48 of A-Z, a-z, 0-9, ., _ and -, the first not ."),
        (json!(3), "expected a program name"),
        (json!(null), "expected a program name"),
    ] {
        let (s, faults) = Settings::read(&json!({ "program": v }));
        assert_eq!((s, faults), (Settings::default(), vec![fault("program", reason)]), "{v}");
    }
    let other = Settings { program: Some("other".into()), ..Default::default() };
    assert_eq!(ok.over(&other).program.as_deref(), Some("ranch-hub-mvp"));
    assert_eq!(Settings::default().over(&other).program.as_deref(), Some("other"));
    assert_eq!(ok.to_value(), json!({"program": "ranch-hub-mvp"}));
    assert!(!ok.is_empty());
    assert_eq!(Settings::read(&ok.to_value()), (ok, vec![]));
}

/// `over` takes each set key from `self`, else from `lower`; `to_value` holds only the set keys.
#[test]
fn slset_over_to_value_and_is_empty() {
    let (none, t, f) =
        (Settings::default(), Settings { line2: Some(true), ..Default::default() }, Settings { line2: Some(false), ..Default::default() });
    assert_eq!(none.over(&none), none);
    assert_eq!(none.over(&f), f);
    assert_eq!(t.over(&none), t);
    assert_eq!(t.over(&f), t);
    assert_eq!(Settings::default().to_value(), json!({}));
    assert!(Settings::default().is_empty());
    assert!(!f.is_empty());
    assert_eq!(f.to_value(), json!({"line2": false}));
    for s in [none, t, f] {
        assert_eq!(Settings::read(&s.to_value()), (s, vec![]));
    }
}

/// SL§6.2, SL§13 item 6: `overrides.json` keeps each JSON value of `statusline`, and a bad one does not make the file
/// the default.
#[test]
fn slset_overrides_take_each_json_value_of_statusline() {
    use zygo_core::overrides::Overrides;
    use zygo_core::session_dir::SessionDir;
    for text in [r#"{"statusline":"verbose","results":false}"#, r#"{"statusline":{"icons":7,"line2":false},"results":false}"#] {
        let input: Value = serde_json::from_str(text).unwrap();
        let o = Overrides::parse(Some(text.as_bytes()));
        assert_eq!(o.results, Some(false), "{text}");
        assert_eq!(serde_json::to_value(&o).unwrap()["statusline"], input["statusline"], "{text}");
        let t = tempfile::tempdir().unwrap();
        let d = SessionDir::new(t.path().to_path_buf());
        o.save(&d).unwrap();
        assert_eq!(Overrides::load(&d), o, "{text}");
    }
}

/// SL§6.5 "Session form": `view.json` has no `statusline` when none is set, keeps the object it is given, and loads
/// any JSON value of it.
#[test]
fn slset_session_view_statusline_is_absent_when_none_and_kept_when_set() {
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::SessionView;
    assert!(serde_json::to_value(SessionView::default()).unwrap().get("statusline").is_none());
    let t = tempfile::tempdir().unwrap();
    let d = SessionDir::new(t.path().to_path_buf());
    let v = SessionView { statusline: Some(json!({"line2": false})), ..Default::default() };
    v.save(&d).unwrap();
    assert_eq!(SessionView::load(&d).unwrap(), v);
    assert!(std::fs::read_to_string(d.view_json()).unwrap().contains(r#""statusline":{"line2":false}"#));
    let mut raw = serde_json::to_value(SessionView::default()).unwrap();
    raw["statusline"] = json!("x");
    std::fs::write(d.view_json(), raw.to_string()).unwrap();
    assert_eq!(SessionView::load(&d).unwrap().statusline, Some(json!("x")));
}

// ---- SL-5: the line 1 layout keys `line1` and `drop` (status line design SL§6.3, SL-D4, SL-D5, SL-D6) ----

/// Owned ids.
fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

/// Owned groups.
fn groups(list: &[&[&str]]) -> Vec<Vec<String>> {
    list.iter().map(|g| ids(g)).collect()
}

fn fault(key: &str, reason: &str) -> Fault {
    Fault { key: key.into(), reason: reason.into() }
}

/// SL§6.3 "Valid values", SL§13 item 11: each fault of `line1` with its key; the default layout and a layout of an
/// optional and a pinned segment are valid; the id in the reason is escaped (H-C6).
#[test]
fn layout_check_line1_gives_each_fault_with_its_key() {
    assert_eq!(check_line1(&groups(LINE_1)), Ok(()));
    assert_eq!(check_line1(&groups(&[&["git"], &["marker"]])), Ok(()));
    assert_eq!(check_line1(&[]), Err(fault("line1", "expected at least one group")));
    assert_eq!(check_line1(&groups(&[&["work"], &[]])), Err(fault("line1[1]", "empty group")));
    assert_eq!(check_line1(&groups(&[&["phase"], &["work"], &["modle"]])), Err(fault("line1[2][0]", "unknown segment \"modle\"")));
    assert_eq!(check_line1(&groups(&[&["work", "model"], &["model"]])), Err(fault("line1[1][0]", "two times in the list")));
    assert_eq!(check_line1(&groups(&[&["a\u{1b}b"]])), Err(fault("line1[0][0]", "unknown segment \"a\\u{1b}b\"")));
}

/// SL§6.3 "Valid values": each fault of `drop` with its key; the full and the derived default orders and an empty
/// list are valid.
#[test]
fn layout_check_drop_gives_each_fault_with_its_key() {
    let derived: Vec<&str> = LINE_1_DROPS.iter().copied().filter(|id| LINE_1.iter().any(|g| g.contains(id))).collect();
    assert_eq!(check_drop(&ids(&derived)), Ok(()));
    assert_eq!(check_drop(&ids(LINE_1_DROPS)), Ok(()));
    assert_eq!(check_drop(&[]), Ok(()));
    assert_eq!(check_drop(&ids(&["update", "phase"])), Err(fault("drop[1]", "pinned; a pinned segment is never removed")));
    assert_eq!(check_drop(&ids(&["update", "modle"])), Err(fault("drop[1]", "unknown segment \"modle\"")));
    assert_eq!(check_drop(&ids(&["model", "update", "model"])), Err(fault("drop[2]", "two times in the list")));
}

/// SL-D6 rules 2 and 4: `read` takes a valid `line1` and `drop`; a bad one is left out with one fault, the other
/// keys stay, and the faults are in key order (`line1`, `drop`, `line2`).
#[test]
fn layout_read_takes_line1_and_drop_and_leaves_out_a_bad_one() {
    let good = json!({"line1": [["model", "work"], ["git"]], "drop": ["git"], "line2": false});
    let s = Settings { line1: Some(groups(&[&["model", "work"], &["git"]])), drop: Some(ids(&["git"])), line2: Some(false), ..Default::default() };
    assert_eq!(Settings::read(&good), (s.clone(), vec![]));
    assert_eq!(s.to_value(), good);
    for (v, f) in [
        (json!({"line1": "work"}), fault("line1", "expected a list of groups")),
        (json!({"line1": null}), fault("line1", "expected a list of groups")),
        (json!({"line1": [["work"], "model"]}), fault("line1[1]", "expected a list of segment ids")),
        (json!({"line1": [["work", 7]]}), fault("line1[0][1]", "expected a segment id")),
        (json!({"line1": []}), fault("line1", "expected at least one group")),
        (json!({"drop": "model"}), fault("drop", "expected a list of segment ids")),
        (json!({"drop": [["model"]]}), fault("drop[0]", "expected a segment id")),
        (json!({"drop": ["marker"]}), fault("drop[0]", "pinned; a pinned segment is never removed")),
    ] {
        assert_eq!(Settings::read(&v), (Settings::default(), vec![f]), "{v}");
    }
    let three = json!({"line2": "no", "drop": ["modle"], "line1": [["work"]]});
    let want = Settings { line1: Some(groups(&[&["work"]])), ..Default::default() };
    assert_eq!(Settings::read(&three), (want, vec![fault("drop[0]", "unknown segment \"modle\""), fault("line2", "expected a boolean")]));
}

/// SL§6.3: `layout` is the set `line1`, else `LINE_1`; `drop_order` is the set `drop`, else `LINE_1_DROPS` without
/// the ids that the layout does not hold (for the default layout: the 14 ids of the SL§6.3 example, and the
/// quota segments `quota` and `quota.reset` of QH-3).
#[test]
fn layout_and_drop_order_give_the_set_value_else_the_default() {
    let none = Settings::default();
    assert_eq!(none.layout(), groups(LINE_1));
    let spec = [
        "quota.reset",
        "update",
        "trimmed",
        "cache",
        "runtime",
        "tokens",
        "threshold",
        "spend",
        "quota",
        "profile",
        "model",
        "bar",
        "stale",
        "worktree",
        "ctx",
        "work",
    ];
    assert_eq!(none.drop_order(), ids(&spec));
    let custom = Settings { line1: Some(groups(&[&["model", "work"], &["git"]])), ..Default::default() };
    assert_eq!(custom.layout(), groups(&[&["model", "work"], &["git"]]));
    assert_eq!(custom.drop_order(), ids(&["git", "model", "work"]));
    let set = Settings { drop: Some(ids(&["mode"])), ..custom.clone() };
    assert_eq!((set.layout(), set.drop_order()), (custom.layout(), ids(&["mode"])));
}

/// SL§6.5, SL§13 item 11a: `over` takes each key from the higher layer; with no `drop` in a layer, the order is
/// derived from the merged layout, so a session layout that adds `git` gets `git` at its rank.
#[test]
fn layout_over_takes_each_key_and_derives_drop_from_the_merged_layout() {
    let user = Settings { line1: Some(groups(&[&["work"], &["ctx"]])), drop: None, line2: Some(false), ..Default::default() };
    let session = Settings { line1: Some(groups(&[&["work", "git"], &["ctx"]])), ..Default::default() };
    let merged = session.over(&user);
    assert_eq!(merged, Settings { line1: session.line1.clone(), drop: None, line2: Some(false), ..Default::default() });
    assert_eq!(merged.drop_order(), ids(&["git", "ctx", "work"]));
    let with_drop = Settings { drop: Some(ids(&["work"])), ..Default::default() };
    assert_eq!(session.over(&with_drop).drop_order(), ids(&["work"]));
}

// ---- SL-6: the icon set key and the colors by slot (status line design SL§6.4, SL-D7, SL-D8, SL-D6) ----

/// One color.
fn color(weight: Weight, fg: Fg) -> Color {
    Color { weight, fg }
}

/// SL§6.4, SL§13 item 13: each example value of SL§6.4 parses; `text` gives the value back.
#[test]
fn slcolor_parse_gives_each_example_value_and_text_gives_it_back() {
    for (text, want) in [
        ("bright-magenta", color(Weight::Normal, Fg::Bright(5))),
        ("cyan", color(Weight::Normal, Fg::Base(6))),
        ("208/yellow", color(Weight::Normal, Fg::Index { n: 208, fallback: Some(3) })),
        ("dim", color(Weight::Dim, Fg::Default)),
        ("bold blue", color(Weight::Bold, Fg::Base(4))),
        ("172/yellow", color(Weight::Normal, Fg::Index { n: 172, fallback: Some(3) })),
        ("bold 39", color(Weight::Bold, Fg::Index { n: 39, fallback: None })),
        ("default", color(Weight::Normal, Fg::Default)),
        ("black", color(Weight::Normal, Fg::Base(0))),
        ("bright-white", color(Weight::Normal, Fg::Bright(7))),
        ("0", color(Weight::Normal, Fg::Index { n: 0, fallback: None })),
        ("255/white", color(Weight::Normal, Fg::Index { n: 255, fallback: Some(7) })),
        ("dim 208", color(Weight::Dim, Fg::Index { n: 208, fallback: None })),
    ] {
        assert_eq!(Color::parse(text), Ok(want), "{text}");
        assert_eq!(want.text(), text, "{text}");
    }
    // Two forms of one color: `text` gives the short one. Spaces around and between the words are not words.
    assert_eq!(Color::parse("bold default"), Ok(color(Weight::Bold, Fg::Default)));
    assert_eq!(color(Weight::Bold, Fg::Default).text(), "bold");
    assert_eq!(Color::parse(" bold  blue "), Ok(color(Weight::Bold, Fg::Base(4))));
}

/// SL§6.4, H-C6, SL§13 item 14: a control character, a third word, an unknown word, a word out of order and an empty
/// value are refused with a fixed reason that holds no byte of the value.
#[test]
fn slcolor_parse_refuses_each_bad_value_with_a_fixed_reason() {
    for (text, reason) in [
        ("\u{1b}[31m", "a control character"),
        ("red\tbold", "a control character"),
        ("bold\u{7f}", "a control character"),
        ("bold red blue", "more than two words"),
        ("bold bold bold", "more than two words"),
        ("", "expected one or two words"),
        ("  ", "expected one or two words"),
        ("1;31", "unknown color word"),
        ("purple", "unknown color word"),
        ("256", "unknown color word"),
        ("039", "unknown color word"),
        ("+39", "unknown color word"),
        ("208/", "unknown color word"),
        ("208/bright-red", "unknown color word"),
        ("208/default", "unknown color word"),
        ("yellow/208", "unknown color word"),
        ("bright-default", "unknown color word"),
        ("Bold", "unknown color word"),
        ("bold purple", "unknown color word"),
        ("red bold", "expected bold or dim, then a color"),
        ("bold dim", "expected bold or dim, then a color"),
        ("red blue", "expected bold or dim, then a color"),
    ] {
        assert_eq!(Color::parse(text), Err(reason.to_string()), "{text:?}");
    }
}

/// SL§6.1, SL§6.4: each slot of each declared segment is found by `slot`, and its default text parses; `color` gives
/// the parsed default when the slot is not set, else the set value.
#[test]
fn slcolor_each_declared_slot_default_parses_and_is_the_unset_color() {
    let mut n = 0;
    for (_, d) in segments() {
        for s in d.slots {
            assert_eq!(slot(s.name), Some(s), "{}", s.name);
            let want = Color::parse(s.default).unwrap_or_else(|r| panic!("{}: {r}", s.name));
            assert_eq!(Settings::default().color(s.name), want, "{}", s.name);
            n += 1;
        }
    }
    assert!(n >= 34, "{n}");
    let set = Settings { colors: BTreeMap::from([("model".to_string(), color(Weight::Bold, Fg::Bright(5)))]), ..Default::default() };
    assert_eq!(set.color("model"), color(Weight::Bold, Fg::Bright(5)));
    assert_eq!(set.color("profile"), color(Weight::Normal, Fg::Base(6)));
    assert_eq!(slot("nope"), None);
}

/// SL§6.4 "Fault", SL-D6: the key of a fault is `colors.<slot>`; a slot that is not declared is refused before its
/// value; the slot name in the key is escaped (H-C6).
#[test]
fn slcolor_check_color_gives_the_fault_of_the_slot() {
    assert_eq!(check_color("bar.low", "cyan"), Ok(color(Weight::Normal, Fg::Base(6))));
    assert_eq!(check_color("model", "bold bold bold"), Err(fault("colors.model", "more than two words")));
    assert_eq!(check_color("nope", "red"), Err(fault("colors.nope", "unknown slot")));
    assert_eq!(check_color("nope", "\u{1b}[31m"), Err(fault("colors.nope", "unknown slot")));
    assert_eq!(check_color("a\u{1b}b", "red"), Err(fault("colors.a\\u{1b}b", "unknown slot")));
}

/// SL§6.4, SL-D7, SL-D6 rules 2 and 4: `read` takes `icons` and each valid slot of `colors`; a bad value is left out
/// with one fault and the other slots stay; the faults are in key order; `to_value` gives back what `read` took.
#[test]
fn slcolor_read_takes_icons_and_each_valid_slot() {
    let good = json!({"icons": "plain", "colors": {"model": "bright-magenta", "bar.low": "cyan", "worktree": "208/yellow"}});
    let (s, faults) = Settings::read(&good);
    assert_eq!(faults, vec![]);
    assert_eq!((s.icons, s.colors.len()), (Some(Icons::Plain), 3));
    assert_eq!(s.color("worktree"), color(Weight::Normal, Fg::Index { n: 208, fallback: Some(3) }));
    assert_eq!(s.to_value(), good);
    for (text, icons) in [("auto", Icons::Auto), ("nerd", Icons::Nerd), ("plain", Icons::Plain)] {
        assert_eq!(Settings::read(&json!({"icons": text})).0.icons, Some(icons), "{text}");
    }
    let bad = json!({
        "colors": {"model": "bright-magenta", "nope": "red", "work": "bold bold bold", "profile": "\u{1b}[31m", "ctx": 7, "spend": "1;31"},
        "line2": false,
        "icons": "fancy"
    });
    let (s, faults) = Settings::read(&bad);
    assert_eq!((s.icons, s.line2), (None, Some(false)));
    assert_eq!(s.colors, BTreeMap::from([("model".to_string(), color(Weight::Normal, Fg::Bright(5)))]));
    assert_eq!(
        faults,
        vec![
            fault("icons", "expected auto, nerd or plain"),
            fault("colors.nope", "unknown slot"),
            fault("colors.work", "more than two words"),
            fault("colors.profile", "a control character"),
            fault("colors.ctx", "expected a color value"),
            fault("colors.spend", "unknown color word"),
        ]
    );
    for v in [json!({"colors": "red"}), json!({"colors": ["red"]}), json!({"colors": null})] {
        assert_eq!(Settings::read(&v), (Settings::default(), vec![fault("colors", "expected an object")]), "{v}");
    }
    for v in [json!({"icons": 7}), json!({"icons": "Nerd"}), json!({"icons": null})] {
        assert_eq!(Settings::read(&v), (Settings::default(), vec![fault("icons", "expected auto, nerd or plain")]), "{v}");
    }
    assert_eq!(Settings::read(&json!({"colors": {}})), (Settings::default(), vec![]));
}

/// SL§6.5: `over` joins `colors` slot by slot and takes `icons` from the higher layer.
#[test]
fn slcolor_over_joins_colors_slot_by_slot() {
    let (view, _) = Settings::read(&json!({"icons": "nerd", "colors": {"model": "red", "profile": "dim"}}));
    let (session, _) = Settings::read(&json!({"colors": {"model": "cyan", "work": "bold 39"}}));
    let merged = session.over(&view);
    assert_eq!(merged.to_value(), json!({"icons": "nerd", "colors": {"model": "cyan", "profile": "dim", "work": "bold 39"}}));
    assert_eq!(Settings::read(&json!({"icons": "auto"})).0.over(&view).icons, Some(Icons::Auto));
}

/// S1: the `program` value takes the path form `docs/<dir>/<program>[/graph.md]` at each layer that reads it
/// (`Settings::read`, the one `check_program` of config check, the launch flag and the session verb).
#[test]
fn slprogram_path_form_is_accepted_and_bad_paths_are_refused() {
    use zygo_core::statusline::{check_program, BAD_PROGRAM};
    for ok in ["docs/sdlc/foo", "docs/work/foo/graph.md", "./docs/sdlc/foo"] {
        assert_eq!(check_program(ok), Ok(ok), "{ok}");
        let want = Settings { program: Some(ok.into()), ..Default::default() };
        assert_eq!(Settings::read(&json!({"program": ok})), (want.clone(), vec![]), "{ok}");
        let low = Settings { program: Some("other".into()), ..Default::default() };
        assert_eq!(want.over(&low).program.as_deref(), Some(ok));
        assert_eq!(want.to_value(), json!({"program": ok}));
    }
    for bad in ["docs/sdlc", "docs/sdlc/foo/bar", "docs/sdlc/../foo", "../docs/sdlc/foo", "/docs/sdlc/foo", "docs/sdlc/f oo", "foo/graph.md", "a/b"] {
        assert_eq!(check_program(bad), Err(BAD_PROGRAM), "{bad}");
        assert_eq!(Settings::read(&json!({"program": bad})), (Settings::default(), vec![fault("program", BAD_PROGRAM)]), "{bad}");
    }
}
