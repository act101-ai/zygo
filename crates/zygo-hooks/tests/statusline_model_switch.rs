//! H§6.1 AU10 (CC-21): in passthrough the HUD follows the stdin `model.id` when it differs
//! from the status `model`, with the window of its catalog row. Tested at the parsed-input
//! plus render seam (`follow_stdin_model`, then `render`), with no clock.

use std::cell::Cell;

use serde_json::{json, Map, Value};
use zygo_config::{Catalog, Dialect, Facts, ModelRow, Provider};
use zygo_core::statusline::Settings;
use zygo_hooks::statusline::data::follow_stdin_model;
use zygo_hooks::statusline::render::{ColorMode, HudData, IconSet, RenderEnv};
use zygo_proxy::client::{LaunchMode, SessionStatus, WindowArg};
use zygo_proxy::session::MODEL_NAME_MAX;

/// SL-3: the render with the default settings, the form that the tests of SL-2 call.
fn render(d: &HudData, env: &RenderEnv) -> String {
    zygo_hooks::statusline::render::render(d, env, &Settings::default())
}

const CPU: &str = "\u{f4bc}";
const CTX: &str = "\u{f035b}";
const A: Option<Dialect> = Some(Dialect::Anthropic);

fn model_row(id: &str, upstream: &str, dialect: Dialect, window: u64) -> ModelRow {
    ModelRow {
        id: id.into(),
        facts: Some(Facts { context_window: window, ..Default::default() }),
        provider: vec![Provider { dialects: vec![dialect], upstream_model: upstream.into(), ..Default::default() }],
        ..Default::default()
    }
}

fn catalog() -> Option<Catalog> {
    Some(Catalog(vec![
        model_row("claude-t-big", "claude-t-big", Dialect::Anthropic, 1_000_000),
        model_row("claude-t-small", "claude-t-small", Dialect::Anthropic, 200_000),
        model_row("t-alias", "claude-t-alias-up", Dialect::Anthropic, 400_000),
        model_row("t-chat", "claude-t-chat", Dialect::Openai, 300_000),
    ]))
}

fn no_catalog() -> Option<Catalog> {
    panic!("the catalog is read only for a switch")
}

fn served(model: Option<&str>, passthrough: Option<bool>) -> SessionStatus {
    SessionStatus {
        session: "S1".into(),
        model: model.map(str::to_string),
        used_context: Some(150_000),
        context_window: Some(1_000_000),
        effective_window: Some(600_000),
        threshold: Some(600_000),
        mode: passthrough.map(|p| if p { LaunchMode::Login } else { LaunchMode::Key }),
        team_session: Some(false),
        ..Default::default()
    }
}

fn stdin(v: Value) -> Map<String, Value> {
    v.as_object().expect("an object").clone()
}

fn hud(s: &SessionStatus) -> String {
    let d = HudData { status: Some(s.clone()), ..Default::default() };
    render(&d, &RenderEnv { icons: IconSet::Nerd, color: ColorMode::Off, width: 200, force_panic: false })
}

#[test]
fn switch_in_passthrough_shows_the_stdin_model_and_its_catalog_window() {
    let before = served(Some("claude-t-big"), Some(true));
    // 25 % of the window: 1 of 5 cells.
    assert!(hud(&before).contains(" ▰▱▱▱▱"), "{}", hud(&before));
    let s = follow_stdin_model(before, &stdin(json!({ "model": { "id": "claude-t-small", "display_name": "T small" } })), A, catalog);
    assert_eq!(s.model.as_deref(), Some("claude-t-small"));
    assert_eq!((s.context_window, s.threshold, s.effective_window, s.used_context), (Some(200_000), None, None, Some(150_000)));
    let c = hud(&s);
    assert!(
        c.contains(&format!("{CPU} t-small"))
            && c.contains(&format!("{CTX} 150k/200k"))
            && !c.contains("t-big")
            && !c.contains("T small")
            && !c.contains("600k"),
        "{c}"
    );
    // 75 % of the window: 4 of 5 cells.
    assert!(hud(&s).contains(&format!("{CTX} 150k/200k ▰▰▰▰▱")), "{}", hud(&s));
}

#[test]
fn stdin_id_with_1m_suffix_is_matched_without_it() {
    let s = follow_stdin_model(served(Some("claude-t-big"), Some(true)), &stdin(json!({ "model": { "id": "claude-t-small[1m]" } })), A, catalog);
    assert_eq!((s.model.as_deref(), s.context_window), (Some("claude-t-small"), Some(200_000)));
    assert!(!hud(&s).contains("[1m]"));
}

