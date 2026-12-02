//! K-D3 for concern 7: the grammar results of both clients equal the parent's, byte for byte. Each expected line is
//! the output of `render` at the CC-7 parent (the code of `4c189602`).
use std::path::Path;

use zygo_core::Agent;
use zygo_workspace::args::{events_off, filter, flags, has_session_arg, is_flag, occurrences, removable, removed_labels};

fn render(id: &str, a: &[&str]) -> String {
    let agent: Agent = id.parse().unwrap();
    let args: Vec<String> = a.iter().map(|t| t.to_string()).collect();
    let f = filter(agent, &args);
    let occ: Vec<String> = occurrences(agent, &args).into_iter().map(|o| format!("{} {:?} {:?}", o.name, o.values, o.tokens)).collect();
    let is: Vec<bool> = args.iter().map(|t| is_flag(agent, t)).collect();
    format!(
        "kept={:?} dropped={:?} removed={:?} labels={:?} flags={:?} occ={:?} session={} events_off={} is_flag={:?}",
        f.kept,
        f.dropped_flags,
        removable(agent, &args),
        removed_labels(agent, &args, Path::new("/b")),
        flags(agent, &args),
        occ,
        has_session_arg(agent, &args),
        events_off(agent, &args),
        is
    )
}

#[test]
fn claude_code_grammar_results_equal_the_parent() {
    let cases: &[(&[&str], &str)] = &[
        (
            &["-rabc", "--model", "m"],
            r#"kept=["--model", "m"] dropped=[] removed=["-rabc"] labels=["-r"] flags=["--resume", "--model"] occ=["--resume [\"abc\"] 0..1", "--model [\"m\"] 1..3"] session=true events_off=false is_flag=[false, true, false]"#,
        ),
        (
            &["-x=1", "y"],
            r#"kept=["-x=1"] dropped=[] removed=["y"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#,
        ),
        (
            &["-cr", "abc"],
            r#"kept=[] dropped=[] removed=["-cr", "abc"] labels=["-c", "-r"] flags=["--continue", "--resume"] occ=["--continue [] 0..1", "--resume [\"abc\"] 0..2"] session=true events_off=false is_flag=[false, false]"#,
        ),
        (
            &["--foo", "bar"],
            r#"kept=["--foo"] dropped=[] removed=["bar"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#,
        ),
        (
            &["--bare", "--", "--bare"],
            r#"kept=["--bare"] dropped=[] removed=["--", "--bare"] labels=["--", "<after -->"] flags=["--bare"] occ=["--bare [] 0..1"] session=false events_off=true is_flag=[true, false, true]"#,
        ),
        (
            &["--model", "--bare"],
            r#"kept=["--model", "--bare"] dropped=[] removed=[] labels=[] flags=["--model"] occ=["--model [\"--bare\"] 0..2"] session=false events_off=false is_flag=[true, true]"#,
        ),
        (
            &["-pc"],
            r#"kept=[] dropped=[] removed=["-pc"] labels=["-p", "-c"] flags=["--print", "--continue"] occ=["--print [] 0..1", "--continue [] 0..1"] session=true events_off=false is_flag=[false]"#,
        ),
        (
            &["--bare"],
            r#"kept=["--bare"] dropped=[] removed=[] labels=[] flags=["--bare"] occ=["--bare [] 0..1"] session=false events_off=true is_flag=[true]"#,
        ),
    ];
    for (a, want) in cases {
        assert_eq!(render("claude-code", a), *want, "{a:?}");
    }
}

#[test] // OC-8 (V§6.3.1, V§6.3.5, D61 f, aa): the 2.x tables; `--attach` is a Remove row, `--pure` is unlisted, `events_off` is false
fn opencode_grammar_results_equal_the_parent() {
    let cases: &[(&[&str], &str)] = &[
        (
            &["-m5", "-s=ses_1"],
            r#"kept=["-m5"] dropped=[] removed=["-s=ses_1"] labels=["-s"] flags=["--model", "--session"] occ=["--model [\"5\"] 0..1", "--session [\"ses_1\"] 1..2"] session=true events_off=false is_flag=[false, true]"#,
        ),
        (
            &["--foo", "bar", "--pure", "true"],
            r#"kept=["--foo", "bar", "--pure", "true"] dropped=[] removed=[] labels=[] flags=[] occ=[] session=false events_off=false is_flag=[false, false, false, false]"#,
        ),
        (
            &["--print-logs", "run", "--attach", "http://h"],
            r#"kept=["--print-logs"] dropped=[] removed=["run", "--attach", "http://h"] labels=["<positional>", "--attach"] flags=["--print-logs", "--attach"] occ=["--print-logs [] 0..1", "--attach [\"http://h\"] 2..4"] session=false events_off=false is_flag=[true, false, true, false]"#,
        ),
        (
            &["--log-level", "X", "attach"],
            r#"kept=["--log-level", "X"] dropped=[] removed=["attach"] labels=["<positional>"] flags=["--log-level"] occ=["--log-level [\"X\"] 0..2"] session=false events_off=false is_flag=[true, false, false]"#,
        ),
        (
            &["-x-", "run"],
            r#"kept=["-x-"] dropped=[] removed=["run"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#,
        ),
        (&["-ab", "c"], r#"kept=["-ab", "c"] dropped=[] removed=[] labels=[] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#),
        (&["--pure"], r#"kept=["--pure"] dropped=[] removed=[] labels=[] flags=[] occ=[] session=false events_off=false is_flag=[false]"#),
        (&["run"], r#"kept=[] dropped=[] removed=["run"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false]"#),
        (
            &["--no-x", "y"],
            r#"kept=["--no-x"] dropped=[] removed=["y"] labels=["<positional>"] flags=[] occ=[] session=false events_off=false is_flag=[false, false]"#,
        ),
        (
            &["run", "--attach=u"],
            r#"kept=[] dropped=[] removed=["run", "--attach=u"] labels=["<positional>", "--attach"] flags=["--attach"] occ=["--attach [\"u\"] 1..2"] session=false events_off=false is_flag=[false, true]"#,
        ),
    ];
    for (a, want) in cases {
        assert_eq!(render("opencode", a), *want, "{a:?}");
    }
}
