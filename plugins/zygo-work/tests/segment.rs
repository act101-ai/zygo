//! The line 2 segments of the plugin (PH-24) on the build machine: the runs of each segment for a status payload, as
//! the frame rendered them (`crates/zygo-hooks/src/statusline/render.rs`, SL§6.8).

use serde_json::{json, Value};
use zygo_work::segment::{render, SEGMENTS};

fn runs(name: &str, payload: &Value) -> Option<Value> {
    render(name, &payload.to_string()).map(|t| serde_json::from_str(&t).unwrap())
}

fn payload(icons: &str) -> Value {
    json!({
        "now": 100 + 31 * 60,
        "icons": icons,
        "plan": {"program": "a-program-name-longer-than-24-cells", "total": 5, "done": 2, "running": ["G-1"], "blocked": [], "ready": ["G-2", "G-3", "G-4", "G-5"]},
        "report": {"at": 100, "text": "in\nwork", "program": null, "round": 3},
    })
}

#[test] // SL§6.8: each segment's runs and slots; the bar's empty cells have the fixed style `dim`
fn each_segment_gives_the_runs_of_the_frame() {
    let p = payload("nerd");
    assert_eq!(runs("plan.program", &p), Some(json!([["plan.program", "◆ a-program-name-longer-t…"]])));
    assert_eq!(runs("plan.bar", &p), Some(json!([["plan.bar", "▰▰"], ["=dim", "▱▱▱"]])));
    assert_eq!(runs("plan.count", &p), Some(json!([["plan.count", "2/5"]])));
    assert_eq!(runs("plan.running", &p), Some(json!([["plan.running", "▶ G-1"]])));
    assert_eq!(runs("plan.blocked", &p), None, "an empty list");
    assert_eq!(runs("plan.ready", &p), Some(json!([["plan.ready", "▷ G-2 G-3 G-4 +1"]])));
    assert_eq!(runs("plan.round", &p), Some(json!([["plan.round", "r3"]])));
    assert_eq!(runs("plan.report", &p), Some(json!([["plan.report", "in\\nwork"]])));
    assert_eq!(runs("plan.age", &p), Some(json!([["plan.age.old", "31m"]])), "above 30 minutes");
    let plain = payload("plain");
    assert_eq!(runs("plan.program", &plain).unwrap()[0][1].as_str().unwrap().chars().next(), Some('♦'));
    assert_eq!(runs("plan.bar", &plain), Some(json!([["plan.bar", "■■"], ["=dim", "□□□"]])));
}

#[test] // SL§6.8: a total of 0 gives no bar and no count; no plan and no report give no segment
fn segments_with_no_data_are_absent() {
    let empty = json!({"now": 0, "icons": "nerd", "plan": {"program": "gx", "total": 0, "done": 0, "running": [], "blocked": [], "ready": []}, "report": null});
    assert_eq!(runs("plan.bar", &empty), None);
    assert_eq!(runs("plan.count", &empty), None);
    assert_eq!(runs("plan.program", &empty), Some(json!([["plan.program", "◆ gx"]])));
    let full = json!({"now": 0, "icons": "nerd", "plan": {"program": "gx", "total": 2, "done": 2, "running": [], "blocked": [], "ready": []}, "report": null});
    assert_eq!(runs("plan.bar", &full), Some(json!([["plan.bar", "▰▰▰▰▰"]])));
    let none = json!({"now": 0, "icons": "nerd", "plan": null, "report": null});
    for name in SEGMENTS {
        assert_eq!(runs(name, &none), None, "{name}");
    }
    assert_eq!(render("plan.frob", &payload("nerd").to_string()), None);
    assert_eq!(render("plan.count", "not json"), None);
}