#[test]
fn same_model_in_passthrough_is_unchanged() {
    for status_model in ["t-big", "claude-t-big"] {
        for id in ["claude-t-big", "claude-t-big[1m]"] {
            let before = served(Some(status_model), Some(true));
            assert_eq!(follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": id } })), A, no_catalog), before);
        }
    }
}

#[test]
fn no_stdin_model_keeps_the_status_model() {
    let before = served(Some("claude-t-big"), Some(true));
    for v in [
        json!({}),
        json!({ "model": "claude-t-small" }),
        json!({ "model": { "id": "" } }),
        json!({ "model": { "id": 3 } }),
        json!({ "model": { "display_name": "T small" } }),
        json!({ "model": { "id": "[1m]" } }),
    ] {
        assert_eq!(follow_stdin_model(before.clone(), &stdin(v.clone()), A, no_catalog), before, "{v}");
    }
}

#[test]
fn stdin_id_not_in_the_catalog_keeps_the_status() {
    // A name that is neither a row id nor a row's upstream model: the status stays as the proxy reported it.
    let before = served(Some("claude-t-big"), Some(true));
    let s = follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": "claude-t-new" } })), A, catalog);
    assert_eq!(s, before);
    let c = hud(&s);
    assert!(c.contains(&format!("{CPU} t-big")) && c.contains(&format!("{CTX} 150k/1m")) && !c.contains("t-new"), "{c}");
}

#[test]
fn outside_passthrough_the_served_model_stays() {
    let m = stdin(json!({ "model": { "id": "code" } }));
    for (passthrough, dialect) in [(Some(false), A), (None, A), (Some(true), None)] {
        let before = served(Some("claude-t-big"), passthrough);
        assert_eq!(follow_stdin_model(before.clone(), &m, dialect, no_catalog), before);
    }
    let c = hud(&follow_stdin_model(served(Some("claude-t-big"), Some(false)), &m, A, no_catalog));
    assert!(c.contains(&format!("{CPU} t-big")) && !c.contains("code"), "{c}");
}

#[test]
fn passthrough_before_the_first_request_shows_the_stdin_model() {
    let before =
        SessionStatus { model: None, used_context: None, context_window: None, effective_window: None, threshold: None, ..served(None, Some(true)) };
    assert!(!hud(&before).contains(CPU));
    let s = follow_stdin_model(before, &stdin(json!({ "model": { "id": "claude-t-small" } })), A, catalog);
    assert_eq!((s.model.as_deref(), s.context_window), (Some("claude-t-small"), Some(200_000)));
    assert!(hud(&s).contains(&format!("{CTX} -/200k")));
}

#[test]
fn override_off_still_shows_after_a_switch() {
    let before = SessionStatus { compact: Some(WindowArg::Off), threshold: None, effective_window: None, ..served(Some("claude-t-big"), Some(true)) };
    let s = follow_stdin_model(before, &stdin(json!({ "model": { "id": "claude-t-small" } })), A, catalog);
    assert_eq!((s.compact, s.threshold, s.context_window), (Some(WindowArg::Off), None, Some(200_000)));
    assert!(hud(&s).contains("150k/200k ▰▰▰▰▱ off"), "{}", hud(&s));
}

#[test]
fn catalog_row_is_matched_by_upstream_model_on_the_dialect() {
    let up = stdin(json!({ "model": { "id": "claude-t-alias-up" } }));
    // Steady state: the proxy reports the alias row id `t-alias` for the upstream name `claude-t-alias-up`. Only the
    // catalog says so: the cost is exactly one load per run (AU10).
    let steady = served(Some("t-alias"), Some(true));
    let loads = Cell::new(0);
    let s = follow_stdin_model(steady.clone(), &up, A, || {
        loads.set(loads.get() + 1);
        catalog()
    });
    assert_eq!((&s, loads.get()), (&steady, 1));
    assert!(hud(&s).contains(" 600k"));
    // A switch to an alias row shows the row id, as the proxy reports it, with the row's window.
    let s = follow_stdin_model(served(Some("claude-t-big"), Some(true)), &up, A, catalog);
    assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("t-alias"), Some(400_000), None));
    let c = hud(&s);
    assert!(c.contains(&format!("{CPU} t-alias")) && c.contains(&format!("{CTX} 150k/400k")) && !c.contains("alias-up"), "{c}");
    // The row is matched only on the client's dialect: on another dialect the name is unknown and the status stays.
    let chat = stdin(json!({ "model": { "id": "claude-t-chat" } }));
    let s = follow_stdin_model(served(Some("claude-t-big"), Some(true)), &chat, A, catalog);
    assert_eq!((s.model.as_deref(), s.context_window), (Some("claude-t-big"), Some(1_000_000)));
    let s = follow_stdin_model(served(Some("claude-t-big"), Some(true)), &chat, Some(Dialect::Openai), catalog);
    assert_eq!((s.model.as_deref(), s.context_window), (Some("t-chat"), Some(300_000)));
}

