//! `zygo workspace` (W§12): the member line holds the member name when the member has a valid one (ML-4, mail design
//! M§6, auto-enlistment design E§5.8).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use zygo_workspace::admin::status;
use zygo_workspace::state::{MemberRecord, Store};
use zygo_workspace::zcore::paths::Paths;
use zygo_workspace::zcore::Agent;

const WS_ID: &str = "0123456789abcdef";

fn paths(t: &Path) -> Paths {
    Paths {
        config_file: t.join("config.toml"),
        cache_dir: t.join("cache"),
        data_dir: t.join("data"),
        sessions_dir: t.join("cache/sessions"),
        marketplaces_dir: t.join("cache/marketplaces"),
        plugin_store: t.join("data/plugins"),
        approvals_file: t.join("data/approvals.toml"),
        usage_db: t.join("data/usage.db"),
    }
}

/// The workspace with one member for each `(key, name)`; the member is `ended`, with no agent session.
fn seed(p: &Paths, members: &[(&str, Option<&str>)]) {
    Store::open(p, WS_ID)
        .update(Duration::from_secs(5), &mut |w| {
            w.name = "app".into();
            w.common_dir = PathBuf::from("/r/.git");
            w.main_root = PathBuf::from("/r");
            w.tmux_session = "zygo-app".into();
            for (key, name) in members {
                let mut m = MemberRecord::new(Agent::DEFAULT);
                m.name = name.map(String::from);
                w.members.insert((*key).to_string(), m);
            }
            Ok(())
        })
        .unwrap();
}

fn lines(p: &Paths) -> Vec<String> {
    status(p, Path::new("/"), Some(OsStr::new(WS_ID))).unwrap().lines().map(String::from).collect()
}

fn line_of<'a>(all: &'a [String], key: &str) -> &'a str {
    all.iter().find(|l| l.starts_with(&format!("{key} "))).unwrap_or_else(|| panic!("no line for {key}: {all:?}"))
}

#[test] // ML-4: a member with a valid name shows it; the key stays the first field
fn member_line_holds_a_valid_name() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(t.path());
    seed(&p, &[("kaaaaaaaa", Some("alpha-2"))]);
    let all = lines(&p);
    let l = line_of(&all, "kaaaaaaaa");
    assert!(l.split(' ').any(|f| f == "alpha-2"), "{l}");
    assert!(l.contains(" ended -"), "state and session keep their place: {l}");
}

#[test] // ML-4: no name, and a name that fails valid_member_name (reserved word, bad form), show no name
fn member_line_has_no_name_for_none_or_invalid() {
    let t = tempfile::tempdir().unwrap();
    let p = paths(t.path());
    seed(&p, &[("kaaaaaaaa", None), ("kbbbbbbbb", Some("all")), ("kcccccccc", Some("Bad Name")), ("kdddddddd", Some("kzzzzzzzz"))]);
    let all = lines(&p);
    for (key, bad) in [("kaaaaaaaa", ""), ("kbbbbbbbb", "all"), ("kcccccccc", "Bad"), ("kdddddddd", "kzzzzzzzz")] {
        let l = line_of(&all, key);
        assert!(!l.contains("name"), "{l}");
        if !bad.is_empty() {
            assert!(!l.contains(bad), "{l}");
        }
        assert_eq!(l.split(' ').count(), 4, "key, kind, state, session only: {l}");
    }
}
