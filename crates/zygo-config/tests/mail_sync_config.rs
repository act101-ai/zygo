//! MS-3: mail sync config keys, forms and per-workspace resolution (mail sync design S§11, S§7.1, S-C6, S-G6;
//! S§19 #7 config parts, #25). The resolution per workspace (`sync_for`) is the plugin's: `plugins/zygo-mail/tests/sync_for.rs`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use zygo_config::layers::load_with_repo_reader;
use zygo_config::*;
use zygo_core::paths::Paths;

const S11: &str =
    "[mail]\nhost = \"studio\"\nsync_gap = \"60s\"\n\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\nremote = \"origin\"\nhost = \"studio-2\"\n";
const HOST_FORM: &str = "must match ^[a-z0-9][a-z0-9-]{0,31}$";
const SYNC_FORM: &str = "must match ^zygo/[a-z0-9][a-z0-9-]{0,31}$";
const GAP_FORM: &str = "must be <n>s, <n>m or <n>h";
const NAME_FORM: &str = "must match ^[a-z0-9-]{1,32}$";
const NO_HOST: &str = "set [mail] host to turn on mail sync; zygo does not publish the system host name";
const MAIL_TEAM: &str = "config: [mail] in team config ignored; only user config may set them";
const MAIL_REPO: &str =
    ".zygo.toml: [mail] ignored; the repository file may set only [guards], [navigation], [limits], [work], [plugin], [plugins] selection and [statusline] program";

#[must_use = "the directory is removed when this value drops; bind it"]
struct Cx {
    _d: tempfile::TempDir,
    c: LoadContext,
}

fn ctx(user: &str, team: Option<&str>, repo: Option<PathBuf>) -> Cx {
    let d = tempfile::Builder::new().prefix("zygo-ms3-").tempdir().unwrap();
    let p = d.path();
    std::fs::write(p.join("config.toml"), user).unwrap();
    let paths = Paths {
        config_file: p.join("config.toml"),
        cache_dir: p.join("cache"),
        data_dir: p.join("data"),
        sessions_dir: p.join("cache/sessions"),
        marketplaces_dir: p.join("cache/marketplaces"),
        plugin_store: p.join("data/plugins"),
        approvals_file: p.join("data/approvals.toml"),
        usage_db: p.join("data/usage.db"),
    };
    Cx { c: LoadContext { paths, repo, team: team.map(|t| toml::from_str(t).unwrap()) }, _d: d }
}

fn loaded(user: &str) -> Merged {
    load(&ctx(user, None, None).c).unwrap()
}

/// Every `config check` violation of `user`, as `<severity> <path>: <message>`, in check order.
fn violations(user: &str) -> Vec<String> {
    check(&loaded(user).config).iter().map(|v| format!("{:?} {v}", v.severity)).collect()
}

/// The merged config when the `.zygo.toml` read returns `repo` through the real filter (no git call, no time bound).
fn with_repo_file(user: &str, repo: &str) -> Merged {
    let cx = ctx(user, None, Some(PathBuf::from("repo")));
    let builtin = toml::Table::try_from(builtin::defaults()).unwrap();
    load_with_repo_reader(&cx.c, builtin, |_| repo_file::from_text("main".into(), repo)).unwrap()
}

fn on(gap: &str) -> String {
    format!("[mail]\nhost = \"a\"\nsync_gap = \"{gap}\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\n")
}

#[test]
fn defaults_and_the_s11_example() {
    let d = MailConfig::default();
    assert_eq!((d.host.clone(), d.sync_gap.as_str(), d.workspace.clone()), (None, "60s", BTreeMap::new()));
    assert_eq!((d.keep.as_str(), d.max_unread, d.wake_gap.as_str()), ("30d", 500, "30s"));
    assert_eq!(Config::default().mail, d);
    let builtin = toml::Table::try_from(builtin::defaults()).unwrap();
    assert_eq!(builtin["mail"]["sync_gap"].as_str(), Some("60s"));
    assert_eq!(violations(""), Vec::<String>::new());
    let m = loaded(S11);
    assert_eq!(m.warnings, Vec::<String>::new());
    assert_eq!(m.config.mail.host.as_deref(), Some("studio"));
    assert_eq!(
        m.config.mail.workspace["zygo"],
        MailSyncWorkspace { sync: Some("zygo/mail".into()), remote: Some("origin".into()), host: Some("studio-2".into()) }
    );
    for k in ["mail.host", "mail.sync_gap", "mail.workspace.zygo.sync", "mail.workspace.zygo.remote", "mail.workspace.zygo.host"] {
        assert_eq!(m.source_of(k), Layer::User, "{k}");
    }
    assert_eq!(violations(S11), Vec::<String>::new());
}

