//! The config check table `CONFIG_CHECKS` (feature modules design FM§6.9, acceptance item 22; node FM-16).

use zygo_config::check::{check, check_with, ConfigCheck, RepositoryLoadout, Severity, CONFIG_CHECKS, WORKSPACE_RULES};
use zygo_config::Config;
use zygo_core::module::{declared, order, Contribution};
use zygo_core::registry::{table_faults, Words};

const WORDS: Words = Words { entry: "config check", table: "CONFIG_CHECKS", set: "the module registry" };

fn rows() -> Vec<&'static str> {
    // PH-23: the rows of the checks of the plugin `zygo-workspace` are of `WORKSPACE_RULES`.
    CONFIG_CHECKS.iter().chain(WORKSPACE_RULES).map(|c| c.name).collect()
}

/// The rows of `CONFIG_CHECKS` and of `WORKSPACE_RULES` (the rules of the checks of `zygo-workspace`, PH-23), in
/// `order::CONFIG` order.
fn all_rows() -> Vec<&'static ConfigCheck> {
    order::CONFIG.iter().filter_map(|n| CONFIG_CHECKS.iter().chain(WORKSPACE_RULES).find(|c| c.name == *n)).collect()
}

/// A config with one fault in each check; the fault of each check is at the path of its pair.
const FAULTS: &str = r#"
[[model]]
id = "a"
[model.facts]
reasoning = "always"
effort_levels = ["low", "high"]
context_window = 200000
max_output_tokens = 64000
[[model.route]]
provider = "p"
upstream_model = "u"

[provider.p]
base_url = ""
dialects = ["anthropic"]
key = "env:ZYGO_N3_TEST_KEY"
[provider.p.flags]
fast = true

[role.lead]
model = "nope@"
description = "d"
prompt = "p"

[server]
token = "env:"

[statusline]
style = "plain"

[limits]
max_members = 0

[mail]
host = "BAD HOST"

[[schema_rule]]
family = "openai"
severity = "refuse"
code = ""

[workspace]
default_loadout = "nope"

[redaction.content]
replacement = ""

[plugins]
output_style = "bad"
"#;

/// The fault of the `update-clients` check: a client flag that is on for a client with no release source (K§6.5.4).
const UPDATE_FAULT: &str = "[update.clients.opencode]\nannounce = true\n";

/// The check of each fault of [`FAULTS`] and [`UPDATE_FAULT`] and the path of its violation, in `order::CONFIG` order.
const EXPECTED: [(&str, &str); 12] = [
    ("catalog", "provider.p.base_url"),
    ("server-token", "server.token"),
    ("roles", "role.lead.model"),
    ("statusline", "statusline.style"),
    ("limits-members", "limits.max_members"),
    ("mail", "mail.host"),
    ("schema-rules", "schema_rule[0].code"),
    ("loadouts", "workspace.default_loadout"),
    ("provider-flags", "provider.p.flags.fast"),
    ("redaction", "redaction.content.replacement"),
    ("update-clients", "update.clients.opencode.announce"),
    ("output-style", "plugins.output_style"),
];

/// The checks whose violation is a warning: `statusline.style` is not used since SL-2 (status line design SL§6.2).
const WARNINGS: [&str; 2] = ["statusline", "provider-flags"];

fn cfg(text: &str) -> Config {
    toml::from_str::<Config>(text).unwrap()
}

#[test] // FM§6.9 "Each table has its `table_faults` test"; HC§6.7 rule 3
fn checktable_rows_match_the_declared_config_checks() {
    let declared = declared(Contribution::ConfigCheck);
    assert_eq!(table_faults(&WORDS, &declared, &rows()), Vec::<String>::new());
    let names: Vec<&str> = all_rows().iter().map(|c| c.name).collect();
    assert_eq!(names, order::CONFIG, "one row for each name of order::CONFIG, in that order");
    let mut planted = declared.clone();
    planted.push("planted");
    assert_eq!(table_faults(&WORDS, &planted, &rows()), ["config check planted: no row in the CONFIG_CHECKS table"]);
}

#[test] // acceptance item 22: the violations of each check, in order::CONFIG order
fn checktable_one_fault_in_each_check_gives_the_violations_in_order_config() {
    let c = cfg(&format!("{FAULTS}{UPDATE_FAULT}"));
    let names: Vec<&str> = EXPECTED.iter().map(|(n, _)| *n).collect();
    assert_eq!(names, order::CONFIG);
    let found: Vec<(Severity, String)> = check(&c).into_iter().map(|v| (v.severity, v.path)).collect();
    let want: Vec<(Severity, String)> =
        EXPECTED.iter().map(|(n, p)| (if WARNINGS.contains(n) { Severity::Warning } else { Severity::Error }, p.to_string())).collect();
    assert_eq!(found, want);
    for (row, (name, path)) in all_rows().into_iter().zip(EXPECTED) {
        let paths: Vec<String> = (row.run)(&c, RepositoryLoadout::NotAdded).into_iter().map(|v| v.path).collect();
        assert_eq!((row.name, paths), (name, vec![path.to_string()]));
    }
}

