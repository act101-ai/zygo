//! K§6.2.7 (CC-11): the loadout check of the release gate. A pane whose client is below the conformance bar is a
//! `zygo config check` error with the gate's text; a supported pane is not.
use zygo_config::check::{preview_gate, release_violations};
use zygo_config::{check, Config, Severity, Violation};
use zygo_core::{Agent, ClientSpec};

fn loadout(kind: &str) -> Config {
    toml::from_str(&format!("[loadout.mine]\n[[loadout.mine.window]]\n[[loadout.mine.window.pane]]\nkind = \"{kind}\"\n")).unwrap()
}

fn below_bar(a: Agent) -> ClientSpec {
    ClientSpec { supported: false, ..a.spec().clone() }
}

#[test] // K§6.2.7: the text, with the display name of each shipped client
fn the_gate_text_is_the_k_6_2_7_text() {
    let text = |id: &str| preview_gate(&below_bar(id.parse().unwrap()), None).unwrap_err();
    assert_eq!(text("claude-code"), "zygo: Claude Code is below the conformance bar; see docs/conformance.md");
    assert_eq!(text("opencode"), "zygo: OpenCode is below the conformance bar; see docs/conformance.md");
}

#[test] // K§6.2.7, K§11 item 31: an error unless ZYGO_PREVIEW_CLIENT is the pane's own client id
fn an_unsupported_pane_is_a_check_error_with_the_gate_text() {
    let mut checked = 0;
    for a in Agent::ALL {
        let copy = below_bar(a);
        let specs: Vec<&ClientSpec> = Agent::ALL.iter().map(|b| if *b == a { &copy } else { b.spec() }).collect();
        let cfg = loadout(a.spec().id);
        let message = format!("zygo: {} is below the conformance bar; see docs/conformance.md", a.spec().name);
        let want = vec![Violation { severity: Severity::Error, path: "loadout.mine.window[0].pane[0].kind".into(), message }];
        assert_eq!(release_violations(&cfg, None, &specs), want, "{a}");
        assert_eq!(release_violations(&cfg, Some(""), &specs), want, "{a}, empty value");
        for b in Agent::ALL.into_iter().filter(|b| *b != a) {
            assert_eq!(release_violations(&cfg, Some(b.spec().id), &specs), want, "{a}, the id of {b}");
        }
        assert_eq!(release_violations(&cfg, Some(a.spec().id), &specs), vec![], "{a}, its own id");
        checked += 1;
    }
    assert_eq!(checked, Agent::COUNT);
    assert!(checked > 0);
}

#[test] // K§6.2.7: the shipped (supported) clients and a shell pane are no error; unsupported clients get the gate error
fn a_supported_pane_is_not_a_check_error() {
    let specs: Vec<&ClientSpec> = Agent::ALL.iter().map(|a| a.spec()).collect();
    let supported: Vec<&str> = Agent::ALL.iter().filter(|a| a.spec().supported).map(|a| a.spec().id).chain(["shell"]).collect();
    let unsupported: Vec<&ClientSpec> = Agent::ALL.iter().map(|a| a.spec()).filter(|s| !s.supported).collect();
    assert_eq!(supported.len() + unsupported.len(), Agent::COUNT + 1);
    for kind in supported {
        let cfg = loadout(kind);
        assert_eq!(release_violations(&cfg, None, &specs), vec![], "{kind}");
        assert!(check(&cfg).iter().all(|v| !v.path.ends_with(".kind")), "{kind}");
    }
    for spec in unsupported {
        let cfg = loadout(spec.id);
        let want = vec![Violation {
            severity: Severity::Error,
            path: "loadout.mine.window[0].pane[0].kind".into(),
            message: format!("zygo: {} is below the conformance bar; see docs/conformance.md", spec.name),
        }];
        assert_eq!(release_violations(&cfg, None, &specs), want, "{}", spec.id);
        assert!(check(&cfg).iter().all(|v| !v.path.ends_with(".kind")), "{}", spec.id);
    }
}

#[test] // A§5.8, D5: a loadout pane key `passthrough` is a `config check` error that names the pin form
fn a_pane_key_passthrough_is_a_check_error_with_the_pin_form() {
    use zygo_config::check::PASSTHROUGH_REMOVED;
    let pane = |kind: &str, line: &str| -> Config {
        toml::from_str(&format!("[loadout.mine]\n[[loadout.mine.window]]\n[[loadout.mine.window.pane]]\nkind = \"{kind}\"\n{line}\n")).unwrap()
    };
    let want =
        vec![Violation { severity: Severity::Error, path: "loadout.mine.window[0].pane[0].passthrough".into(), message: PASSTHROUGH_REMOVED.into() }];
    for (kind, line) in [("claude-code", "passthrough = true"), ("claude-code", "passthrough = false"), ("opencode", "passthrough = true")] {
        let found: Vec<Violation> = check(&pane(kind, line)).into_iter().filter(|v| v.path.contains("pane[0]")).collect();
        assert_eq!(found, want, "{kind} {line}");
    }
    assert!(PASSTHROUGH_REMOVED.contains("pin roles to the claude provider") && PASSTHROUGH_REMOVED.contains("<model>@claude"));
    // Without the key: no such error, and the key is never written back.
    let plain = loadout("claude-code");
    assert!(check(&plain).iter().all(|v| !v.path.ends_with(".passthrough")));
    let shown = toml::to_string(&pane("claude-code", "passthrough = true")).unwrap();
    assert!(!shown.contains("passthrough"), "{shown}");
}
