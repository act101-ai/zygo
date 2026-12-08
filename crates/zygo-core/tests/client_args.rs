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
    assert!(c.session_args_after.is_empty());
    assert_eq!(c.session_id_flags, ["--resume", "--session-id"]);
    assert_eq!(c.bare_env.map(|b| b.name), Some("CLAUDE_CODE_SIMPLE"));
    let o = spec("opencode");
    assert_eq!(o.arg_flags.len(), 56);
    assert_eq!(session_class(o), ["-c", "--continue", "-s", "--session", "--fork"]);
    assert_eq!(row(o, "--cors"), (Arity::Required, ArgClass::Remove));
    assert_eq!(row(o, "--file"), (Arity::Required, ArgClass::Remove));
    assert_eq!(o.session_args_after, ["run", "mini"]);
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
    assert!(o("--thinking", Some("true")));
    assert!(!o("--thinking", Some("x")));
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
    assert_eq!((o.subcommand)(&s(&["--log-level", "X", "serve"])), Some((2, "serve")));
    assert_eq!((o.subcommand)(&s(&["--", "run"])), None);
    // CC-7 review round 1, F2: the OpenCode rule reads only the arguments, so it never runs the AU30 walk
    let no_walk = || -> Vec<&'static str> { panic!("the OpenCode events_off rule ran the walk") };
    assert!(!(o.events_off)(&s(&["--pure"]), &no_walk));
    assert!(!(o.events_off)(&s(&["attach", "u"]), &no_walk));
    assert!(!(o.events_off)(&s(&["run", "--attach", "u"]), &no_walk));
    assert!(!(o.events_off)(&s(&["run"]), &no_walk));
    assert!(!(o.events_off)(&s(&["--", "--pure"]), &no_walk));
    assert!(!(o.events_off)(&s(&[]), &no_walk));
    assert!(!(o.events_off)(&s(&[]), &|| vec!["--bare"]));
}

/// The help files of OpenCode 2 (`fixtures/opencode/help/`): each file's command path (the words of its USAGE line
/// before the first `<` or `[`) and whether it has a flag row `--standalone` (a line that starts with spaces and then
/// the flag; the `--print-logs` text that names the flag is not a row).
fn oc2_help_files() -> Vec<(String, Vec<String>, bool, String)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode/help");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).unwrap() {
        let p = e.unwrap().path();
        let text = std::fs::read_to_string(&p).unwrap();
        let usage = text.lines().skip_while(|l| *l != "USAGE").nth(1).unwrap().trim();
        let path: Vec<String> = usage.split_whitespace().skip(1).take_while(|w| !w.starts_with(['<', '['])).map(String::from).collect();
        let row = text
            .lines()
            .any(|l| l.starts_with(' ') && l.trim_start().strip_prefix("--standalone").is_some_and(|r| r.is_empty() || r.starts_with(' ')));
        out.push((p.file_name().unwrap().to_string_lossy().into_owned(), path, row, text));
    }
    out
}

#[test]
fn oc2_path_subcommands_and_standalone_follow_the_pinned_help() {
    use zygo_core::client::opencode::{STANDALONE, SUBCOMMANDS};
    let files = oc2_help_files();
    let root = &files.iter().find(|f| f.0 == "opencode.txt").unwrap().3;
    let names: Vec<&str> = root
        .lines()
        .skip_while(|l| *l != "SUBCOMMANDS")
        .skip(1)
        .take_while(|l| l.starts_with(' '))
        .flat_map(|l| l.trim().split("  ").next().unwrap().split(", "))
        .collect();
    assert_eq!(names.len(), 19);
    assert_eq!(SUBCOMMANDS, names.as_slice());
    let table: Vec<Vec<String>> = STANDALONE.iter().map(|p| p.iter().map(|w| w.to_string()).collect()).collect();
    assert_eq!(table[0], Vec::<String>::new(), "the first path is the root (TUI)");
    // OP-1 (oc-parse P12): the help of `machine` lists --standalone and OpenCode 2.4.3 refuses it there
    let refused: &[&[&str]] = &[&["machine"]];
    for (name, path, row, _) in &files {
        if *row && refused.iter().any(|r| path.first().is_some_and(|w| Some(w.as_str()) == r.first().copied())) {
            assert!(!table.contains(path), "{name}: {path:?} refuses --standalone and is in STANDALONE");
        } else if *row {
            let covered = table.contains(path) || table.iter().any(|t| !t.is_empty() && path.starts_with(t));
            assert!(covered, "{name}: {path:?} has a --standalone row and no path of STANDALONE");
        } else {
            assert!(!table.contains(path), "{name}: {path:?} is in STANDALONE and its help has no --standalone row");
        }
        if path.is_empty() {
            assert_eq!(name, "opencode.txt");
        }
    }
    for t in &table {
        assert!(files.iter().any(|(_, p, row, _)| p == t && *row), "{t:?}: no help file with a --standalone row");
        assert!(t.first().is_none_or(|w| SUBCOMMANDS.contains(&w.as_str())), "{t:?}");
    }
    assert_eq!(table.len(), 13, "the root and the 12 command paths of V§6.1.2 that accept the flag");
}

