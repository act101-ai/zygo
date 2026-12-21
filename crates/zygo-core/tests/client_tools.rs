use zygo_core::module::tools::SERVER;
use zygo_core::module::{declared, Contribution};
use zygo_core::{Agent, ClientSpec};

fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}

#[test]
fn client_specs_hold_the_concern_5_values() {
    let c = spec("claude-code");
    assert!(c.lists_compact_tool);
    assert_eq!((c.mcp_server)("mcp__zygo__compact", "compact"), Some("zygo"));
    assert_eq!((c.mcp_server)("mcp__plugin_x_zygo__compact", "compact"), Some("plugin_x_zygo"));
    assert_eq!((c.mcp_server)("mcp__act-lite__symbols_batch", "symbols_batch"), Some("act-lite"));
    assert_eq!((c.mcp_server)("mcp__act-lite__symbols_batch", "batch"), None);
    assert_eq!((c.mcp_server)("mcp____compact", "compact"), Some(""));
    for n in ["mcp__zygo__compactx", "zygo__compact", "compact", "zygo_compact", "mcp_zygo_compact"] {
        assert_eq!((c.mcp_server)(n, "compact"), None, "{n}");
    }
    let o = spec("opencode");
    assert!(!o.lists_compact_tool);
    assert_eq!((o.mcp_server)("zygo_probe_tool", "probe_tool"), Some("zygo"));
    assert_eq!((o.mcp_server)("user-mcp_probe_tool", "probe_tool"), Some("user-mcp"));
    assert_eq!((o.mcp_server)("act101-act-lite_symbols_batch", "symbols_batch"), Some("act101-act-lite"));
    assert_eq!((o.mcp_server)("mcp__zygo__compact", "compact"), Some("mcp__zygo_"));
    for n in ["zygocompact", "compact", "zygo_compactx"] {
        assert_eq!((o.mcp_server)(n, "compact"), None, "{n}");
    }
}

#[test]
fn mcp_tool_round_trips_each_declared_tool() {
    let names = declared(Contribution::Tool);
    assert!(!names.is_empty(), "the registry declares no tool");
    assert_eq!(SERVER, "zygo");
    for a in Agent::ALL {
        let s = a.spec();
        if s.id == "agy" {
            for t in &names {
                assert_eq!((s.mcp_tool)(SERVER, t), "", "{a:?} {t}");
                assert_eq!((s.mcp_server)(t, t), None, "{a:?} {t}");
            }
            continue;
        }
        for t in &names {
            assert_eq!((s.mcp_server)(&(s.mcp_tool)(SERVER, t), t), Some(SERVER), "{a:?} {t}");
        }
    }
}

#[test]
fn mcp_tool_gives_the_client_form() {
    assert_eq!(SERVER, "zygo");
    let c = spec("claude-code");
    assert_eq!((c.mcp_tool)("zygo", "work_begin"), "mcp__zygo__work_begin");
    assert_eq!((c.mcp_tool)("act-lite", "symbols_batch"), "mcp__act-lite__symbols_batch");
    let o = spec("opencode");
    assert_eq!((o.mcp_tool)("zygo", "work_begin"), "zygo_work_begin");
    assert_eq!((o.mcp_tool)("act-lite", "symbols_batch"), "act-lite_symbols_batch");
}

/// SL§6.9: OpenCode names the tool `plan_status` `zygo_plan_status`; its server is `zygo`.
#[test]
fn oc2_planstatus_opencode_tool_name_is_zygo_plan_status() {
    let o = spec("opencode");
    assert_eq!((o.mcp_tool)(SERVER, zygo_core::module::tools::PLAN_STATUS), "zygo_plan_status");
    assert_eq!((o.mcp_server)("zygo_plan_status", zygo_core::module::tools::PLAN_STATUS), Some(SERVER));
}

/// SL§3, SL§6.9: OpenCode has no status surface (the verb `zygo statusline` in an OpenCode session is SL-7's).
#[test]
fn oc2_planstatus_opencode_has_no_status_line() {
    assert!(!spec("opencode").status_line);
}
