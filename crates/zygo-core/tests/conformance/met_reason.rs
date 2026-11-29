//! CC-17 (K§6.2.6): the reason of a `met` grade reaches both generated files. The `#[test]` functions that call
//! these are at the crate root of `conformance.rs`, so their names stay `render_*`.

use super::*;

const REASON: &str = "a|b (x)";
const SUFFIX: &str = r" (reason: a\|b \(x\))";

/// `render_input()` with alpha A-3.1 (`met`, evidence `tokio_plain`) given the reason `REASON`.
fn with_met_reason() -> RenderIn {
    let mut x = render_input();
    entry(&mut x.1[0], "A-3.1").reason = Some(REASON.into());
    x
}

pub fn markdown_kept() {
    let md = md_of(&with_met_reason());
    let line = format!("- A\\-3\\.1 met: `test:crates/demo/tests/ev.rs::tokio_plain`{SUFFIX}");
    assert!(md.lines().any(|l| l == line), "no line `{line}` in:\n{md}");
    assert!(md.lines().any(|l| l == "- A\\-1\\.1 met: `test:crates/demo/tests/ev.rs::plain`"));
    assert_eq!(md.matches(" (reason: ").count(), 1);
    assert_eq!(md.replace(SUFFIX, ""), text("expected-conformance.md").replace("\r\n", "\n"));
}

const BETA_1: &str = "- A\\-1\\.1 met: `fixture:fixtures/beta/capture.json`";
const BETA_2: &str = "- A\\-1\\.2 met: `premise:docs/live-checks.md#L1`";

/// `render_input()` with the reasons `r1` on beta A-1.1 and `r2` on beta A-1.2 (both `met`, one capability).
fn beta_reasons(r1: Option<&str>, r2: Option<&str>) -> String {
    let mut x = render_input();
    entry(&mut x.1[1], "A-1.1").reason = r1.map(String::from);
    entry(&mut x.1[1], "A-1.2").reason = r2.map(String::from);
    md_of(&x)
}

/// Review round 1 F1: in a capability with two `met` criteria, each reason is on the line of its own criterion.
#[test]
fn render_markdown_met_reason_on_its_own_line() {
    let md = beta_reasons(None, Some("only two"));
    assert!(md.lines().any(|l| l == BETA_1), "A-1.1 line changed in:\n{md}");
    assert!(md.lines().any(|l| l == format!("{BETA_2} (reason: only two)")), "no A-1.2 reason in:\n{md}");
    assert_eq!(md.matches(" (reason: ").count(), 1);
    let md = beta_reasons(Some("first"), Some("second"));
    assert!(md.lines().any(|l| l == format!("{BETA_1} (reason: first)")), "no A-1.1 reason in:\n{md}");
    assert!(md.lines().any(|l| l == format!("{BETA_2} (reason: second)")), "no A-1.2 reason in:\n{md}");
    assert_eq!(md.matches(" (reason: ").count(), 2);
}

/// Review round 1 F2 (author's call): a blank reason (`model::blank`) is no reason. No suffix, no `met_reasons`.
#[test]
fn render_met_reason_blank_is_no_reason() {
    let mut x = render_input();
    entry(&mut x.1[0], "A-3.1").reason = Some("  ".into());
    assert!(derive::met_reasons(&x.0, &x.1[0], "A-3").is_empty());
    assert_eq!(md_of(&x), text("expected-conformance.md").replace("\r\n", "\n"));
    assert_eq!(jv(&json_of(&x)), jv(&text("expected-conformance.json")));
    entry(&mut x.1[0], "A-3.1").reason = Some(String::new());
    assert!(derive::met_reasons(&x.0, &x.1[0], "A-3").is_empty());
    assert!(!json_of(&x).contains("\"met_reasons\""));
}

pub fn json_kept() {
    let json = json_of(&with_met_reason());
    let v = jv(&json);
    let alpha = &v["clients"][0]["matrix"];
    assert_eq!(alpha["A-3"]["met_reasons"], serde_json::json!([{"criterion": "A-3.1", "reason": REASON}]));
    assert!(alpha["A-1"].get("met_reasons").is_none());
    assert_eq!(json.matches("\"met_reasons\"").count(), 1);
    let mut want = keys(&json_of(&render_input()));
    let a3 = want.iter().position(|k| k == "A-3").unwrap();
    let na = a3 + want[a3..].iter().position(|k| k == "na").unwrap();
    want.splice(na + 1..na + 1, ["met_reasons", "criterion", "reason"].map(String::from));
    assert_eq!(keys(&json), want);
    let mut v = v;
    v["clients"][0]["matrix"]["A-3"].as_object_mut().unwrap().remove("met_reasons");
    assert_eq!(v, jv(&text("expected-conformance.json")));
    let mut x = render_input();
    entry(&mut x.1[1], "A-1.1").reason = Some("r1".into());
    entry(&mut x.1[1], "A-1.2").reason = Some("r2".into());
    x.1[1].grade.reverse();
    let v = jv(&json_of(&x));
    let want = serde_json::json!([{"criterion": "A-1.1", "reason": "r1"}, {"criterion": "A-1.2", "reason": "r2"}]);
    assert_eq!(v["clients"][1]["matrix"]["A-1"]["met_reasons"], want);
}
