//! The "Other machines" clause of session text item 8 (mail sync design S§10.4, S§19 #27 session text part;
//! M§8a item 1). The cache is written with `write_cache`; no test runs git or the sync child.
mod common {
    pub mod mail_plugin;
}

use zygo_core::Agent;
use zygo_hooks::mail;
use zygo_workspace::state::{MemberRecord, Workspace};

const MAIL_TAIL: &str = "Send with mail_send (to a name, or `all`); read with mail_read; mail_list shows unread mail and the current members. zygo tells you when mail arrives: before your turn ends, at your next prompt, or with a wake line. Do not poll or wait for mail: end your turn, and you will be woken.";
const ONE: &str = "Other machines: bob@b; mail them by the full address.";
const ID: &str = "0123456789abcdef";
const KEY: &str = "kaaaaaaaa";

fn addrs(n: usize) -> Vec<String> {
    (0..n).map(|i| format!("m{i}@b")).collect()
}
fn first64(a: &[String]) -> String {
    a[..64].join(", ")
}
/// Item 8 of the member `elena` alone in `app`, with `clause` after the member list.
fn item(clause: Option<&str>) -> String {
    let c = clause.map_or(String::new(), |c| format!("{c} "));
    format!("Workspace mail: you are `elena` in workspace `app`. Members: `elena`. {c}{MAIL_TAIL}")
}

#[test] // S§10.4
fn other_machines_lists_each_address_then_the_rule() {
    assert_eq!(mail::other_machines(&["bob@b".to_string()]).as_deref(), Some(ONE));
    assert_eq!(
        mail::other_machines(&["bob@b".to_string(), "eve@c".to_string()]).as_deref(),
        Some("Other machines: bob@b, eve@c; mail them by the full address.")
    );
}

#[test] // S§10.4: at most 64 addresses, then `and <n> more; mail_list lists all`
fn other_machines_holds_at_most_64_addresses() {
    let a = addrs(65);
    assert_eq!(
        mail::other_machines(&a),
        Some(format!("Other machines: {}, and 1 more; mail_list lists all; mail them by the full address.", first64(&a)))
    );
    assert!(!mail::other_machines(&a).unwrap().contains("m64@b"));
    assert_eq!(mail::other_machines(&a[..64]), Some(format!("Other machines: {}; mail them by the full address.", first64(&a))));
    let a = addrs(300);
    assert_eq!(
        mail::other_machines(&a),
        Some(format!("Other machines: {}, and 236 more; mail_list lists all; mail them by the full address.", first64(&a)))
    );
}

#[test] // S§10.4: each address once, first occurrence kept; the cap and `<n>` count distinct addresses
fn other_machines_names_each_address_once() {
    assert_eq!(mail::other_machines(&["bob@b".to_string(), "bob@b".to_string()]).as_deref(), Some(ONE));
    let mut a = addrs(65);
    a.insert(1, "m0@b".to_string());
    let d = addrs(65);
    assert_eq!(
        mail::other_machines(&a),
        Some(format!("Other machines: {}, and 1 more; mail_list lists all; mail them by the full address.", first64(&d)))
    );
}

#[test] // S§10.4: only when the member cache is not empty
fn other_machines_is_none_for_no_address() {
    assert_eq!(mail::other_machines(&[]), None);
}

#[test] // S§10.4: the clause comes after the member list; M§8a: no addresses give today's item
fn session_item_with_puts_the_clause_after_the_member_list() {
    let mut ws = Workspace::new(ID);
    ws.name = "app".into();
    ws.members.insert(KEY.into(), MemberRecord { name: Some("elena".into()), ..MemberRecord::new("claude-code".parse::<Agent>().unwrap()) });
    assert_eq!(mail::session_item_with(&ws, KEY, &["bob@b".to_string()]), Some(item(Some(ONE))));
    assert_eq!(mail::session_item_with(&ws, KEY, &[]), Some(item(None)));
    assert_eq!(mail::session_item_with(&ws, KEY, &[]), mail::session_item(&ws, KEY));
    assert_eq!(mail::session_item_with(&ws, "kbbbbbbbb", &["bob@b".to_string()]), None);
}

