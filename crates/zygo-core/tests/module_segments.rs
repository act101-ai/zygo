//! The segment registry (status line design SL§6.1, P5-1): the 22 declared line 1 segments and the 9 line 2 segments of SL§6.8 against the table of
//! SL§6.1, their gate, the four order lists and the order-list test with one planted fault for each rule
//! (acceptance item 2).

use zygo_core::module::order::{self, segment_faults, LINE_1, LINE_1_DROPS, LINE_2, LINE_2_DROPS};
use zygo_core::module::{gate_of, owner, segment, segment_plugin, segments, Clients, Contribution, Line, Module, SegDecl, SegOwner, Slot, OPEN};
use zygo_core::statusline::{check_drop, check_line1, Fault};

/// One row of the table of SL§6.1: the id, the declarer (a module id, the plugin `zygo-hud` that the line 1 segments
/// of `statusline` moved to, PH-18, D31, or the plugin `zygo-mail` that the segments of `mail` moved to, PH-21), the pinned flag, and the slots with their default texts.
type Row = (&'static str, &'static str, bool, &'static [(&'static str, &'static str)]);

/// The 22 entries of SL§6.1, in the order of `segments()`: `Module::ALL` order, then declaration order; the segments of
/// `zygo-hud` in the place of `statusline`.
const TABLE: &[Row] = &[
    ("trimmed", "results", false, &[("trimmed", "dim")]),
    ("name", "zygo-mail", true, &[("name", "bold")]),
    ("mail", "zygo-mail", true, &[("mail", "yellow")]),
    ("phase", "zygo-hud", true, &[("phase.building", "yellow"), ("phase.draining", "red"), ("phase.stopping", "bold red"), ("phase.down", "dim")]),
    ("work", "zygo-hud", false, &[("work", "bold blue"), ("work.branch", "blue")]),
    ("worktree", "zygo-hud", false, &[("worktree", "172/yellow")]),
    ("model", "zygo-hud", false, &[("model", "magenta")]),
    ("profile", "zygo-hud", false, &[("profile", "cyan")]),
    ("ctx", "zygo-hud", false, &[("ctx", "default"), ("ctx.window", "dim")]),
    ("bar", "zygo-hud", false, &[("bar.low", "green"), ("bar.mid", "yellow"), ("bar.high", "red")]),
    ("threshold", "zygo-hud", false, &[("threshold", "dim")]),
    ("tokens", "zygo-hud", false, &[("tokens", "dim")]),
    ("spend", "zygo-hud", false, &[("spend", "green"), ("spend.notional", "dim")]),
    ("quota", "zygo-hud", false, &[("quota.low", "green"), ("quota.mid", "yellow"), ("quota.high", "red")]),
    ("quota.reset", "zygo-hud", false, &[("quota.reset", "dim")]),
    ("cache", "zygo-hud", false, &[("cache", "dim"), ("cache.low", "red")]),
    ("runtime", "zygo-hud", false, &[("runtime", "dim")]),
    ("stale", "zygo-hud", false, &[("stale", "dim")]),
    ("marker", "zygo-hud", true, &[("marker.offline", "red"), ("marker.suspended", "yellow"), ("marker.ended", "red")]),
    ("update", "zygo-hud", false, &[("update", "yellow")]),
    ("git", "zygo-hud", false, &[("git", "cyan")]),
    ("effort", "zygo-hud", false, &[("effort", "magenta")]),
    ("mode", "zygo-hud", false, &[("mode", "dim"), ("mode.serve", "green")]),
    ("percent", "zygo-hud", false, &[("percent", "default")]),
];

fn m(id: &str) -> Module {
    id.parse().unwrap()
}

/// The declarer of the id `owner_id` of a table row: a plugin (`zygo-hud`, `zygo-mail`, `zygo-work`), else the module.
fn declarer(owner_id: &'static str) -> SegOwner {
    if owner_id == "zygo-hud" || owner_id == "zygo-mail" || owner_id == "zygo-work" {
        SegOwner::Plugin(owner_id)
    } else {
        SegOwner::Module(m(owner_id))
    }
}

/// The module of `owner` and `gate_of` for the id `owner_id`: none for a plugin's segment.
fn owner_module(owner_id: &'static str) -> Option<Module> {
    match declarer(owner_id) {
        SegOwner::Module(module) => Some(module),
        SegOwner::Plugin(_) => None,
    }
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
    let got: Vec<_> = segments().into_iter().filter(|(_, d)| d.line == Line::One).collect();
    let ids: Vec<&str> = got.iter().map(|(_, d)| d.name).collect();
    let want: Vec<&str> = TABLE.iter().map(|r| r.0).collect();
    assert_eq!(ids, want);
    for ((by, d), (id, owner_id, pinned, slots)) in got.iter().zip(TABLE) {
        assert_eq!(*by, declarer(owner_id), "declarer of {id}");
        assert_eq!(d.line, Line::One, "line of {id}");
        assert_eq!(d.pinned, *pinned, "pinned of {id}");
        let want: Vec<Slot> = slots.iter().map(|&(name, default)| Slot { name, default }).collect();
        assert_eq!(d.slots, want.as_slice(), "slots of {id}");
        assert_eq!(segment(id).map(|s| s.name), Some(*id), "segment({id})");
        assert!(owner(Contribution::Segment, id) == owner_module(owner_id), "owner of {id}");
        assert_eq!(segment_plugin(id), owner_id.starts_with("zygo-").then_some(*owner_id), "segment_plugin({id})");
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
    for (by, d) in segments() {
        // A plugin's segment has the open gate: the gate of `statusline`, the frame that shows it.
        let module = match by {
            SegOwner::Module(module) => module,
            SegOwner::Plugin(_) => m("statusline"),
        };
        let (g, mg) = (&d.gate, &module.spec().gate);
        assert!(same_clients(g.clients, mg.clients), "clients of {}", d.name);
        assert_eq!(g.needs, mg.needs, "needs of {} (no added need)", d.name);
        assert_eq!(g.also, mg.also, "also of {}", d.name);
        assert_eq!(g.listed, mg.listed, "listed of {}", d.name);
        let want = match by {
            SegOwner::Module(module) => Some(module),
            SegOwner::Plugin(_) => None,
        };
        assert!(gate_of(Contribution::Segment, d.name).map(|(o, _)| o) == want, "gate_of {}", d.name);
    }
}

#[test] // SL§6.3 defaults; SL§6.1 drop ranks 1 to 20
fn segreg_order_lists_have_the_default_values() {
    let line_1: &[&[&str]] = &[
        &["phase", "name", "mail", "work", "worktree"],
        &["model", "profile"],
        &["ctx", "bar", "threshold"],
        &["tokens"],
        &["spend", "quota", "quota.reset"],
        &["cache"],
        &["trimmed"],
        &["runtime"],
        &["stale", "marker"],
        &["update"],
    ];
    assert_eq!(LINE_1, line_1);
    let drops: &[&str] = &[
        "quota.reset",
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
        "quota",
        "profile",
        "model",
        "bar",
        "stale",
        "worktree",
        "ctx",
        "work",
    ];
    assert_eq!(LINE_1_DROPS, drops);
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
    static X: SegDecl =
        SegDecl { name: "x", gate: OPEN, line: Line::One, pinned: false, slots: &[Slot { name: "x", default: "dim" }], capability: "A-9" };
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

/// The nine line 2 entries of SL§6.8, in declaration order; of the module `plan` (FM§6.1, FM-D2).
const LINE2_TABLE: &[Row] = &[
    ("plan.program", "zygo-work", true, &[("plan.program", "bold blue")]),
    ("plan.bar", "zygo-work", false, &[("plan.bar", "green")]),
    ("plan.count", "zygo-work", true, &[("plan.count", "default")]),
    ("plan.running", "zygo-work", false, &[("plan.running", "cyan")]),
    ("plan.blocked", "zygo-work", false, &[("plan.blocked", "red")]),
    ("plan.round", "zygo-work", false, &[("plan.round", "dim")]),
    ("plan.ready", "zygo-work", false, &[("plan.ready", "dim")]),
    ("plan.report", "zygo-work", false, &[("plan.report", "default")]),
    ("plan.age", "zygo-work", false, &[("plan.age", "dim"), ("plan.age.old", "yellow")]),
];

#[test] // SL§6.8: the nine line 2 entries (of the plugin `zygo-work`, PH-24): declarer, pinned flag, slots and defaults; 22 + 9 declared segments
fn line2_each_entry_matches_the_table_of_sl_6_8() {
    let got: Vec<(SegOwner, &SegDecl)> = segments().into_iter().filter(|(_, d)| d.line == Line::Two).collect();
    let ids: Vec<&str> = got.iter().map(|(_, d)| d.name).collect();
    let want: Vec<&str> = LINE2_TABLE.iter().map(|r| r.0).collect();
    assert_eq!(ids, want);
    for ((by, d), (id, owner_id, pinned, slots)) in got.iter().zip(LINE2_TABLE) {
        assert_eq!(*by, declarer(owner_id), "declarer of {id}");
        assert_eq!(d.pinned, *pinned, "pinned of {id}");
        let want: Vec<Slot> = slots.iter().map(|&(name, default)| Slot { name, default }).collect();
        assert_eq!(d.slots, want.as_slice(), "slots of {id}");
        assert!(owner(Contribution::Segment, id) == owner_module(owner_id), "owner of {id}");
        assert_eq!(segment_plugin(id), Some(*owner_id), "segment_plugin({id})");
    }
    assert_eq!(segments().len(), 33); // quota HUD QH-3: `quota` and `quota.reset` on line 1
}

#[test] // SL§6.8 groups and drop ranks 1 to 6 (`plan.age` goes with `plan.report`); the SL§6.1 order-list test passes
fn line2_order_lists_have_the_values_of_sl_6_8() {
    let groups: &[&[&str]] = &[
        &["plan.program"],
        &["plan.bar", "plan.count"],
        &["plan.running"],
        &["plan.blocked"],
        &["plan.round"],
        &["plan.ready"],
        &["plan.report", "plan.age"],
    ];
    assert_eq!(order::LINE_2, groups);
    assert_eq!(LINE_2_DROPS, ["plan.ready", "plan.round", "plan.running", "plan.blocked", "plan.bar", "plan.report", "plan.age"]);
    assert_eq!(segment_faults(&decls(), LINE_1, LINE_1_DROPS, LINE_2, LINE_2_DROPS), Vec::<String>::new());
}

#[test] // acceptance: a name removed from LINE_2_DROPS is a fault; a pinned line 2 name in it is a fault
fn line2_a_name_removed_from_line_2_drops_is_a_fault() {
    let drops: Vec<&str> = LINE_2_DROPS.iter().copied().filter(|n| *n != "plan.age").collect();
    assert_eq!(segment_faults(&decls(), LINE_1, LINE_1_DROPS, LINE_2, &drops), ["LINE_2_DROPS: plan.age: not pinned and not in the list"]);
    let mut pinned = LINE_2_DROPS.to_vec();
    pinned.push("plan.count");
    assert_eq!(segment_faults(&decls(), LINE_1, LINE_1_DROPS, LINE_2, &pinned), ["LINE_2_DROPS: plan.count: pinned, so in no drop list"]);
}

#[test] // SL§6.3, D70 o (backlog SL-5 line): a line 2 id in `line1` or `drop` is still `unknown segment`
fn line2_id_in_line1_or_drop_is_an_unknown_segment() {
    let fault = |key: &str| Fault { key: key.into(), reason: "unknown segment \"plan.bar\"".into() };
    assert_eq!(check_line1(&[vec!["plan.bar".to_string()]]), Err(fault("line1[0][0]")));
    assert_eq!(check_drop(&["plan.bar".to_string()]), Err(fault("drop[0]")));
}
