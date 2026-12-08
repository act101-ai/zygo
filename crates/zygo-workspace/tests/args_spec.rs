use zygo_core::Agent;
use zygo_workspace::args::{session_args_at, subcommand};

fn agent(id: &str) -> Agent {
    id.parse().unwrap()
}
fn s(a: &[&str]) -> Vec<String> {
    a.iter().map(|t| t.to_string()).collect()
}

#[test]
fn session_args_at_reads_the_descriptor() {
    let o = agent("opencode");
    assert_eq!(session_args_at(o, &s(&["--print-logs", "run", "hi"])), 2);
    assert_eq!(session_args_at(o, &s(&["attach", "u"])), 0);
    assert_eq!(session_args_at(o, &s(&["--log-level", "run", "run"])), 3);
    assert_eq!(session_args_at(o, &s(&["--", "run"])), 0);
    assert_eq!(session_args_at(o, &s(&[])), 0);
    let c = agent("claude-code");
    assert_eq!(session_args_at(c, &s(&["run"])), 0);
    assert_eq!(session_args_at(c, &s(&["--model", "m"])), 0);
}

#[test] // V§6.3.4: `session_args_after` holds `run` and `mini`
fn oc2_cli_session_args_at_follows_run_and_mini() {
    let o = agent("opencode");
    assert_eq!(session_args_at(o, &s(&["mini"])), 1);
    assert_eq!(session_args_at(o, &s(&["--standalone", "mini"])), 2);
    assert_eq!(session_args_at(o, &s(&["-c", "run", "x"])), 2);
}

#[test]
fn subcommand_reads_the_descriptor() {
    assert_eq!(subcommand(agent("opencode"), &s(&["--log-level", "debug", "run", "hi"])), Some((2, "run")));
    // `-m` is no root flag: `x` is the directory (oc-parse P8, `--model X pair`)
    assert_eq!(subcommand(agent("opencode"), &s(&["-m", "x", "run", "hi"])), None);
    assert_eq!(subcommand(agent("opencode"), &s(&["--print-logs", "true"])), None);
    assert_eq!(subcommand(agent("claude-code"), &s(&["mcp", "list"])), None);
}

#[test] // OC-12 (oc-parse P7): `run` or `mini` after an unknown or non-root flag is the subcommand
fn oc12_session_args_follow_run_after_an_unknown_flag() {
    let o = agent("opencode");
    assert_eq!(session_args_at(o, &s(&["--pure", "run", "hi"])), 2);
    assert_eq!(session_args_at(o, &s(&["-m", "mini"])), 2);
    assert_eq!(session_args_at(o, &s(&["--session", "run"])), 0);
    assert_eq!(subcommand(o, &s(&["--format", "service"])), Some((1, "service")));
}