#[test]
fn valid_mail_host_edges() {
    let max = "a".repeat(32);
    let over = "a".repeat(33);
    for ok in ["a", "0", "a-", "0-9", "studio", "studio-2", max.as_str()] {
        assert!(valid_mail_host(ok), "{ok:?}");
    }
    for bad in ["", "-", "-a", "A", "Studio", "a_b", "a.b", "a b", "a/b", "é", "studio\n", over.as_str()] {
        assert!(!valid_mail_host(bad), "{bad:?}");
    }
}

#[test]
fn valid_sync_branch_edges() {
    let max = format!("zygo/{}", "a".repeat(32));
    let over = format!("zygo/{}", "a".repeat(33));
    for ok in ["zygo/mail", "zygo/a", "zygo/0", "zygo/a-", max.as_str()] {
        assert!(valid_sync_branch(ok), "{ok:?}");
    }
    for bad in [
        "main",
        "zygo",
        "zygo/",
        "zygo/-a",
        "zygo/Mail",
        "Zygo/mail",
        "zygo//mail",
        "zygo/mail/x",
        "refs/heads/zygo/mail",
        "zygo/mail ",
        " zygo/mail",
        over.as_str(),
    ] {
        assert!(!valid_sync_branch(bad), "{bad:?}");
    }
}

#[test]
fn check_refuses_forms_at_the_edges() {
    let user = "[mail]\nhost = \"a\"\n[mail.workspace.zygo]\nsync = \"main\"\n";
    assert_eq!(violations(user), [format!("Error mail.workspace.zygo.sync: {SYNC_FORM}")]);
    let (max, over) = ("a".repeat(32), "a".repeat(33));
    for (v, ok) in [("a", true), (max.as_str(), true), ("-a", false), (over.as_str(), false), ("A", false)] {
        let want = |path: &str| if ok { Vec::<String>::new() } else { vec![format!("Error {path}: {HOST_FORM}")] };
        assert_eq!(violations(&format!("[mail]\nhost = \"{v}\"\n")), want("mail.host"), "{v:?}");
        let ws = format!("[mail]\nhost = \"a\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\nhost = \"{v}\"\n");
        assert_eq!(violations(&ws), want("mail.workspace.zygo.host"), "{v:?}");
        let br = format!("[mail]\nhost = \"a\"\n[mail.workspace.zygo]\nsync = \"zygo/{v}\"\n");
        let want_br: Vec<String> = if ok { vec![] } else { vec![format!("Error mail.workspace.zygo.sync: {SYNC_FORM}")] };
        assert_eq!(violations(&br), want_br, "{v:?}");
    }
    // no message echoes a value
    let odd = "[mail]\nhost = \"a\"\n[mail.workspace.my-ws]\nsync = \"zygo/Bad-Branch\"\nhost = \"Bad-Host\"\n";
    let v = violations(odd);
    assert_eq!(v, [format!("Error mail.workspace.my-ws.sync: {SYNC_FORM}"), format!("Error mail.workspace.my-ws.host: {HOST_FORM}")]);
    assert!(v.iter().all(|l| !l.contains("Bad-")), "{v:?}");
    // the table key is a W§5 workspace name; the path quotes a key that is not bare
    let max = "a".repeat(32);
    for ok in ["a", "0", "-", "my-ws", max.as_str()] {
        assert_eq!(violations(&format!("[mail.workspace.\"{ok}\"]\nremote = \"up\"\n")), Vec::<String>::new(), "{ok:?}");
    }
    for (bad, path) in [("", "\"\""), ("My WS", "\"My WS\""), ("a.b", "\"a.b\""), ("a_b", "a_b"), (over.as_str(), over.as_str())] {
        assert_eq!(
            violations(&format!("[mail.workspace.\"{bad}\"]\nremote = \"up\"\n")),
            [format!("Error mail.workspace.{path}: {NAME_FORM}")],
            "{bad:?}"
        );
    }
}

