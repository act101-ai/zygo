use zygo_core::client::{ArgClass, Arity};
use zygo_core::{Agent, ClientSpec};

fn spec(id: &str) -> &'static ClientSpec {
    id.parse::<Agent>().unwrap().spec()
}
fn s(a: &[&str]) -> Vec<String> {
    a.iter().map(|t| t.to_string()).collect()
}
fn session_class(c: &ClientSpec) -> Vec<&'static str> {
    c.arg_flags.iter().filter(|f| f.class == ArgClass::Session).flat_map(|f| f.names.iter().copied()).collect()
}
fn row(c: &ClientSpec, long: &str) -> (Arity, ArgClass) {
    let f = c.arg_flags.iter().find(|f| f.names.last() == Some(&long)).unwrap();
    (f.arity, f.class)
}

#[test]
fn client_specs_hold_the_concern_7_values() {
    let c = spec("claude-code");
    assert_eq!(c.arg_flags.len(), 116);
    assert_eq!(
        session_class(c),
        ["-c", "--continue", "-r", "--resume", "--session-id", "--fork-session", "--from-pr", "--cloud", "--teleport", "--remote"]
    );
    assert_eq!(row(c, "--bare"), (Arity::None, ArgClass::Keep));
    assert_eq!(row(c, "--settings"), (Arity::Required, ArgClass::PathOrInline));
    assert_eq!(row(c, "--mcp-config"), (Arity::Variadic, ArgClass::Content));
    assert_eq!(c.session_args_after, None);
    assert_eq!(c.session_id_flags, ["--resume", "--session-id"]);
    assert_eq!(c.bare_env.map(|b| b.name), Some("CLAUDE_CODE_SIMPLE"));
    let o = spec("opencode");
    assert_eq!(o.arg_flags.len(), 28);
    assert_eq!(session_class(o), ["-c", "--continue", "-s", "--session", "--fork"]);
    assert_eq!(row(o, "--cors"), (Arity::Variadic, ArgClass::Keep));
    assert_eq!(row(o, "--file"), (Arity::Variadic, ArgClass::Remove));
    assert_eq!(o.session_args_after, Some("run"));
    assert_eq!(o.session_id_flags, ["--session"]);
    assert_eq!(o.bare_env.map(|b| b.name), None);
}

#[test]
fn cluster_value_follows_each_parser() {
    let c = spec("claude-code").cluster_value;
    assert_eq!(c(Some(Arity::Optional), 'r', "abc"), Some(("", "abc")));
    assert_eq!(c(Some(Arity::None), 'c', "r"), None);
    assert_eq!(c(None, 'x', "=1"), Some(("", "=1")));
    assert_eq!(c(None, 'x', "1"), None);
    let o = spec("opencode").cluster_value;
    assert_eq!(o(None, 's', "=ses_1"), Some(("=", "ses_1")));
    assert_eq!(o(Some(Arity::Required), 'm', "5"), Some(("", "5")));
    assert_eq!(o(None, 'x', "-"), Some(("", "-")));
    assert_eq!(o(None, 'a', ".x"), Some(("", ".x")));
    assert_eq!(o(None, 'a', "b"), None);
    assert_eq!(o(None, 'a', "b+"), None);
}

#[test] // CC-7 review round 1, F1 (round 2, F3: every client): an empty rest gives no value for every arity
fn cluster_value_of_an_empty_rest_is_none() {
    for agent in Agent::ALL {
        let f = agent.spec().cluster_value;
        for arity in [None, Some(Arity::None), Some(Arity::Required), Some(Arity::Optional), Some(Arity::Variadic)] {
            assert_eq!(f(arity, 'r', ""), None, "{} {arity:?}", agent.spec().id);
        }
    }
}

#[test] // CC-7 review round 2, F1: the bare-mode variable and its value rule are the descriptor's
fn bare_env_holds_the_name_and_the_value_rule() {
    let b = spec("claude-code").bare_env.unwrap();
    assert_eq!(b.name, "CLAUDE_CODE_SIMPLE");
    // Claude Code 2.1.331's rule: lower case, trim, one of 1, true, yes, on
    for v in ["1", "true", "yes", "on", "TRUE", "True", "YES", "On", " yes ", "\tON\n", " 1", "1 "] {
        assert!((b.is_on)(Some(v)), "{v:?}");
    }
    for v in ["false", "no", "off", "2", " 0", "0", "", " ", "y", "1 1", "t", "yes!"] {
        assert!(!(b.is_on)(Some(v)), "{v:?}");
    }
    assert!(!(b.is_on)(None), "unset");
    assert!(spec("opencode").bare_env.is_none());
}

#[test]
fn unlisted_takes_value_follows_each_parser() {
    let c = spec("claude-code").unlisted_takes_value;
    assert!(!c("--foo", Some("bar")));
    assert!(!c("-x", Some("y")));
    let o = spec("opencode").unlisted_takes_value;
    assert!(o("--foo", Some("bar")));
    assert!(o("-ab", Some("c")));
    assert!(o("--pure", Some("true")));
    assert!(!o("--pure", Some("x")));
    assert!(!o("--foo", Some("-b")));
    assert!(!o("--foo=1", Some("bar")));
    assert!(!o("--no-x", Some("y")));
    assert!(!o("--foo", None));
}

#[test]
fn subcommand_and_events_off_follow_each_client() {
    let c = spec("claude-code");
    assert_eq!((c.subcommand)(&s(&["mcp", "list"])), None);
    assert!((c.events_off)(&s(&[]), &|| vec!["--model", "--bare"]));
    assert!(!(c.events_off)(&s(&["--bare"]), &Vec::new));
    let o = spec("opencode");
    assert_eq!((o.subcommand)(&s(&["--print-logs", "run", "x"])), Some((1, "run")));
    assert_eq!((o.subcommand)(&s(&["--log-level", "X", "attach"])), Some((2, "attach")));
    assert_eq!((o.subcommand)(&s(&["--", "run"])), None);
    // CC-7 review round 1, F2: the OpenCode rule reads only the arguments, so it never runs the AU30 walk
    let no_walk = || -> Vec<&'static str> { panic!("the OpenCode events_off rule ran the walk") };
    assert!((o.events_off)(&s(&["--pure"]), &no_walk));
    assert!((o.events_off)(&s(&["attach", "u"]), &no_walk));
    assert!((o.events_off)(&s(&["run", "--attach", "u"]), &no_walk));
    assert!(!(o.events_off)(&s(&["run"]), &no_walk));
    assert!(!(o.events_off)(&s(&["--", "--pure"]), &no_walk));
    assert!(!(o.events_off)(&s(&[]), &no_walk));
    assert!(!(o.events_off)(&s(&[]), &|| vec!["--bare"]));
}