#[test]
fn oc2_path_subcommand_is_a_name_of_the_table() {
    use zygo_core::client::opencode::subcommand;
    assert_eq!(subcommand(&s(&[])), None);
    assert_eq!(subcommand(&s(&["./proj"])), None);
    assert_eq!(subcommand(&s(&["proj", "run"])), None, "the first word decides");
    assert_eq!(subcommand(&s(&["run", "x"])), Some((0, "run")));
    assert_eq!(subcommand(&s(&["--print-logs", "run"])), Some((1, "run")));
    assert_eq!(subcommand(&s(&["update"])), Some((0, "update")));
    assert_eq!(subcommand(&s(&["--", "run"])), None);
    assert_eq!(subcommand(&s(&["-"])), None);
    // the descriptor reaches the same rule
    assert_eq!((spec("opencode").subcommand)(&s(&["./proj"])), None);
    assert_eq!((spec("opencode").subcommand)(&s(&["serve"])), Some((0, "serve")));
}

#[test]
fn oc2_path_command_path_gives_each_word_with_its_index() {
    use zygo_core::client::opencode::command_path;
    assert_eq!(command_path(&s(&["debug", "config"])), [(0, "debug"), (1, "config")]);
    assert_eq!(command_path(&s(&["debug", "--print-logs", "agents"])), [(0, "debug"), (2, "agents")]);
    assert_eq!(command_path(&s(&["debug", "paths"])), [(0, "debug")]);
    assert_eq!(command_path(&s(&["session", "list"])), [(0, "session")]);
    assert_eq!(command_path(&s(&["mcp", "list"])), [(0, "mcp"), (1, "list")]);
    assert_eq!(command_path(&s(&["plugin", "list", "x"])), [(0, "plugin"), (1, "list")]);
    assert_eq!(command_path(&s(&["run", "x"])), [(0, "run")]);
    assert_eq!(command_path(&s(&["./proj"])), []);
    assert_eq!(command_path(&s(&["debug", "--", "config"])), [(0, "debug")]);
}

#[test] // backlog OC-7 for OC-8 (1), (3); D61 (c), (t): a root or command boolean does not take the subcommand as its value
fn oc2_cli_root_booleans_do_not_hide_the_subcommand() {
    use zygo_core::client::opencode::subcommand;
    assert_eq!(subcommand(&s(&["-c", "run", "x"])), Some((1, "run")));
    assert_eq!(subcommand(&s(&["--continue", "run"])), Some((1, "run")));
    assert_eq!(subcommand(&s(&["--standalone", "service", "start"])), Some((1, "service")));
    assert_eq!(subcommand(&s(&["--auto", "pair"])), Some((1, "pair")));
    assert_eq!(subcommand(&s(&["-c", "service"])), Some((1, "service")));
    assert_eq!(subcommand(&s(&["--fork", "service"])), Some((1, "service")));
    assert_eq!(subcommand(&s(&["--thinking", "pair"])), Some((1, "pair")));
    assert_eq!(subcommand(&s(&["--print-logs", "true", "serve"])), Some((2, "serve")));
    assert_eq!(subcommand(&s(&["--log-level", "X", "run"])), Some((2, "run")));
    assert_eq!(subcommand(&s(&["./proj", "run"])), None);
}

#[test] // item 12, V§6.3.5: events_off is false for each case that was true on 1.x
fn oc2_cli_events_off_is_false_for_each_1x_case() {
    let o = spec("opencode");
    let no_walk = || -> Vec<&'static str> { panic!("the OpenCode events_off rule ran the walk") };
    for a in [&["--pure"][..], &["attach", "u"], &["run", "--attach", "u"], &["--pure=true"], &["run", "--attach=u"], &[]] {
        assert!(!(o.events_off)(&s(a), &no_walk), "{a:?}");
    }
}