#[test]
fn id_longer_than_the_served_cut_matches_the_cut_name() {
    for tail in ["x".repeat(200), "é".repeat(100)] {
        let id = format!("claude-{tail}");
        // The proxy stores the name cut to `MODEL_NAME_MAX` bytes on a character boundary; the cache drops `claude-`.
        let cut = &id[..id.floor_char_boundary(MODEL_NAME_MAX)];
        let before = served(Some(&cut["claude-".len()..]), Some(true));
        for v in [id.clone(), format!("{id}[1m]")] {
            // A name longer than the cut always takes the catalog path (one load): the cut cannot tell two such
            // names apart. With no row, the served name is the cut name, so the status is unchanged.
            let loads = Cell::new(0);
            let s = follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": v } })), A, || {
                loads.set(loads.get() + 1);
                catalog()
            });
            assert_eq!((&s, loads.get()), (&before, 1));
        }
    }
}

/// The loads of one `follow_stdin_model` call with the stdin `id` and the status `model` `shown`.
fn loads_for(id: &str, shown: &str) -> u32 {
    let loads = Cell::new(0);
    let before = served(Some(shown), Some(true));
    let s = follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": id } })), A, || {
        loads.set(loads.get() + 1);
        catalog()
    });
    assert_eq!(s, before, "{id}");
    loads.get()
}

#[test]
fn name_of_exactly_the_cut_length_takes_the_fast_path() {
    // 128 bytes, equal to the status `model` (which the cache holds without `claude-`): no catalog read.
    let id = format!("claude-{}", "x".repeat(MODEL_NAME_MAX - "claude-".len()));
    assert_eq!(id.len(), MODEL_NAME_MAX);
    assert_eq!(loads_for(&id, &id["claude-".len()..]), 0);
}

#[test]
fn name_one_byte_longer_than_the_cut_takes_the_catalog_path() {
    // 129 bytes whose first 128 match the status `model`: one catalog read.
    let id = format!("claude-{}", "x".repeat(MODEL_NAME_MAX + 1 - "claude-".len()));
    assert_eq!(id.len(), MODEL_NAME_MAX + 1);
    assert_eq!(loads_for(&id, &id["claude-".len()..MODEL_NAME_MAX]), 1);
}

#[test]
fn base_of_exactly_the_cut_length_with_1m_takes_the_fast_path() {
    // The fast-path length check is on the base name, after `[1m]` is removed: 128 bytes plus `[1m]` (132 bytes in
    // the stdin id), equal to the status `model`, reads no catalog.
    let base = format!("claude-{}", "x".repeat(MODEL_NAME_MAX - "claude-".len()));
    assert_eq!(base.len(), MODEL_NAME_MAX);
    assert_eq!(loads_for(&format!("{base}[1m]"), &base["claude-".len()..]), 0);
}

#[test]
fn switch_to_an_id_with_control_and_bidi_characters_renders_none_of_them_raw() {
    // H-C6: the stdin `model.id` is text from outside zygo. After a passthrough switch the model segment shows it
    // escaped: no raw ESC, BEL or U+202E reaches the rendered row.
    let id = "claude-\x1b]0;pwn\x07\u{202e}evil";
    let cat = || Some(Catalog(vec![model_row(id, id, Dialect::Anthropic, 200_000)]));
    let s = follow_stdin_model(served(Some("claude-t-big"), Some(true)), &stdin(json!({ "model": { "id": id } })), A, cat);
    assert_eq!(s.model.as_deref(), Some(id));
    let row = hud(&s);
    assert!(row.contains(CPU) && !row.contains("t-big"), "{row:?}");
    for c in ['\x1b', '\x07', '\u{202e}'] {
        assert!(!row.contains(c), "{:?} in {row:?}", c);
    }
}

#[test]
fn long_ids_with_the_same_served_cut_take_the_catalog_path() {
    // Two ids longer than `MODEL_NAME_MAX` with the same first 128 bytes, served as different rows: `one` as the row
    // with its own id (stored cut), `two` as the alias row `t-long-two`. Their cut names are equal, so only the
    // catalog shows the switch from `one` to `two`.
    let stem = format!("claude-{}", "x".repeat(200));
    let (one, two) = (format!("{stem}-1"), format!("{stem}-2"));
    assert_eq!(one[..MODEL_NAME_MAX], two[..MODEL_NAME_MAX]);
    let cat = || Some(Catalog(vec![model_row(&one, &one, Dialect::Anthropic, 400_000), model_row("t-long-two", &two, Dialect::Anthropic, 300_000)]));
    // The status `model` as the cache holds it: the stored cut of `one` without `claude-`.
    let before = SessionStatus { context_window: Some(400_000), ..served(Some(&one[..MODEL_NAME_MAX]["claude-".len()..]), Some(true)) };
    let s = follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": two } })), A, cat);
    assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("t-long-two"), Some(300_000), None));
    assert!(hud(&s).contains(&format!("{CTX} 150k/300k")));
    // Known limit (AU10): when both long ids are row ids, the proxy stores the same cut name for both, so the hook
    // sees no switch; the old window stays until the next status fetch.
    let both = || Some(Catalog(vec![model_row(&one, &one, Dialect::Anthropic, 400_000), model_row(&two, &two, Dialect::Anthropic, 300_000)]));
    assert_eq!(follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": two } })), A, both), before);
}

