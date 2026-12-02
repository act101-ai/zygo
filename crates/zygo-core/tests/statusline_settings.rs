//! SL-3: the status line settings (status line design SL§6.5, SL-C3, SL-D6 rules 2 and 4).

use serde_json::{json, Value};
use zygo_core::module::order::{LINE_1, LINE_1_DROPS};
use zygo_core::statusline::{check_drop, check_line1, Fault, Settings};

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
    assert_eq!(Settings::read(&json!({"icons": 7, "line2": false})), (Settings { line2: Some(false), ..Default::default() }, vec![]));
    assert_eq!(Settings::read(&json!({})), (Settings::default(), vec![]));
}

/// SL-D6: a `line2` that is not a boolean is left out with one fault.
#[test]
fn slset_read_leaves_out_a_bad_line2_with_one_fault() {
    for v in [json!({"line2": "no"}), json!({"line2": null}), json!({"line2": 1}), json!({"line2": {}})] {
        assert_eq!(Settings::read(&v), (Settings::default(), vec![Fault { key: "line2".into(), reason: "expected a boolean".into() }]), "{v}");
    }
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
    let s = Settings { line1: Some(groups(&[&["model", "work"], &["git"]])), drop: Some(ids(&["git"])), line2: Some(false) };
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
/// the ids that the layout does not hold (for the default layout: the 14 ids of the SL§6.3 example).
#[test]
fn layout_and_drop_order_give_the_set_value_else_the_default() {
    let none = Settings::default();
    assert_eq!(none.layout(), groups(LINE_1));
    let spec =
        ["update", "trimmed", "cache", "runtime", "tokens", "threshold", "spend", "profile", "model", "bar", "stale", "worktree", "ctx", "work"];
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
    let user = Settings { line1: Some(groups(&[&["work"], &["ctx"]])), drop: None, line2: Some(false) };
    let session = Settings { line1: Some(groups(&[&["work", "git"], &["ctx"]])), ..Default::default() };
    let merged = session.over(&user);
    assert_eq!(merged, Settings { line1: session.line1.clone(), drop: None, line2: Some(false) });
    assert_eq!(merged.drop_order(), ids(&["git", "ctx", "work"]));
    let with_drop = Settings { drop: Some(ids(&["work"])), ..Default::default() };
    assert_eq!(session.over(&with_drop).drop_order(), ids(&["work"]));
}