#[test]
fn check_names_mail_host_when_sync_has_no_host() {
    let user = "[mail.workspace.zygo]\nsync = \"zygo/mail\"\n";
    assert_eq!(violations(user), [format!("Error mail.host: {NO_HOST}")]);
    // one line for any number of workspaces with no host
    let two =
        "[mail.workspace.a]\nsync = \"zygo/mail\"\n[mail.workspace.b]\nsync = \"zygo/mail\"\nhost = \"b\"\n[mail.workspace.c]\nsync = \"zygo/x\"\n";
    assert_eq!(violations(two), [format!("Error mail.host: {NO_HOST}")]);
    // the form error comes first, then the host line
    assert_eq!(
        violations("[mail.workspace.zygo]\nsync = \"main\"\n"),
        [format!("Error mail.workspace.zygo.sync: {SYNC_FORM}"), format!("Error mail.host: {NO_HOST}")]
    );
    // a workspace host alone is enough; no sync needs no host
    assert_eq!(violations("[mail.workspace.zygo]\nsync = \"zygo/mail\"\nhost = \"b\"\n"), Vec::<String>::new());
    assert_eq!(violations("[mail.workspace.zygo]\nremote = \"up\"\n"), Vec::<String>::new());
    assert_eq!(violations("[mail]\nhost = \"a\"\n"), Vec::<String>::new());
}

#[test]
fn a_bad_mail_host_is_one_violation_whatever_the_workspace_host() {
    // a bad [mail] host with no workspace host
    let bad = "[mail]\nhost = \"-a\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\n";
    assert_eq!(violations(bad), [format!("Error mail.host: {HOST_FORM}")]);
    // a good workspace host wins over a bad [mail] host (the check still reports mail.host)
    let ok = "[mail]\nhost = \"-a\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\nhost = \"b\"\n";
    assert_eq!(violations(ok), [format!("Error mail.host: {HOST_FORM}")]);
}

#[test]
fn sync_gap_forms() {
    for gap in ["0s", "60s", "5m", "2h"] {
        assert_eq!(violations(&on(gap)), Vec::<String>::new(), "{gap}");
    }
    for gap in ["1d", "60", "", "1w", "-1s", "1.5m", "60S", "s"] {
        assert_eq!(violations(&on(gap)), [format!("Error mail.sync_gap: {GAP_FORM}")], "{gap}");
    }
}

#[test]
fn team_layer_drops_mail_sync_keys() {
    assert!(layers::USER_ONLY.contains(&"mail"));
    let team = "[mail]\nhost = \"t\"\nsync_gap = \"1s\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\n";
    let m = load(&ctx("", Some(team), None).c).unwrap();
    assert_eq!(m.warnings, [MAIL_TEAM]);
    assert_eq!(m.config.mail, MailConfig::default());
    // the user's opt-in holds in a team session
    let user = "[mail]\nhost = \"a\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\n";
    let m = load(&ctx(user, Some(team), None).c).unwrap();
    assert_eq!(m.warnings, [MAIL_TEAM]);
    assert_eq!((m.config.mail.host.as_deref(), m.config.mail.sync_gap.as_str()), (Some("a"), "60s"));
    assert_eq!(m.config.mail.workspace["zygo"].sync.as_deref(), Some("zygo/mail"));
}

#[test]
fn repo_file_drops_mail_sync_keys() {
    let repo = "version = 1\n[mail]\nhost = \"r\"\nsync_gap = \"1s\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\n";
    let m = with_repo_file("", repo);
    assert_eq!(m.warnings, [MAIL_REPO]);
    assert_eq!(m.config.mail, MailConfig::default());
}

#[test]
fn wrong_type_in_a_workspace_table_stops_the_load() {
    let e = load(&ctx("[mail.workspace.zygo]\nsync = 4242\n", None, None).c).unwrap_err();
    match &e {
        ConfigError::Parse { layer, message, .. } => {
            assert_eq!((*layer, message.as_str()), ("user", "mail.workspace.zygo.sync at line 2: expected a string, found an integer"))
        }
        other => panic!("{other:?}"),
    }
    let text = e.to_string();
    assert!(!text.contains('\n') && !text.contains("4242"), "{text}");
}

#[test]
fn repo_file_cannot_change_the_user_opt_in() {
    let user = "[mail]\nhost = \"a\"\nsync_gap = \"5m\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\n";
    let repo = "version = 1\n[mail]\nhost = \"r\"\nsync_gap = \"1s\"\n";
    let m = with_repo_file(user, repo);
    assert_eq!(m.warnings, [MAIL_REPO]);
    assert_eq!((m.config.mail.host.as_deref(), m.config.mail.sync_gap.as_str()), (Some("a"), "5m"));
    assert_eq!((m.source_of("mail.host"), m.source_of("mail.sync_gap")), (Layer::User, Layer::User));
    let w = &m.config.mail.workspace["zygo"];
    assert_eq!((w.sync.as_deref(), w.remote.as_deref(), w.host.as_deref()), (Some("zygo/mail"), None, None));
}