#[test] // FM-D16: the check of the `[mail]` table is not of the `mail` module
fn checktable_mail_off_still_gets_the_mail_violations() {
    let on = check_with(&cfg("[mail]\nhost = \"BAD HOST\"\n"), RepositoryLoadout::NotAdded);
    let off = check_with(&cfg("[features]\nmail = false\n[mail]\nhost = \"BAD HOST\"\n"), RepositoryLoadout::NotAdded);
    assert!(on.iter().any(|v| v.path == "mail.host"), "{on:?}");
    assert_eq!(off, on);
}

#[test] // FM§6.9 "The gate": each check is of an `Always` module, so no module toggle stops one
fn checktable_all_module_toggles_off_still_give_each_check() {
    let off = "[features]\nresults = false\nwork_units = false\ncompact_tool = false\nworkspace_tool = false\nmail = false\n";
    let found: Vec<(Severity, String)> =
        check_with(&cfg(&format!("{off}{FAULTS}{UPDATE_FAULT}")), RepositoryLoadout::NotAdded).into_iter().map(|v| (v.severity, v.path)).collect();
    let want: Vec<(Severity, String)> =
        EXPECTED.iter().map(|(n, p)| (if WARNINGS.contains(n) { Severity::Warning } else { Severity::Error }, p.to_string())).collect();
    assert_eq!(found, want);
}

#[test] // FM§6.9: `check_with` runs the table; it holds no rule block of its own
fn checktable_check_with_holds_no_rule_block() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/check.rs")).unwrap();
    let start = src.find("pub fn check_with(").expect("check_with");
    let body = &src[start..start + src[start..].find("\n}\n").expect("end of check_with")];
    let marks = [
        ("catalog", "cfg.catalog"),
        ("server-token", "cfg.server"),
        ("roles", "cfg.role"),
        ("statusline", "cfg.statusline"),
        ("limits-members", "max_members"),
        ("mail", "cfg.mail"),
        ("schema-rules", "cfg.schema_rule"),
        ("loadouts", "loadout_violations"),
        ("provider-flags", "flags.other"),
        ("redaction", "cfg.redaction"),
        ("update-clients", "cfg.update"),
        ("output-style", "output_style"),
    ];
    for (name, mark) in marks {
        assert!(!body.contains(mark), "check_with holds a rule block of {name} ({mark})");
    }
    assert!(body.contains("CONFIG_CHECKS"), "check_with does not run CONFIG_CHECKS");
    let code: Vec<&str> = body.lines().filter(|l| !l.trim_start().starts_with("//")).collect();
    for rule in ["if ", "for ", "push("] {
        let found: Vec<&&str> = code.iter().filter(|l| l.contains(rule)).collect();
        assert!(found.is_empty(), "check_with holds a rule ({rule:?}): {found:?}");
    }
}

#[test] // auth providers design A§5.9, D2: with a [serve] token, the server-token check gives the serve faults
fn checktable_server_token_check_gives_the_serve_faults_with_a_serve_token() {
    let file = "[provider.mine]\nkind = \"codex\"\n";
    let run = |text: &str| -> Vec<(Severity, String, String)> {
        let row = CONFIG_CHECKS.iter().find(|c| c.name == "server-token").unwrap();
        (row.run)(&cfg(text), RepositoryLoadout::NotAdded).into_iter().map(|v| (v.severity, v.path, v.message)).collect()
    };
    assert_eq!(run(file), Vec::new());
    let served = format!("[serve]\ntokens = [{{ label = \"alice\", sha256 = \"00\" }}]\n{file}");
    assert_eq!(run(&served), [(Severity::Error, "provider.mine".to_string(), "subscription providers are local only".to_string())]);
}

#[test] // design.md §3.1: a profile `claude_account` that is a path, a device name or ends in `.` is an error; `work` is not
fn account_name_check_refuses_paths_device_names_and_a_trailing_dot() {
    let run = |name: &str| -> Vec<String> {
        let row = CONFIG_CHECKS.iter().find(|c| c.name == "roles").unwrap();
        let c = cfg(&format!("[profile.p]\nclaude_account = {name:?}\n"));
        (row.run)(&c, RepositoryLoadout::NotAdded).into_iter().map(|v| v.path).collect()
    };
    for bad in ["../x", "CON", "nul", "a.", "Com1", "lpt9.txt", "aux"] {
        assert_eq!(run(bad), ["profile.p.claude_account"], "{bad:?}");
    }
    for ok in ["work", "console", "com10", "a.b", "nul_x"] {
        assert_eq!(run(ok), Vec::<String>::new(), "{ok:?}");
    }
}