#[test] // V§6.3.4: the resume token goes after `run` and after `mini`
fn oc2_cli_session_args_after_holds_run_and_mini() {
    assert_eq!(spec("opencode").session_args_after, ["run", "mini"]);
    assert!(spec("claude-code").session_args_after.is_empty());
}

#[test] // OC-12 (oc-parse P7; D99 b): a name of SUBCOMMANDS after an unknown or non-root flag is the subcommand
fn oc12_walk_a_subcommand_word_after_a_non_root_flag_is_the_subcommand() {
    use zygo_core::client::opencode::subcommand;
    type Row<'a> = (&'a [&'a str], Option<(usize, &'a str)>);
    let rows: &[Row] = &[
        (&["--pure", "service", "start"], Some((1, "service"))),
        (&["-x", "pair"], Some((1, "pair"))),
        (&["--format", "service", "start"], Some((1, "service"))),
        (&["-m", "service", "--help"], Some((1, "service"))),
        (&["--model", "acp"], Some((1, "acp"))),
        (&["--agent", "run", "x"], Some((1, "run"))),
        (&["-p", "run"], Some((1, "run"))),
        // the last letter `m` is not a root value flag
        (&["-xm", "pair"], Some((1, "pair"))),
        // OP-1 (oc-parse P8): the word after an unknown or non-root flag is the first positional, a directory
        (&["--pure", "true", "service"], None),
        (&["--pure", "X", "service"], None),
        (&["--model", "zygo/lead", "run", "hi"], None),
        (&["-m", "zygo/code"], None),
        (&["--cors", "a", "b", "serve"], None),
    ];
    for (args, want) in rows {
        assert_eq!(subcommand(&s(args)), *want, "{args:?}");
    }
}

#[test] // OC-12 (D99 b, R2, R7): a root value flag of the pinned root help takes the next word as its help says
fn oc12_walk_a_root_value_flag_keeps_its_value() {
    use zygo_core::client::opencode::subcommand;
    type Row<'a> = (&'a [&'a str], Option<(usize, &'a str)>);
    let rows: &[Row] = &[
        (&["--session", "pair"], None),
        (&["-s", "service"], None),
        (&["--prompt", "acp"], None),
        (&["--completions", "run"], None),
        (&["--server", "service"], None),
        (&["--log-level", "run", "run"], Some((2, "run"))),
        // the last letter `s` is `--session`
        (&["-xs", "pair"], None),
        (&["--session=x", "service"], Some((1, "service"))),
    ];
    for (args, want) in rows {
        assert_eq!(subcommand(&s(args)), *want, "{args:?}");
    }
}

#[test] // OC-12 (F2): print mode reads the walk
fn oc12_is_print_follows_the_walk() {
    let o = spec("opencode");
    for (args, want) in [
        (&["run", "task"][..], true),
        (&["-p", "x"], false),
        (&["--pure", "run", "task"], true),
        (&["-m", "run"], true),
        (&["--model", "zygo/lead", "run", "hi"], false),
        (&["-m", "zygo/code"], false),
        (&["--session", "run"], false),
        (&["--prompt", "run"], false),
        (&["--", "run"], false),
    ] {
        assert_eq!(o.is_print(&s(args)), want, "{args:?}");
    }
}

#[test] // OC-12: ROOT_VALUE_FLAGS are the typed rows of FLAGS and GLOBAL FLAGS of the pinned root help
fn oc12_root_value_flags_follow_the_pinned_root_help() {
    use zygo_core::client::opencode::{COMMAND_BOOLEANS, ROOT_VALUE_FLAGS};
    let files = oc2_help_files();
    let root = &files.iter().find(|f| f.0 == "opencode.txt").unwrap().3;
    let mut typed = Vec::new();
    for block in ["FLAGS", "GLOBAL FLAGS"] {
        for l in root.lines().skip_while(|l| *l != block).skip(1).take_while(|l| l.starts_with(' ')) {
            let column = l.trim().split("  ").next().unwrap();
            let words: Vec<&str> = column.split_whitespace().collect();
            if words.iter().any(|w| !w.starts_with('-')) {
                typed.extend(words.iter().filter(|w| w.starts_with('-')).map(|w| w.trim_end_matches(',').to_string()));
            }
        }
    }
    typed.sort();
    let mut table: Vec<String> = ROOT_VALUE_FLAGS.iter().map(|f| f.to_string()).collect();
    table.sort();
    assert_eq!(table, ["--completions", "--log-level", "--prompt", "--server", "--session", "-s"]);
    assert_eq!(typed, table);
    for f in ROOT_VALUE_FLAGS {
        assert!(!COMMAND_BOOLEANS.contains(f), "{f}");
    }
}

