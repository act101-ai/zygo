//! The work-item source registry `SOURCES` (FM§6.11.1, acceptance item 26).

use std::collections::HashSet;

use zygo_config::WorkConfig;
use zygo_work::sources::{self, SOURCES};

fn names() -> Vec<&'static str> {
    SOURCES.iter().map(|r| r.name).collect()
}

#[test]
fn sourcetable_names_are_unique() {
    let n = names();
    let set: HashSet<&str> = n.iter().copied().collect();
    assert_eq!(set.len(), n.len(), "a name of SOURCES is not unique: {n:?}");
}

#[test]
fn sourcetable_names_equal_the_work_sources_default() {
    assert_eq!(names(), WorkConfig::default().sources);
}

#[test]
fn sourcetable_make_gives_a_source_of_the_row_name() {
    for r in SOURCES {
        assert_eq!((r.make)().name(), r.name);
        assert_eq!(sources::by_name(r.name).map(|s| s.name()), Some(r.name));
    }
}

#[test]
fn sourcetable_by_name_gives_none_for_a_name_with_no_row() {
    for n in ["jira", "", "Work-Graph", "branch "] {
        assert!(sources::by_name(n).is_none(), "{n:?}");
    }
}

#[test]
fn sourcetable_by_name_has_no_match_on_a_name() {
    let src = include_str!("../src/sources.rs");
    let start = src.find("pub fn by_name(").expect("sources.rs holds by_name");
    let body = &src[start..];
    let body = &body[..body.find("\n}\n").expect("by_name ends") + 2];
    assert!(!body.contains("match"), "by_name holds a match:\n{body}");
    for r in SOURCES {
        let quoted = format!("\"{}\"", r.name);
        assert!(!body.contains(&quoted), "by_name names {quoted}:\n{body}");
    }
}
