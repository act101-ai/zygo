//! The config checks `limits-members`, `mail` and `loadouts` of the plugin (PH-23): the rules and texts of the core
//! (`crates/zygo-config/tests/check_table.rs`, `loadout_slice.rs`, `loadout_gate.rs`, `mail_sync_config.rs`), on the
//! sections as `core-config.section` gives them.

use zygo_workspace::zc::check::{check, valid_slice, RepositoryLoadout, Severity, Violation, NAMES, PASSTHROUGH_REMOVED, SLICE_RULE};
use zygo_workspace::zc::Config;

/// The config of the merged TOML text `text`, read section by section as the component reads it.
fn cfg(text: &str) -> Config {
    let value: toml::Table = toml::from_str(text).unwrap();
    Config::from_sections(&|name| Ok(value.get(name).map(|v| toml::to_string(v.as_table().unwrap()).unwrap()))).unwrap()
}

/// Every violation of the three checks, in `order::CONFIG` order.
fn all(text: &str, r: RepositoryLoadout) -> Vec<Violation> {
    let c = cfg(text);
    NAMES.iter().flat_map(|n| check(n, &c, r)).collect()
}

fn paths(text: &str) -> Vec<(Severity, String)> {
    all(text, RepositoryLoadout::NotAdded).into_iter().map(|v| (v.severity, v.path)).collect()
}

/// The faults of `check_table.rs` that are of these checks, each at the path of its pair, in check order.
#[test]
fn each_check_gives_its_fault_in_check_order() {
    let faults = "[limits]\nmax_members = 0\n[mail]\nhost = \"BAD HOST\"\n[workspace]\ndefault_loadout = \"nope\"\n";
    assert_eq!(
        paths(faults),
        [
            (Severity::Error, "limits.max_members".to_string()),
            (Severity::Error, "mail.host".to_string()),
            (Severity::Error, "workspace.default_loadout".to_string())
        ]
    );
    assert_eq!(all("", RepositoryLoadout::NotAdded), []);
    assert_eq!(check("roles", &cfg(faults), RepositoryLoadout::NotAdded), []);
}

#[test]
fn max_members_is_1_to_32() {
    for (n, bad) in [(0, true), (1, false), (32, false), (33, true)] {
        let v = all(&format!("[limits]\nmax_members = {n}\n"), RepositoryLoadout::NotAdded);
        assert_eq!(v.iter().any(|v| v.to_string() == "limits.max_members: must be 1-32"), bad, "{n}");
    }
}

/// FX-29: `default_loadout = "repository"` with no user table follows the workspace-files read.
#[test]
fn default_loadout_repository_follows_the_read() {
    let text = "[workspace]\ndefault_loadout = \"repository\"\n";
    assert_eq!(all(text, RepositoryLoadout::Added), []);
    let not_read = all(text, RepositoryLoadout::NotRead);
    assert_eq!(not_read.len(), 1);
    assert_eq!((not_read[0].severity, not_read[0].path.as_str()), (Severity::Warning, "workspace.default_loadout"));
    assert!(not_read[0].message.starts_with("no workspace files were read here"), "{}", not_read[0].message);
    assert_eq!(all(text, RepositoryLoadout::NotAdded)[0].to_string(), "workspace.default_loadout: unknown loadout");
    assert_eq!(
        all("[workspace]\npool = \"rel/x\"\n", RepositoryLoadout::NotAdded)[0].to_string(),
        "workspace.pool: must be absolute after ~ expansion"
    );
    assert_eq!(all("[workspace]\npool = \"~/x\"\n", RepositoryLoadout::NotAdded), []);
}

fn team(slice: Option<&str>) -> String {
    let line = slice.map(|s| format!("slice = {}\n", toml::Value::String(s.into()))).unwrap_or_default();
    format!("[loadout.team]\n{line}[[loadout.team.window]]\n[[loadout.team.window.pane]]\nkind = \"claude-code\"\n")
}

#[test]
fn slice_config_check_error_path_is_loadout_name_slice() {
    let error = |path: &str| Violation { severity: Severity::Error, path: path.into(), message: SLICE_RULE.into() };
    for v in ["", ".slice", "a", "a.service", "a--b.slice", "-a.slice", "a b.slice", "a/b.slice", "../x.slice"] {
        assert_eq!(all(&team(Some(v)), RepositoryLoadout::NotAdded), [error("loadout.team.slice")], "{v:?}");
    }
    for v in ["capped.slice", "a-b.slice", "user_1.slice", "A9.slice"] {
        assert_eq!(all(&team(Some(v)), RepositoryLoadout::NotAdded), [], "{v:?}");
    }
    assert_eq!(all(&team(None), RepositoryLoadout::NotAdded), []);
    let dotted = team(Some("a b")).replace("loadout.team", "loadout.\"a.b\"");
    assert_eq!(all(&dotted, RepositoryLoadout::NotAdded), [error("loadout.\"a.b\".slice")]);
    let of = |n: usize| format!("{}.slice", "a".repeat(n - ".slice".len()));
    assert!(valid_slice(&of(64)) && !valid_slice(&of(65)));
}

fn pane(kind: &str, line: &str) -> String {
    format!("[loadout.mine]\n[[loadout.mine.window]]\n[[loadout.mine.window.pane]]\nkind = \"{kind}\"\n{line}\n")
}

