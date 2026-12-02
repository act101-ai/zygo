//! The segment registry (status line design SL§6.1, P5-1): the 22 declared line 1 segments against the table of
//! SL§6.1, their gate, the four order lists and the order-list test with one planted fault for each rule
//! (acceptance item 2).

use zygo_core::module::order::{self, segment_faults, LINE_1, LINE_1_DROPS, LINE_2, LINE_2_DROPS};
use zygo_core::module::{gate_of, owner, segment, segments, Clients, Contribution, Line, Module, SegDecl, Slot, OPEN};

/// One row of the table of SL§6.1: the id, the module, the pinned flag, and the slots with their default texts.
type Row = (&'static str, &'static str, bool, &'static [(&'static str, &'static str)]);

/// The 22 entries of SL§6.1, in the order of `segments()`: `Module::ALL` order, then declaration order.
const TABLE: &[Row] = &[
    ("trimmed", "results", false, &[("trimmed", "dim")]),
    ("name", "mail", true, &[("name", "bold")]),
    ("mail", "mail", true, &[("mail", "yellow")]),
    ("phase", "statusline", true, &[("phase.building", "yellow"), ("phase.draining", "red"), ("phase.stopping", "bold red"), ("phase.down", "dim")]),
    ("work", "statusline", false, &[("work", "bold blue"), ("work.branch", "blue")]),
    ("worktree", "statusline", false, &[("worktree", "172/yellow")]),
    ("model", "statusline", false, &[("model", "magenta")]),
    ("profile", "statusline", false, &[("profile", "cyan")]),
    ("ctx", "statusline", false, &[("ctx", "default"), ("ctx.window", "dim")]),
    ("bar", "statusline", false, &[("bar.low", "green"), ("bar.mid", "yellow"), ("bar.high", "red")]),
    ("threshold", "statusline", false, &[("threshold", "dim")]),
    ("tokens", "statusline", false, &[("tokens", "dim")]),
    ("spend", "statusline", false, &[("spend", "green"), ("spend.notional", "dim")]),
    ("cache", "statusline", false, &[("cache", "dim"), ("cache.low", "red")]),
    ("runtime", "statusline", false, &[("runtime", "dim")]),
    ("stale", "statusline", false, &[("stale", "dim")]),
    ("marker", "statusline", true, &[("marker.offline", "red"), ("marker.suspended", "yellow"), ("marker.ended", "red")]),
    ("update", "statusline", false, &[("update", "yellow")]),
    ("git", "statusline", false, &[("git", "cyan")]),
    ("effort", "statusline", false, &[("effort", "magenta")]),
    ("mode", "statusline", false, &[("mode", "dim"), ("mode.serve", "green")]),
    ("percent", "statusline", false, &[("percent", "default")]),
];

fn m(id: &str) -> Module {
    id.parse().unwrap()
}

/// Each declared segment, in the order of `segments()`.
fn decls() -> Vec<&'static SegDecl> {
    segments().into_iter().map(|(_, d)| d).collect()
}

/// The faults of `decls` with the real lists, except where a test gives its own list.
fn faults(decls: &[&SegDecl], line_1: &[&[&str]], line_1_drops: &[&str], line_2: &[&[&str]]) -> Vec<String> {
    segment_faults(decls, line_1, line_1_drops, line_2, LINE_2_DROPS)
}

#[test] // SL§6.1 "The entries": module, line, pinned flag, slot names and default texts of each of the 22 ids
fn segreg_each_entry_matches_the_table_of_sl_6_1() {
    let got = segments();
    let ids: Vec<&str> = got.iter().map(|(_, d)| d.name).collect();
    let want: Vec<&str> = TABLE.iter().map(|r| r.0).collect();
    assert_eq!(ids, want);
    for ((module, d), (id, owner_id, pinned, slots)) in got.iter().zip(TABLE) {
        assert!(*module == m(owner_id), "module of {id}");
        assert_eq!(d.line, Line::One, "line of {id}");
        assert_eq!(d.pinned, *pinned, "pinned of {id}");
        let want: Vec<Slot> = slots.iter().map(|&(name, default)| Slot { name, default }).collect();
        assert_eq!(d.slots, want.as_slice(), "slots of {id}");
        assert_eq!(segment(id).map(|s| s.name), Some(*id), "segment({id})");
        assert!(owner(Contribution::Segment, id) == Some(m(owner_id)), "owner of {id}");
    }
    assert!(segment("head").is_none());
    assert!(segment("nothing").is_none());
}