/// Item 8 at `SessionStart` from `mail/sync/members.json` (S§7.3, S§10.4, S§19 #27). Workspaces need tmux (OP5).
#[cfg(unix)]
mod at_session_start {
    use super::*;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use crate::common::mail_plugin::{self as mp, Out, Starts};
    use serde_json::{json, Value};
    use tempfile::TempDir;
    use zygo_core::paths::Paths;
    use zygo_core::session_dir::SessionDir;
    use zygo_core::session_view::{Member, SessionView, ViewWorkspace};
    use zygo_hooks::mail_sync::{write_cache, write_last_start, MemberCache, SyncPaths};
    use zygo_hooks::workspace;
    use zygo_workspace::mail::mail_dir;
    use zygo_workspace::state::{Phase, Store};

    const SID: &str = "01JTESTSESSIONAAAAAAAAAAAA";
    const S5: Duration = Duration::from_secs(5);
    /// Sync on for the workspace `app`.
    const ON: &str = "[mail]\nhost = \"studio\"\n\n[mail.workspace.app]\nsync = \"zygo/mail\"\n";
    /// Mail on, sync off.
    const OFF: &str = "[mail]\nhost = \"studio\"\n";

    /// `data_dir` = `<p>/data` is not under `$HOME`, so the state folder is `<p>/data/state`.
    fn paths(p: &Path) -> Paths {
        Paths {
            config_file: p.join("config.toml"),
            cache_dir: p.join("cache"),
            data_dir: p.join("data"),
            sessions_dir: p.join("cache/sessions"),
            marketplaces_dir: p.join("cache/marketplaces"),
            plugin_store: p.join("data/plugins"),
            approvals_file: p.join("data/approvals.toml"),
            usage_db: p.join("data/usage.db"),
        }
    }

    struct Fx {
        _t: TempDir,
        agent: Agent,
        paths: Paths,
        dir: SessionDir,
        zygo: PathBuf,
    }

    /// The member `KEY` named `elena`, alone in the workspace `app` (`ID`), phase `up`, whose record belongs to the
    /// session `SID`; the view has mail on; `config` is the user config; the session has the plugin `zygo-mail`.
    fn fx(agent: Agent, config: &str) -> Fx {
        fx_with(agent, config, true)
    }

    /// [`fx`] with `plugin` false: the session has no plugin.
    fn fx_with(agent: Agent, config: &str, plugin: bool) -> Fx {
        let t = TempDir::new().unwrap();
        let paths = paths(t.path());
        let dir = SessionDir::new(paths.sessions_dir.join(SID));
        dir.create().unwrap();
        let marker = ViewWorkspace { member: Member { ws_id: ID.into(), pane: KEY.into(), ..Default::default() }, ..Default::default() };
        SessionView { session: SID.into(), agent, main_role: "lead".into(), workspace: Some(marker), mail: true, ..Default::default() }
            .save(&dir)
            .unwrap();
        let mut rec = MemberRecord::new(agent);
        rec.zygo_session = Some(SID.into());
        rec.state = zygo_workspace::state::MemberState::Running;
        rec.name = Some("elena".into());
        let root = t.path().to_path_buf();
        Store::open(&paths, ID)
            .update(S5, &mut |w| {
                w.name = "app".into();
                w.tmux_session = "zygo-app".into();
                w.common_dir = root.join("app/.git");
                w.main_root = root.join("app");
                w.loadout = "solo".into();
                w.phase = Phase::Up;
                w.members.insert(KEY.into(), rec.clone());
                Ok(())
            })
            .unwrap();
        fs::write(&paths.config_file, config).unwrap();
        let zygo = t.path().join("missing");
        if plugin {
            mp::save(&dir);
        }
        Fx { _t: t, agent, paths, dir, zygo }
    }