/// A§5.8, D5: the removed key `passthrough` is an error that names the pin form.
#[test]
fn a_pane_key_passthrough_is_a_check_error_with_the_pin_form() {
    let want =
        vec![Violation { severity: Severity::Error, path: "loadout.mine.window[0].pane[0].passthrough".into(), message: PASSTHROUGH_REMOVED.into() }];
    for (kind, line) in [("claude-code", "passthrough = true"), ("claude-code", "passthrough = false"), ("opencode", "passthrough = true")] {
        assert_eq!(all(&pane(kind, line), RepositoryLoadout::NotAdded), want, "{kind} {line}");
    }
    assert_eq!(all(&pane("claude-code", ""), RepositoryLoadout::NotAdded), []);
}

#[test]
fn the_pane_rules_keep_the_core_texts() {
    let one = |kind: &str, line: &str| all(&pane(kind, line), RepositoryLoadout::NotAdded).into_iter().map(|v| v.to_string()).collect::<Vec<_>>();
    assert_eq!(one("emacs", ""), ["loadout.mine.window[0].pane[0].kind: must be \"agy\", \"claude-code\", \"opencode\" or \"shell\""]);
    assert_eq!(one("shell", ""), Vec::<String>::new());
    assert_eq!(one("opencode", "config_dir = \"/x\""), ["loadout.mine.window[0].pane[0].config_dir: only with kind = \"claude-code\""]);
    assert_eq!(one("opencode", "pool = true"), ["loadout.mine.window[0].pane[0].pool: only with kind = \"claude-code\""]);
    assert_eq!(one("claude-code", "pool = true\nconfig_dir = \"/x\""), ["loadout.mine.window[0].pane[0].pool: not with config_dir"]);
    assert_eq!(one("shell", "job = \"worker\""), ["loadout.mine.window[0].pane[0].job: only with kind = \"agy\", \"claude-code\" or \"opencode\""]);
    assert_eq!(one("claude-code", "job = \"boss\""), ["loadout.mine.window[0].pane[0].job: must be \"orchestrator\" or \"worker\""]);
    assert_eq!(one("claude-code", "profile = \"p\""), ["loadout.mine.window[0].pane[0].profile: unknown profile"]);
    assert_eq!(all(&format!("[profile.p]\n{}", pane("claude-code", "profile = \"p\"")), RepositoryLoadout::NotAdded), []);
    assert_eq!(one("shell", "name = \"a\""), ["loadout.mine.window[0].pane[0].name: only with kind = \"agy\", \"claude-code\" or \"opencode\""]);
    assert_eq!(one("claude-code", "name = \"zygo\""), ["loadout.mine.window[0].pane[0].name: is reserved"]);
    assert_eq!(one("claude-code", "name = \"kabcdefgh\""), ["loadout.mine.window[0].pane[0].name: is reserved"]);
    assert_eq!(one("claude-code", "name = \"A\""), ["loadout.mine.window[0].pane[0].name: must be 1-32 of [a-z0-9-], starting with a letter"]);
    let two = "[loadout.mine]\n[[loadout.mine.window]]\n[[loadout.mine.window.pane]]\nkind = \"claude-code\"\nname = \"a\"\njob = \"orchestrator\"\n[[loadout.mine.window.pane]]\nkind = \"claude-code\"\nname = \"a\"\njob = \"orchestrator\"\n";
    let found: Vec<String> = all(two, RepositoryLoadout::NotAdded).into_iter().map(|v| v.to_string()).collect();
    assert_eq!(
        found,
        [
            "loadout.mine.window[0].pane[1].job: only one orchestrator per loadout",
            "loadout.mine.window[0].pane[1].name: is used by another pane in the loadout"
        ]
    );
    let empty = all("[loadout.e]\n[[loadout.f.window]]\n", RepositoryLoadout::NotAdded).into_iter().map(|v| v.to_string()).collect::<Vec<_>>();
    assert_eq!(empty, ["loadout.e: must have at least one window", "loadout.f.window[0]: must have at least one pane"]);
}

#[test]
fn mail_rules_keep_the_core_texts() {
    let found = |text: &str| all(text, RepositoryLoadout::NotAdded).into_iter().map(|v| format!("{:?} {v}", v.severity)).collect::<Vec<_>>();
    assert_eq!(
        found("[mail]\nhost = \"studio\"\nsync_gap = \"60s\"\n[mail.workspace.zygo]\nsync = \"zygo/mail\"\nhost = \"studio-2\"\n"),
        Vec::<String>::new()
    );
    assert_eq!(
        found("[mail]\nkeep = \"1w\"\nwake_gap = \"x\"\n"),
        ["Error mail.keep: must be <n>s, <n>m, <n>h or <n>d", "Error mail.wake_gap: must be <n>s, <n>m, <n>h or <n>d"]
    );
    assert_eq!(found("[mail]\nsync_gap = \"1d\"\n"), ["Error mail.sync_gap: must be <n>s, <n>m or <n>h"]);
    assert_eq!(
        found("[mail.workspace.\"Bad\"]\nsync = \"main\"\nhost = \"A\"\n"),
        [
            "Error mail.workspace.Bad: must match ^[a-z0-9-]{1,32}$",
            "Error mail.workspace.Bad.sync: must match ^zygo/[a-z0-9][a-z0-9-]{0,31}$",
            "Error mail.workspace.Bad.host: must match ^[a-z0-9][a-z0-9-]{0,31}$"
        ]
    );
    assert_eq!(
        found("[mail.workspace.zygo]\nsync = \"zygo/mail\"\n"),
        ["Error mail.host: set [mail] host to turn on mail sync; zygo does not publish the system host name"]
    );
}

/// The host frame of a violation (`crates/zygo/src/cmd/plugin_verbs.rs` `violation`).
#[test]
fn the_frame_is_severity_path_and_message() {
    let v = Violation { severity: Severity::Warning, path: "workspace.default_loadout".into(), message: "m".into() };
    assert_eq!(v.frame(), "\nwarning\tworkspace.default_loadout\tm");
}