#[test] // OP-1 ([phase5:213]): an unlisted flag after the subcommand takes no word, so the word that completes a path stays the path word
fn op1_command_path_an_unlisted_flag_does_not_take_the_path_word() {
    use zygo_core::client::opencode::command_path;
    assert_eq!(command_path(&s(&["debug", "--pure", "config"])), [(0, "debug"), (2, "config")]);
    assert_eq!(command_path(&s(&["debug", "-x", "agents"])), [(0, "debug"), (2, "agents")]);
    // a flag that takes a value by the pinned help (a Required row of ARG_FLAGS or a root value flag) keeps its value
    assert_eq!(command_path(&s(&["debug", "--log-level", "config"])), [(0, "debug")]);
    assert_eq!(command_path(&s(&["debug", "--format", "agents"])), [(0, "debug")]);
    assert_eq!(command_path(&s(&["debug", "--format", "json", "agents"])), [(0, "debug"), (3, "agents")]);
    // a boolean takes only `true` or `false`
    assert_eq!(command_path(&s(&["debug", "--print-logs", "true", "config"])), [(0, "debug"), (3, "config")]);
    // `=` and `--no-` never take a word
    assert_eq!(command_path(&s(&["debug", "--log-level=debug", "config"])), [(0, "debug"), (2, "config")]);
    assert_eq!(command_path(&s(&["mcp", "--no-x", "list"])), [(0, "mcp"), (2, "list")]);
}

/// The text of the OC-PARSE record of OpenCode 2.4.3 (`fixtures/opencode/live/oc-parse.txt`).
fn oc_parse_record() -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/opencode/live/oc-parse.txt")).unwrap()
}

#[test] // OP-1 ([phase5:80], OC-PARSE rows P12): `machine` refuses --standalone on 2.4.3; `session` and `auth` accept it
fn op1_standalone_groups_follow_the_oc_parse_record() {
    use zygo_core::client::opencode::{command_path, STANDALONE};
    let record = oc_parse_record();
    let exit_of = |args: &str| -> i32 {
        let line =
            record.lines().find(|l| l.starts_with("P12 ") && l.contains(&format!("args={args};"))).unwrap_or_else(|| panic!("no P12 row for {args}"));
        line.split("exit ").nth(1).unwrap().split(';').next().unwrap().trim().parse().unwrap()
    };
    for group in ["session", "auth"] {
        let (before, after) = (format!("{group} --standalone list"), format!("{group} list --standalone"));
        assert_eq!((exit_of(&before), exit_of(&after)), (0, 0), "{group}");
        assert!(STANDALONE.contains(&[group].as_slice()), "{group}");
        assert_eq!(command_path(&s(&[group, "list"])), [(0, group)]);
    }
    // both forms exit 1: the group has no path in STANDALONE
    assert_eq!((exit_of("machine --standalone list"), exit_of("machine list --standalone")), (1, 1));
    assert!(!STANDALONE.iter().any(|p| p.first() == Some(&"machine")));
    assert_eq!(command_path(&s(&["machine", "list"])), [(0, "machine")]);
}

#[test] // OP-1 ([phase5:212], OC-PARSE rows P8): `subcommand` gives the command that the record shows for each form
fn op1_subcommand_follows_the_oc_parse_record() {
    use zygo_core::client::opencode::subcommand;
    let mut seen = 0;
    for line in oc_parse_record().lines().filter(|l| l.starts_with("P8 ")) {
        let args = line.split("args=").nth(1).unwrap().split(';').next().unwrap();
        let reading = line.split("reading: ").nth(1).unwrap().trim();
        let tokens: Vec<String> = args.split(' ').map(String::from).collect();
        let want = reading.strip_suffix(" help").unwrap();
        let got = subcommand(&tokens).map(|(_, n)| n).unwrap_or("root");
        assert_eq!(got, want, "{args}");
        seen += 1;
    }
    assert!(seen >= 4, "the forms of [phase5:212] and the forms around them");
}