    /// Writes the member cache of `f` with `hosts`.
    fn cache(f: &Fx, hosts: &[(&str, &[&str])]) {
        let c = MemberCache { hosts: hosts.iter().map(|(h, ns)| (h.to_string(), ns.iter().map(|n| n.to_string()).collect())).collect() };
        write_cache(&SyncPaths::new(&f.paths, ID).unwrap(), &c).unwrap();
    }

    /// The clock of the plugin in these tests.
    const NOW: u64 = 1_800_000_000;

    /// The member part of `SessionStart` with the session text `TEXT`: `additionalContext` of the stdout JSON for
    /// Claude Code, the result for OpenCode. `starts` sees each sync child that the plugin starts, and how much
    /// output was written at that moment.
    fn text_with(f: &Fx, starts: &Starts, out: &mut Out) -> String {
        let view = SessionView::load(&f.dir).unwrap();
        let r = workspace::session_start_with_sync(
            &json!({}),
            &f.dir,
            &view,
            &f.paths,
            &f.zygo,
            out,
            "TEXT",
            Some(starts.seam()),
            Some(mp::clock_at(NOW)),
        )
        .unwrap();
        match f.agent {
            k if k == "claude-code".parse::<Agent>().unwrap() => {
                let v: Value = serde_json::from_slice(&out.bytes()).unwrap();
                v["hookSpecificOutput"]["additionalContext"].as_str().unwrap().to_string()
            }
            _ => r.unwrap(),
        }
    }

    fn text(f: &Fx) -> String {
        let mut out = Out::default();
        text_with(f, &Starts::new(&out, false), &mut out)
    }

    #[test] // S§19 #27, S§10.4: sync on and `b`'s registry with `bob` in the cache
    fn item_8_names_bob_at_b_after_the_member_list() {
        for agent in ["claude-code".parse::<Agent>().unwrap(), "opencode".parse::<Agent>().unwrap()] {
            let f = fx(agent, ON);
            cache(&f, &[("b", &["bob"])]);
            assert_eq!(text(&f), format!("TEXT\n\n{}", item(Some(ONE))), "{agent:?}");
        }
    }