#[test] // design.md §3.1: a provider `account` that `valid_account_name` refuses is an error; `work` and `default` are not
fn account_check_refuses_a_bad_provider_account() {
    let run = |name: &str| -> Vec<String> {
        let row = CONFIG_CHECKS.iter().find(|c| c.name == "catalog").unwrap();
        let c = cfg(&format!("[provider.mine]\nkind = \"codex\"\naccount = {name:?}\n"));
        (row.run)(&c, RepositoryLoadout::NotAdded).into_iter().map(|v| v.path).collect()
    };
    for bad in ["../x", "CON", "nul", "a."] {
        assert_eq!(run(bad), ["provider.mine.account"], "{bad:?}");
    }
    for ok in ["work", "default"] {
        assert_eq!(run(ok), Vec::<String>::new(), "{ok:?}");
    }
}

/// F3, D6: the violations of `zygo config check` on `user` over the real built-in layer: `check_with`, then the serve
/// origin faults.
fn served_check(user: &str) -> Vec<(String, String)> {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let config_file = p.join("config.toml");
    std::fs::write(&config_file, user).unwrap();
    let paths = zygo_core::paths::Paths {
        config_file,
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    let m = zygo_config::load(&zygo_config::LoadContext { paths, repo: None, team: None }).unwrap();
    let v = check_with(&m.config, RepositoryLoadout::NotRead);
    zygo_config::check::with_serve_origin_faults(&m, v).into_iter().map(|v| (v.path, v.message)).collect()
}

#[test] // F3, D6: with a [serve] token, a file entry equal to the built-in subscription entry is refused; with none it passes
fn serve_token_check_refuses_a_repeated_builtin_subscription_entry() {
    let entry = "[provider.claude]\nkind = \"claude\"\n";
    let serve = "[serve]\ntokens = [{ label = \"alice\", sha256 = \"00\" }]\n";
    assert_eq!(served_check(entry), Vec::new());
    assert_eq!(served_check(&format!("{serve}{entry}")), [("provider.claude".to_string(), "subscription providers are local only".to_string())]);
    assert_eq!(served_check(serve), Vec::new());
}

#[test] // AP§6.2: agy pane refuses server, and refuses transport = "proxy" without a profile
fn agy_loadout_pane_checks() {
    let run = |text: &str| -> Vec<(Severity, String)> {
        check(&cfg(text)).into_iter().filter(|v| v.path.starts_with("loadout.")).map(|v| (v.severity, v.path)).collect()
    };

    // agy pane with server is an error.
    let with_server = r#"
[[loadout.dev.window]]
[[loadout.dev.window.pane]]
kind = "agy"
server = "team"
"#;
    assert_eq!(run(with_server), [(Severity::Error, "loadout.dev.window[0].pane[0].server".to_string())]);

    // agy pane with transport = "proxy" and no profile is an error.
    let proxy_no_profile = r#"
[[loadout.dev.window]]
[[loadout.dev.window.pane]]
kind = "agy"
transport = "proxy"
"#;
    assert_eq!(run(proxy_no_profile), [(Severity::Error, "loadout.dev.window[0].pane[0].transport".to_string())]);

    // agy pane with transport = "proxy" and profile = "none" is also an error.
    let proxy_none_profile = r#"
[[loadout.dev.window]]
[[loadout.dev.window.pane]]
kind = "agy"
transport = "proxy"
profile = "none"
"#;
    let found = run(proxy_none_profile);
    assert!(found.contains(&(Severity::Error, "loadout.dev.window[0].pane[0].transport".to_string())), "{found:?}");

    // agy pane with valid profile and transport = "proxy" or unset passes.
    let proxy_with_profile = r#"
[profile.dev]
[[loadout.dev.window]]
[[loadout.dev.window.pane]]
kind = "agy"
profile = "dev"
transport = "proxy"
"#;
    assert_eq!(run(proxy_with_profile), Vec::new());

    let unset_with_profile = r#"
[profile.dev]
[[loadout.dev.window]]
[[loadout.dev.window.pane]]
kind = "agy"
profile = "dev"
"#;
    assert_eq!(run(unset_with_profile), Vec::new());

    // Plain agy pane with no server and no proxy transport passes.
    let plain_agy = r#"
[[loadout.dev.window]]
[[loadout.dev.window.pane]]
kind = "agy"
"#;
    assert_eq!(run(plain_agy), Vec::new());

    // agy pane with server AND transport = "proxy" without profile reports both errors.
    let both = r#"
[[loadout.dev.window]]
[[loadout.dev.window.pane]]
kind = "agy"
server = "team"
transport = "proxy"
"#;
    assert_eq!(
        run(both),
        [
            (Severity::Error, "loadout.dev.window[0].pane[0].server".to_string()),
            (Severity::Error, "loadout.dev.window[0].pane[0].transport".to_string()),
        ]
    );
}