#[test] // SL§6.1: the gate of a segment is the gate of its module, with no added need
fn segreg_each_gate_is_the_gate_of_its_module() {
    let same_clients = |a: Clients, b: Clients| match (a, b) {
        (Clients::All, Clients::All) => true,
        (Clients::Fact(f), Clients::Fact(g)) => std::ptr::fn_addr_eq(f, g),
        _ => false,
    };
    for (module, d) in segments() {
        let (g, mg) = (&d.gate, &module.spec().gate);
        assert!(same_clients(g.clients, mg.clients), "clients of {}", d.name);
        assert_eq!(g.needs, mg.needs, "needs of {} (no added need)", d.name);
        assert_eq!(g.also, mg.also, "also of {}", d.name);
        assert_eq!(g.listed, mg.listed, "listed of {}", d.name);
        assert!(gate_of(Contribution::Segment, d.name).is_some_and(|(o, _)| o == module), "gate_of {}", d.name);
    }
}

#[test] // SL§6.3 defaults; SL§6.1 drop ranks 1 to 18; line 2 is filled by SL-14
fn segreg_order_lists_have_the_default_values() {
    let line_1: &[&[&str]] = &[
        &["phase", "name", "mail", "work", "worktree"],
        &["model", "profile"],
        &["ctx", "bar", "threshold"],
        &["tokens"],
        &["spend"],
        &["cache"],
        &["trimmed"],
        &["runtime"],
        &["stale", "marker"],
        &["update"],
    ];
    assert_eq!(LINE_1, line_1);
    let drops: &[&str] = &[
        "update",
        "mode",
        "trimmed",
        "cache",
        "runtime",
        "tokens",
        "effort",
        "git",
        "percent",
        "threshold",
        "spend",
        "profile",
        "model",
        "bar",
        "stale",
        "worktree",
        "ctx",
        "work",
    ];
    assert_eq!(LINE_1_DROPS, drops);
    assert!(order::LINE_2.is_empty());
    assert!(order::LINE_2_DROPS.is_empty());
}

#[test] // SL§6.1 order-list test: the real lists pass
fn segreg_segment_faults_of_the_real_lists_is_empty() {
    assert_eq!(segment_faults(&decls(), LINE_1, LINE_1_DROPS, LINE_2, LINE_2_DROPS), Vec::<String>::new());
}

#[test] // rule 1: each name of each list is a declared segment of that list's line
fn segreg_planted_undeclared_name_is_a_fault() {
    let mut line_1: Vec<&[&str]> = LINE_1.to_vec();
    line_1[1] = &["model", "modle", "profile"];
    assert_eq!(faults(&decls(), &line_1, LINE_1_DROPS, LINE_2), ["LINE_1: modle: not a declared segment of line 1"]);
}

#[test] // rule 2: no name two times in one list (groups flattened)
fn segreg_planted_name_two_times_is_a_fault() {
    let mut line_1: Vec<&[&str]> = LINE_1.to_vec();
    line_1.push(&["work"]);
    assert_eq!(faults(&decls(), &line_1, LINE_1_DROPS, LINE_2), ["LINE_1: work: 2 times in the list"]);
}

#[test] // rule 3: each declared segment that is not pinned is in the drop list of its line
fn segreg_planted_unpinned_segment_in_no_drop_list_is_a_fault() {
    static X: SegDecl = SegDecl { name: "x", gate: OPEN, line: Line::One, pinned: false, slots: &[Slot { name: "x", default: "dim" }] };
    let mut decls = decls();
    decls.push(&X);
    let mut line_1: Vec<&[&str]> = LINE_1.to_vec();
    line_1.push(&["x"]);
    assert_eq!(faults(&decls, &line_1, LINE_1_DROPS, LINE_2), ["LINE_1_DROPS: x: not pinned and not in the list"]);
}

#[test] // rule 4: no pinned segment in a drop list
fn segreg_planted_pinned_segment_in_a_drop_list_is_a_fault() {
    let mut drops = LINE_1_DROPS.to_vec();
    drops.push("phase");
    assert_eq!(faults(&decls(), LINE_1, &drops, LINE_2), ["LINE_1_DROPS: phase: pinned, so in no drop list"]);
}

#[test] // acceptance item 2: the removal of one name from LINE_1_DROPS is a fault
fn segreg_a_name_removed_from_line_1_drops_is_a_fault() {
    let drops: Vec<&str> = LINE_1_DROPS.iter().copied().filter(|n| *n != "work").collect();
    assert_eq!(faults(&decls(), LINE_1, &drops, LINE_2), ["LINE_1_DROPS: work: not pinned and not in the list"]);
}

#[test] // rule 1 "of that line": a line 1 segment in a line 2 list
fn segreg_a_line_1_name_in_line_2_is_a_fault() {
    let line_2: &[&[&str]] = &[&["work"]];
    assert_eq!(faults(&decls(), LINE_1, LINE_1_DROPS, line_2), ["LINE_2: work: not a declared segment of line 2"]);
}
