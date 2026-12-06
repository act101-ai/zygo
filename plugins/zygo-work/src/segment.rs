//! The nine line 2 segments of the status line (status line design SL§6.8): the render functions of
//! `crates/zygo-hooks/src/statusline/render.rs` (`plan_program` to `plan_age`), moved with the module `plan` (PH-24).
//! The frame keeps the line: it reads the plan and the report (the status payload has them), places the segments,
//! removes them for width, cuts the sentence of `plan.report` to the cells its fitter sets and keeps the coupled rule
//! of `plan.age` (it goes with `plan.report`).
//!
//! A segment call gets the status payload of the frame (`zygo_hooks::statusline::plugins::StatusPayload`, as JSON
//! text) and gives the runs of the segment as a JSON array of `[style, text]` pairs, as `zygo-hud` gives them: a style
//! is a color slot of the segment's declaration, or `=dim` for the empty cells of the bar (the fixed style of SL§6.4).

use serde_json::{json, Value};

use crate::text::{esc, truncate};
use crate::verb::{age, old, Plan, Report};

/// The names of the segments, in the order of the SL§6.8 table.
pub const SEGMENTS: [&str; 9] =
    ["plan.program", "plan.bar", "plan.count", "plan.running", "plan.blocked", "plan.round", "plan.ready", "plan.report", "plan.age"];

/// The cells of the plan bar, the most cells of the program and the ids shown of each list (SL§6.8).
const PLAN_BAR_CELLS: u64 = 5;
const PROGRAM_CELLS: usize = 24;
const IDS_SHOWN: usize = 3;

/// The running, blocked and ready ids: the same glyphs in both icon sets (HUD OP15).
const RUNNING: &str = "▶";
const BLOCKED: &str = "✖";
const READY: &str = "▷";

/// The glyphs of an icon set that the segments use (H§6.5): the work graph, a filled and an empty bar cell.
struct Glyphs {
    graph: &'static str,
    filled: &'static str,
    empty: &'static str,
}

const NERD: Glyphs = Glyphs { graph: "◆", filled: "▰", empty: "▱" };
const PLAIN: Glyphs = Glyphs { graph: "♦", filled: "■", empty: "□" };

/// An icon and the space after it are in the run of their text (H§6.4 step 2); a set with no icon has the text alone.
fn iconed(icon: &str, text: &str) -> String {
    if icon.is_empty() {
        text.to_string()
    } else {
        format!("{icon} {text}")
    }
}

/// The runs of the segment `name` for the status payload `status` (JSON text): none for a name of no segment, for a
/// payload that does not parse, and for a segment with no data.
pub fn render(name: &str, status: &str) -> Option<String> {
    let v: Value = serde_json::from_str(status).ok()?;
    let plan: Option<Plan> = v.get("plan").filter(|p| !p.is_null()).and_then(|p| serde_json::from_value(p.clone()).ok());
    let report: Option<Report> = v.get("report").filter(|r| !r.is_null()).and_then(|r| serde_json::from_value(r.clone()).ok());
    let now = v.get("now").and_then(Value::as_u64).unwrap_or(0);
    let g = if v.get("icons").and_then(Value::as_str) == Some("plain") { &PLAIN } else { &NERD };
    let runs = runs(name, plan.as_ref(), report.as_ref(), now, g)?;
    Some(Value::Array(runs.into_iter().map(|(s, t)| json!([s, t])).collect()).to_string())
}

fn runs(name: &str, plan: Option<&Plan>, report: Option<&Report>, now: u64, g: &Glyphs) -> Option<Vec<(String, String)>> {
    let one = |slot: &str, text: String| Some(vec![(slot.to_string(), text)]);
    let counted = || plan.filter(|p| p.total >= 1);
    match name {
        // `◆ <program>`: the program escaped, then cut to 24 cells (SL§6.7 "Read").
        "plan.program" => one(name, iconed(g.graph, &truncate(&esc(&plan?.program), PROGRAM_CELLS))),
        // floor(5 × done ÷ total) filled cells in the slot `plan.bar`; the empty cells have the fixed style `dim`.
        "plan.bar" => {
            let p = counted()?;
            let filled = (PLAN_BAR_CELLS * u64::from(p.done) / u64::from(p.total)).min(PLAN_BAR_CELLS) as usize;
            let cells = PLAN_BAR_CELLS as usize;
            let mut runs = Vec::new();
            if filled > 0 {
                runs.push((name.to_string(), g.filled.repeat(filled)));
            }
            if filled < cells {
                runs.push(("=dim".to_string(), g.empty.repeat(cells - filled)));
            }
            Some(runs)
        }
        "plan.count" => counted().and_then(|p| one(name, format!("{}/{}", p.done, p.total))),
        "plan.running" => ids(name, RUNNING, &plan?.running),
        "plan.blocked" => ids(name, BLOCKED, &plan?.blocked),
        "plan.ready" => ids(name, READY, &plan?.ready),
        // `r<n>`, the round of the report.
        "plan.round" => one(name, format!("r{}", report?.round?)),
        // The sentence of the report, escaped; the frame cuts it to the cells its fitter sets.
        "plan.report" => one(name, esc(&report?.text)),
        // The age of the report from `now` (SL§6.7 "Age"); above 30 minutes the slot `plan.age.old`.
        "plan.age" => {
            let r = report?;
            one(if old(r.at, now) { "plan.age.old" } else { "plan.age" }, age(r.at, now))
        }
        _ => None,
    }
}

/// The icon, the first 3 ids, each escaped, then `+<n>` for the rest; nothing for an empty list.
fn ids(slot: &str, icon: &str, list: &[String]) -> Option<Vec<(String, String)>> {
    if list.is_empty() {
        return None;
    }
    let mut text = list.iter().take(IDS_SHOWN).map(|id| esc(id)).collect::<Vec<_>>().join(" ");
    if list.len() > IDS_SHOWN {
        text.push_str(&format!(" +{}", list.len() - IDS_SHOWN));
    }
    Some(vec![(slot.to_string(), iconed(icon, &text))])
}
