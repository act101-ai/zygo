#![allow(dead_code)] // each test binary uses a part of this module

use std::collections::BTreeSet;
use std::path::Path;

use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
use zygo_core::Agent;

/// A launch kind of the Claude Code hook wiring and its stored settings file (HC§6.10).
pub struct Launch {
    pub kind: &'static str,
    pub file: &'static str,
}

pub const KINDS: [Launch; 4] = [
    Launch { kind: "lead", file: "settings.json" },
    Launch { kind: "member", file: "settings-member.json" },
    Launch { kind: "units-off", file: "settings-units-off.json" },
    Launch { kind: "not-lead", file: "settings-not-lead.json" },
];

/// The view of the launch of `kind`; `effective_role` is also the `LaunchCtx.effective_role` of that launch.
/// The caller must use a `SessionConfig` whose `main_role` is `lead`: the `execute-run` gate of the launch compares the
/// effective role with the main role of the config, not with `main_role` of this view.
pub fn view(kind: &str) -> SessionView {
    let mut v = SessionView {
        session: "s-n32".into(),
        agent: "claude-code".parse::<Agent>().unwrap(),
        main_role: "lead".into(),
        effective_role: Some("lead".into()),
        role_prompt: None,
        user_prompt: None,
        profile: None,
        profile_prompt: None,
        work_item: None,
        legend: vec![],
        disabled_roles: vec![],
        work_units: true,
        results: true,
        compact_tool: true,
        navigation: false,
        trim_threshold_bytes: 0,
        head_lines: 0,
        tail_lines: 0,
        ..Default::default()
    };
    match kind {
        "lead" => {}
        "member" => {
            v.workspace = Some(ViewWorkspace {
                member: Member { ws_id: "0123456789abcdef".into(), pane: "p1".into(), ..Default::default() },
                resume_note: None,
                ..Default::default()
            });
        }
        "units-off" => v.work_units = false,
        "not-lead" => v.effective_role = None,
        _ => panic!("unknown launch kind {kind}"),
    }
    v
}

/// The hook names of the `<ZYGO> hook <name>` commands of the stored file `file` of `tests/fixtures/claude_code`.
/// The set also holds `token` (from `apiKeyHelper`) and `statusline` (from `statusLine`), which are commands of the
/// settings and not hook declarations. A name is the first word after `hook`: `session-start --event member` gives
/// `session-start`.
pub fn hook_names(file: &str) -> BTreeSet<String> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude_code").join(file);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    text.split("<ZYGO> hook ").skip(1).map(|part| part.split([' ', '"']).next().unwrap().to_string()).collect()
}