#[test]
fn id_with_an_empty_display_name_keeps_the_status() {
    let before = served(Some("claude-t-big"), Some(true));
    for id in ["claude-", "claude-[1m]"] {
        assert_eq!(follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": id } })), A, no_catalog), before, "{id}");
    }
}

#[test]
fn catalog_not_in_by_the_deadline_keeps_the_status() {
    // The loader result `None`: the catalog load was not in by the deadline (AU10); the next run tries again.
    let before = served(Some("claude-t-big"), Some(true));
    let m = stdin(json!({ "model": { "id": "claude-t-small" } }));
    assert_eq!(follow_stdin_model(before.clone(), &m, A, || None), before);
}

// The proxy takes the windows from `catalog.get(resolved)` (`forward.rs`): the row whose `id` is the served name, also
// when no `upstream_model` on the client's dialect matches and the served name is the requested one (AU10).

#[test]
fn window_comes_from_the_id_row_when_its_upstream_name_differs() {
    // A: the row `claude-x` has another upstream name on the client's dialect.
    let a = Catalog(vec![model_row("claude-x", "claude-x-20261001", Dialect::Anthropic, 400_000)]);
    let s = follow_stdin_model(served(Some("claude-t-big"), Some(true)), &stdin(json!({ "model": { "id": "claude-x" } })), A, || Some(a));
    assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("claude-x"), Some(400_000), None));
    assert!(hud(&s).contains(&format!("{CTX} 150k/400k")));
}

#[test]
fn window_comes_from_the_id_row_when_it_is_on_another_dialect_only() {
    // A2: the row `claude-y` has a provider on another dialect only.
    let a2 = Catalog(vec![model_row("claude-y", "anthropic/claude-y", Dialect::Openai, 300_000)]);
    let s = follow_stdin_model(served(Some("claude-t-big"), Some(true)), &stdin(json!({ "model": { "id": "claude-y" } })), A, || Some(a2));
    assert_eq!((s.model.as_deref(), s.context_window, s.threshold), (Some("claude-y"), Some(300_000), None));
    assert!(hud(&s).contains(&format!("{CTX} 150k/300k")));
}

#[test]
fn crossover_catalog_is_a_known_limit() {
    // Row `claude-a` has the upstream `claude-a-up`; row `claude-b` has the upstream `claude-a`. The proxy serves the
    // stdin `claude-a` as the row `claude-b` (200k), but the cut stdin name already equals the status `model`, so the
    // fast path reads no catalog and the old model and window stay until the next status fetch (known limit, AU10).
    // This test pins that behavior: a change to the fast path fails it.
    let cross = Catalog(vec![
        model_row("claude-a", "claude-a-up", Dialect::Anthropic, 1_000_000),
        model_row("claude-b", "claude-a", Dialect::Anthropic, 200_000),
    ]);
    let before = served(Some("claude-a"), Some(true));
    let loads = Cell::new(0);
    let s = follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": "claude-a" } })), A, || {
        loads.set(loads.get() + 1);
        Some(cross)
    });
    assert_eq!((s.model.as_deref(), s.context_window, loads.get()), (Some("claude-a"), Some(1_000_000), 0));
    assert_eq!(s, before);
}

#[test]
fn login_mode_role_name_on_stdin_keeps_the_proxy_status() {
    // PA5: in login mode Claude Code sends role names (`lead`, `code`) as `model.id`. A name that is neither a row id
    // nor a row's upstream model on the dialect leaves the status as the proxy reported it.
    let before = served(Some("claude-t-big"), Some(true));
    for id in ["lead", "code", "lead[1m]", "claude-t-new"] {
        let s = follow_stdin_model(before.clone(), &stdin(json!({ "model": { "id": id } })), A, catalog);
        assert_eq!(
            (s.model.as_deref(), s.context_window, s.threshold, s.effective_window),
            (Some("claude-t-big"), Some(1_000_000), Some(600_000), Some(600_000)),
            "{id}"
        );
        assert_eq!(s, before, "{id}");
    }
}
