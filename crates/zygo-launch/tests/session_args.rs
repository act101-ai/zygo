//! K-D3 for concern 7: the session arguments go where the parent put them. Each expected value is the output of
//! `resume_argv` at the CC-7 parent (the code of `4c189602`).
use std::path::PathBuf;

use zygo_launch::client::claude_code::ClaudeCode;
use zygo_launch::client::opencode::OpenCode;
use zygo_launch::launcher::resume_argv;

fn s(a: &[&str]) -> Vec<String> {
    a.iter().map(|t| t.to_string()).collect()
}

#[test]
fn claude_code_session_args_go_first() {
    let cc = ClaudeCode::for_zygo(PathBuf::new());
    assert_eq!(resume_argv(&cc, &s(&["--model", "m"]), "abc"), (s(&["--resume=abc", "--model", "m"]), 0..1));
    assert_eq!(resume_argv(&cc, &s(&["mcp", "list"]), "abc"), (s(&["--resume=abc", "mcp", "list"]), 0..1));
    assert_eq!(resume_argv(&cc, &[], "abc"), (s(&["--resume=abc"]), 0..1));
}

#[test]
fn opencode_session_args_go_after_run_else_first() {
    let oc = OpenCode::new(PathBuf::new());
    let cases: &[(&[&str], &[&str], std::ops::Range<usize>)] = &[
        (&["--print-logs", "run", "hi"], &["--print-logs", "run", "--session=ses_1", "hi"], 2..3),
        (&["attach", "u"], &["--session=ses_1", "attach", "u"], 0..1),
        (&["--log-level", "run", "run"], &["--log-level", "run", "run", "--session=ses_1"], 3..4),
        (&["--", "run"], &["--session=ses_1", "--", "run"], 0..1),
        (&["run"], &["run", "--session=ses_1"], 1..2),
        // a root value flag takes its word, so `run` is the subcommand (oc-parse P8)
        (&["--log-level", "debug", "run", "hi"], &["--log-level", "debug", "run", "--session=ses_1", "hi"], 3..4),
        // `-m` is no root flag: `x` is the directory of a TUI launch, `run` is no subcommand (oc-parse P8, `--model X pair`)
        (&["-m", "x", "run", "hi"], &["--session=ses_1", "-m", "x", "run", "hi"], 0..1),
        (&[], &["--session=ses_1"], 0..1),
    ];
    for (a, want, at) in cases {
        assert_eq!(resume_argv(&oc, &s(a), "ses_1"), (s(want), at.clone()), "{a:?}");
    }
}

#[test] // V§6.3.4: the resume token goes right after `run` and `mini`, else first
fn oc2_cli_resume_goes_after_run_and_mini_else_first() {
    let oc = OpenCode::new(PathBuf::new());
    let cases: &[(&[&str], &[&str], std::ops::Range<usize>)] = &[
        (&["mini", "x"], &["mini", "--session=ses_1", "x"], 1..2),
        (&["-c", "mini"], &["-c", "mini", "--session=ses_1"], 2..3),
        (&["./mini"], &["--session=ses_1", "./mini"], 0..1),
    ];
    for (a, want, at) in cases {
        assert_eq!(resume_argv(&oc, &s(a), "ses_1"), (s(want), at.clone()), "{a:?}");
    }
}