    #[test] // S§10.4: 64 addresses, then `and 1 more; mail_list lists all`
    fn item_8_holds_64_of_65_addresses() {
        let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
        let names: Vec<String> = (0..65).map(|i| format!("m{i}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        cache(&f, &[("b", &refs)]);
        let c = format!("Other machines: {}, and 1 more; mail_list lists all; mail them by the full address.", first64(&addrs(65)));
        assert_eq!(text(&f), format!("TEXT\n\n{}", item(Some(&c))));
    }

    #[test] // S§10.4: sync off, no cache or an empty cache add nothing
    fn no_clause_with_sync_off_or_an_empty_cache() {
        let off = fx("claude-code".parse::<Agent>().unwrap(), OFF);
        cache(&off, &[("b", &["bob"])]);
        assert_eq!(text(&off), format!("TEXT\n\n{}", item(None)));
        let none = fx("claude-code".parse::<Agent>().unwrap(), ON);
        assert_eq!(text(&none), format!("TEXT\n\n{}", item(None)));
        let empty = fx("claude-code".parse::<Agent>().unwrap(), ON);
        cache(&empty, &[]);
        assert_eq!(text(&empty), format!("TEXT\n\n{}", item(None)));
    }

    #[test] // S§10.4: a registry with `bob` twice for `b` gives `bob@b` once
    fn item_8_names_a_duplicate_address_once() {
        let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
        cache(&f, &[("b", &["bob", "bob"])]);
        assert_eq!(text(&f), format!("TEXT\n\n{}", item(Some(ONE))));
    }

    #[test] // M§8a: a config that does not load gives no clause and no extra line
    fn no_clause_with_a_config_that_does_not_load() {
        let f = fx("claude-code".parse::<Agent>().unwrap(), "[mail\nhost = ");
        cache(&f, &[("b", &["bob"])]);
        assert_eq!(text(&f), format!("TEXT\n\n{}", item(None)));
    }

    #[test] // M§8a, S§11: sync on for another workspace gives no clause in `app`
    fn no_clause_with_sync_on_for_another_workspace() {
        let f = fx("claude-code".parse::<Agent>().unwrap(), "[mail]\nhost = \"studio\"\n\n[mail.workspace.other]\nsync = \"zygo/mail\"\n");
        cache(&f, &[("b", &["bob"])]);
        assert_eq!(text(&f), format!("TEXT\n\n{}", item(None)));
    }

    #[test] // S§10.4, M§8a, M-C2: addresses only, no message text
    fn the_clause_holds_addresses_only() {
        let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
        cache(&f, &[("b", &["bob"])]);
        let new = mail_dir(&f.paths, ID).join(KEY).join("new");
        fs::create_dir_all(&new).unwrap();
        fs::write(new.join(format!("01J{:023}.json", 0)), r#"{"from":"bob@b","subject":"s-private","body":"b-private"}"#).unwrap();
        let got = text(&f);
        assert_eq!(got, format!("TEXT\n\n{}\n\nzygo: 1 new messages; read them with mail_read", item(Some(ONE))));
        assert!(!got.contains("private"), "{got}");
    }
    #[test] // S§10.4, D64: a session with no plugin names no address
    fn no_clause_without_the_plugin() {
        let f = fx_with("claude-code".parse::<Agent>().unwrap(), ON, false);
        cache(&f, &[("b", &["bob"])]);
        assert_eq!(text(&f), format!("TEXT\n\n{}", item(None)));
    }

    #[test] // D64: the plugin of that name from another marketplace is not the plugin
    fn no_clause_with_a_same_named_plugin_of_another_marketplace() {
        let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
        cache(&f, &[("b", &["bob"])]);
        let mut set = zygo_core::plugin_set::ActiveSet::load(&f.dir).unwrap();
        set.plugins.iter_mut().for_each(|p| p.marketplace = "aaa".into());
        set.save(&f.dir).unwrap();
        let mut out = Out::default();
        let starts = Starts::new(&out, false);
        assert_eq!(text_with(&f, &starts, &mut out), format!("TEXT\n\n{}", item(None)));
        assert_eq!(starts.count(), 0);
    }

    #[test] // S§8.1 row 2, S-C1: the sync child starts after the output is written, by the gap
    fn the_sync_child_starts_after_the_output_and_holds_the_gap() {
        let f = fx("claude-code".parse::<Agent>().unwrap(), ON);
        let mut out = Out::default();
        let starts = Starts::new(&out, false);
        let first = text_with(&f, &starts, &mut out);
        assert_eq!(first, format!("TEXT\n\n{}", item(None)));
        let started = starts.started.lock().unwrap().clone();
        assert_eq!(started.len(), 1);
        assert_eq!(started[0].0, ID);
        assert!(started[0].1 > 0 && started[0].1 == out.bytes().len(), "the child starts after the whole output: {started:?}");
        // Inside the gap (60 s) of the start that the plugin wrote: no second child.
        let sp = SyncPaths::new(&f.paths, ID).unwrap();
        assert_eq!(zygo_hooks::mail_sync::read_last_start(&sp), Some(NOW));
        let mut out2 = Out::default();
        let again = Starts::new(&out2, false);
        text_with(&f, &again, &mut out2);
        assert_eq!(again.count(), 0);
        // After the gap.
        write_last_start(&sp, NOW - 61).unwrap();
        let mut out3 = Out::default();
        let later = Starts::new(&out3, false);
        text_with(&f, &later, &mut out3);
        assert_eq!(later.count(), 1);
    }

    #[test] // S§8.1 row 2: no child with sync off, with no plugin, for a subagent or for OpenCode (per request)
    fn no_sync_child_with_sync_off_no_plugin_or_opencode() {
        for (agent, config, plugin) in [("claude-code", OFF, true), ("claude-code", ON, false), ("opencode", ON, true)] {
            let f = fx_with(agent.parse::<Agent>().unwrap(), config, plugin);
            let mut out = Out::default();
            let starts = Starts::new(&out, false);
            text_with(&f, &starts, &mut out);
            assert_eq!(starts.count(), 0, "{agent} {config:?} {plugin}");
        }
    }
}
