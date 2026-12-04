use std::path::{Path, PathBuf};

use zygo_workspace::pool::*;

const DEFAULT_SET: [&str; 5] = ["orchestrator", "worker-1", "worker-2", "worker-3", "worker-4"];

fn names(n: &[&str]) -> Vec<Option<String>> {
    n.iter().map(|s| Some(s.to_string())).collect()
}

/// A pool with directories `a` and `b`, a file `c` and a directory `.x`.
fn pool_ab() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for s in ["a", "b", ".x"] {
        std::fs::create_dir(d.path().join(s)).unwrap();
    }
    std::fs::write(d.path().join("c"), "").unwrap();
    d
}

#[test]
fn list_keeps_visible_directories_in_name_order() {
    let d = pool_ab();
    assert_eq!(list(d.path()).unwrap(), vec![d.path().join("a"), d.path().join("b")]);
}

#[test]
fn list_refuses_a_missing_path_a_file_and_no_subdirectory() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(list(&d.path().join("missing")), Err("not a directory".into()));
    std::fs::write(d.path().join("f"), "").unwrap();
    assert_eq!(list(&d.path().join("f")), Err("not a directory".into()));
    std::fs::create_dir(d.path().join(".hidden")).unwrap();
    assert_eq!(list(d.path()), Err("no subdirectory".into())); // holds only a file and a dot directory
}

#[test]
fn expand_follows_the_config_dir_tilde_rule() {
    let h = tempfile::tempdir().unwrap();
    assert_eq!(expand("~", Some(h.path())), Ok(h.path().to_path_buf()));
    assert_eq!(expand("~/", Some(h.path())), Ok(h.path().to_path_buf()));
    assert_eq!(expand("~/.claude-interns", Some(h.path())), Ok(h.path().join(".claude-interns")));
    let abs = h.path().to_string_lossy().into_owned();
    assert_eq!(expand(&abs, None), Ok(PathBuf::from(&abs)));
    assert_eq!(expand("~/x", None), Err("no home directory".into()));
    assert_eq!(tilde("rel", Some(h.path())), None);
}

#[test]
fn expand_refuses_a_relative_path() {
    let h = tempfile::tempdir().unwrap();
    assert_eq!(expand("pool", Some(h.path())), Err("must be absolute after ~ expansion".into()));
    assert_eq!(expand("~x/pool", Some(h.path())), Err("must be absolute after ~ expansion".into()));
}

#[test]
fn default_set_on_two_directories_alternates() {
    let d = pool_ab();
    let dirs = list(d.path()).unwrap();
    let got: Vec<(&str, &Path)> = DEFAULT_SET.iter().zip(assign(&names(&DEFAULT_SET), dirs.len())).map(|(n, i)| (*n, dirs[i].as_path())).collect();
    let (a, b) = (d.path().join("a"), d.path().join("b"));
    assert_eq!(got, vec![("orchestrator", &*a), ("worker-1", &*b), ("worker-2", &*a), ("worker-3", &*b), ("worker-4", &*a)]);
}

#[test]
fn order_puts_named_panes_by_name_then_unnamed_in_pane_order() {
    let n = vec![Some("b".into()), None, Some("a".into()), None];
    assert_eq!(order(&n), vec![2, 0, 1, 3]);
    assert_eq!(assign(&n, 2), vec![1, 0, 0, 1]);
}

#[test]
fn shared_lines_name_each_shared_directory_once() {
    let (a, b) = (PathBuf::from("/p/a"), PathBuf::from("/p/b"));
    let dir_of: Vec<(String, PathBuf)> =
        [(0, &a), (1, &b), (2, &a), (3, &b), (4, &a)].iter().map(|(i, p)| (DEFAULT_SET[*i].to_string(), (*p).clone())).collect();
    assert_eq!(
        shared_lines(&dir_of),
        vec![
            format!("pool: {} is shared by orchestrator, worker-2, worker-4", a.display()),
            format!("pool: {} is shared by worker-1, worker-3", b.display()),
        ]
    );
    assert_eq!(shared_lines(&dir_of[..2]), Vec::<String>::new()); // k = n: nothing shared
}

/// R§18 item 13: unix only; Windows has no portable way to make a file unreadable to its owner.
#[cfg(unix)]
#[test]
fn mode_000_files_change_nothing() {
    use std::os::unix::fs::PermissionsExt;
    let d = pool_ab();
    for f in [d.path().join("a/.credentials.json"), d.path().join("a/settings.json"), d.path().join("z")] {
        std::fs::write(&f, "{}").unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o000)).unwrap();
    }
    assert_eq!(list(d.path()).unwrap(), vec![d.path().join("a"), d.path().join("b")]);
}

// Fix round 1.

#[test]
fn tilde_strips_every_leading_separator() {
    let h = tempfile::tempdir().unwrap();
    assert_eq!(tilde("~//x", Some(h.path())), Some(Ok(h.path().join("x"))));
    assert_eq!(tilde("~///", Some(h.path())), Some(Ok(h.path().to_path_buf())));
    assert_eq!(tilde("~/", Some(h.path())), Some(Ok(h.path().to_path_buf())));
    assert_eq!(tilde("~", None), Some(Err("no home directory".into())));
}

#[cfg(windows)]
#[test]
fn tilde_refuses_a_rest_with_a_prefix_or_root() {
    let h = tempfile::tempdir().unwrap();
    assert_eq!(tilde("~/\\x", Some(h.path())), Some(Ok(h.path().join("x"))));
    assert_eq!(tilde("~/C:\\x", Some(h.path())), Some(Err("must be absolute after ~ expansion".into())));
    assert_eq!(tilde("~/C:x", Some(h.path())), Some(Err("must be absolute after ~ expansion".into())));
}

#[test]
fn home_uses_an_absolute_variable_else_the_os_home() {
    let h = tempfile::tempdir().unwrap();
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    let abs = h.path().as_os_str().to_os_string();
    assert_eq!(home_in(|k| (k == var).then(|| abs.clone())), Some(h.path().to_path_buf()));
    assert_eq!(home_in(|k| (k == var).then(|| "rel".into())), std::env::home_dir());
    assert_eq!(home(), home_in(|k| std::env::var_os(k)));
}

#[test]
fn list_is_in_byte_order_of_name() {
    let d = tempfile::tempdir().unwrap();
    let want = ["10", "9", "Cap", "a", "\u{e9}"];
    for s in ["a", "\u{e9}", "Cap", "9", "10"] {
        std::fs::create_dir(d.path().join(s)).unwrap();
    }
    assert_eq!(list(d.path()).unwrap(), want.iter().map(|s| d.path().join(s)).collect::<Vec<_>>());
}

#[test]
fn shared_lines_escape_the_directory_and_the_names() {
    let p = PathBuf::from("/p/a\nb");
    let dir_of = vec![("w\u{1b}[31m".to_string(), p.clone()), ("w2".to_string(), p)];
    assert_eq!(shared_lines(&dir_of), vec!["pool: /p/a\\nb is shared by w\\u{1b}[31m, w2".to_string()]);
}

/// Restores a mode on drop, so the temp directory can be removed.
#[cfg(unix)]
struct Mode(PathBuf, u32);

#[cfg(unix)]
impl Drop for Mode {
    fn drop(&mut self) {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(self.1));
    }
}

#[cfg(unix)]
fn chmod(p: &Path, m: u32) -> Mode {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
    Mode(p.to_path_buf(), 0o755)
}

#[cfg(unix)]
#[test]
fn a_root_without_search_permission_is_not_readable() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("a")).unwrap();
    let _m = chmod(d.path(), 0o444);
    assert_eq!(list(d.path()), Err("not readable (PermissionDenied)".into()));
}

#[cfg(unix)]
#[test]
fn a_pool_under_a_mode_000_parent_is_not_readable() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("q/pool/a")).unwrap();
    let _m = chmod(&d.path().join("q"), 0o000);
    let r = list(&d.path().join("q/pool"));
    assert!(r.as_ref().is_err_and(|e| e.starts_with("not readable")), "{r:?}");
}

#[cfg(unix)]
#[test]
fn links_to_directories_are_followed_and_broken_links_skipped() {
    use std::os::unix::fs::symlink;
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    std::fs::create_dir(p.join("a")).unwrap();
    symlink(p.join("a"), p.join("l")).unwrap();
    symlink(p.join("nowhere"), p.join("dangling")).unwrap();
    symlink(p.join("loop1"), p.join("loop2")).unwrap();
    symlink(p.join("loop2"), p.join("loop1")).unwrap();
    std::fs::write(p.join("f"), "").unwrap();
    symlink(p.join("f"), p.join("g")).unwrap();
    assert_eq!(list(p).unwrap(), vec![p.join("a"), p.join("l")]);
}

#[cfg(unix)]
#[test]
fn two_links_to_one_directory_are_shared() {
    use std::os::unix::fs::symlink;
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir(d.path().join("a")).unwrap();
    symlink(d.path().join("a"), d.path().join("l")).unwrap();
    let dirs = list(d.path()).unwrap();
    let n = names(&["m1", "m2"]);
    let dir_of: Vec<(String, PathBuf)> = n.iter().zip(assign(&n, dirs.len())).map(|(m, i)| (m.clone().unwrap(), dirs[i].clone())).collect();
    assert_eq!(dir_of[1].1, d.path().join("l"));
    assert_eq!(shared_lines(&dir_of), vec![format!("pool: {} is shared by m1, m2", d.path().join("a").display())]);
}

// ---- AP-9: a pool member runs on its pins (auth providers design A§5.8, A-D29, D5) ----

/// The provider entries `anthropic` (`api-key`) and `claude` (`claude`), the model `opus` with both routes, the model
/// `gpt` with an `openai` route only, and the roles `lead` (`opus`), `plan` (`opus@anthropic`), `code` (`gpt`) and
/// `ghost` (a model that is not in the catalog).
fn pin_config() -> zygo_config::Config {
    use zygo_config::{Config, ModelRow, ProviderDef, ProviderKind, Role, Route};
    let mut c = Config::default();
    for (name, kind) in [("anthropic", ProviderKind::ApiKey), ("claude", ProviderKind::Claude), ("openai", ProviderKind::ApiKey)] {
        c.provider.insert(name.into(), ProviderDef { kind, ..ProviderDef::default() });
    }
    let route = |p: &str| Route { provider: p.into(), upstream_model: "u".into(), price_usd_per_mtok: None };
    c.catalog.0 = vec![
        ModelRow { id: "opus".into(), route: vec![route("anthropic"), route("claude")], ..ModelRow::default() },
        ModelRow { id: "gpt".into(), route: vec![route("openai")], ..ModelRow::default() },
    ];
    c.role.clear();
    for (role, model) in [("lead", "opus"), ("plan", "opus@anthropic"), ("code", "gpt"), ("ghost", "nowhere")] {
        c.role.insert(role.into(), Role { model: model.into(), ..Role::default() });
    }
    c
}

#[test] // A§5.8, A-D29: each role whose model has a `claude` route is pinned to `claude`; another role keeps its model
fn pool_pins_pin_each_role_with_a_claude_route_and_keep_the_others() {
    let pins = zygo_workspace::up::pool_pins(&pin_config());
    let want: std::collections::BTreeMap<String, String> =
        [("lead", "opus@claude"), ("plan", "opus@claude")].into_iter().map(|(r, m)| (r.to_string(), m.to_string())).collect();
    assert_eq!(pins, want);
    // A role on a model with no `claude` route, and a role on an unknown model, are not in the pins.
    assert!(!pins.contains_key("code") && !pins.contains_key("ghost"), "{pins:?}");
}

#[test] // A§5.8: the pins follow the kind of the route's provider entry, not the entry's name
fn pool_pins_follow_the_claude_kind() {
    let mut c = pin_config();
    let def = c.provider.remove("claude").unwrap();
    c.provider.insert("claude-work".into(), def);
    for m in &mut c.catalog.0 {
        for r in &mut m.route {
            if r.provider == "claude" {
                r.provider = "claude-work".into();
            }
        }
    }
    let pins = zygo_workspace::up::pool_pins(&c);
    assert_eq!(pins.get("lead").map(String::as_str), Some("opus@claude-work"));
    // No `claude` kind at all: no pin.
    c.provider.get_mut("claude-work").unwrap().kind = zygo_config::ProviderKind::ApiKey;
    assert!(zygo_workspace::up::pool_pins(&c).is_empty());
}

#[test] // D5: a saved launch that holds `passthrough = true` is read without error; the value is not used or written
fn a_saved_launch_with_passthrough_true_is_read_without_error() {
    use zygo_workspace::state::{Launch, MemberRecord};
    let old = serde_json::json!({"kind": "claude-code", "profile": "rust", "passthrough": true, "yolo": false,
        "config_dir": "/pool/a", "args": []});
    let l: Launch = serde_json::from_value(old.clone()).expect("an old saved launch reads");
    assert_eq!((l.profile.as_deref(), l.config_dir.as_deref(), l.pool), (Some("rust"), Some("/pool/a"), false));
    let again = serde_json::to_value(&l).unwrap();
    assert!(again.get("passthrough").is_none(), "{again}");
    assert!(!l.extra.contains_key("passthrough"), "{:?}", l.extra);
    let rec = serde_json::json!({"state": "resumable", "agent_session": "s", "launch": old});
    let m: MemberRecord = serde_json::from_value(rec).expect("an old member record reads");
    assert!(serde_json::to_value(&m).unwrap()["launch"].get("passthrough").is_none());
}

#[test] // A§5.8: the saved launch of a member holds no `passthrough` value; `pool` only when true
fn a_new_saved_launch_holds_no_passthrough_value() {
    use zygo_workspace::state::Launch;
    let mut l = Launch::new("claude-code".parse().unwrap());
    let v = serde_json::to_value(&l).unwrap();
    assert!(v.get("passthrough").is_none() && v.get("pool").is_none(), "{v}");
    l.pool = true;
    let v = serde_json::to_value(&l).unwrap();
    assert!(v.get("passthrough").is_none(), "{v}");
    assert_eq!(v["pool"], true);
    assert_eq!(serde_json::from_value::<Launch>(v).unwrap(), l);
}

/// `zygo up --loadout pair` on a git checkout with a stand-in tmux that has no server, so the build stops after the
/// step 8 write, which a `before_undo` hook copies (`up_definition.rs` does the same).
#[cfg(unix)]
mod through_up {
    use std::collections::BTreeMap;
    use std::ffi::OsString;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::Mutex;

    use zygo_config::{Config, Loadout, LoadoutPane, LoadoutWindow};
    use zygo_core::esc;
    use zygo_core::paths::Paths;
    use zygo_workspace::identity::workspace_id;
    use zygo_workspace::state::{Store, Workspace};
    use zygo_workspace::up::{self, UpOpts};

    const GONE: &str = "zygo: tmux: no server running on /tmp/zygo-none/s\n";

    /// No test writes the stand-in while another forks (ETXTBSY).
    static LIVE: Mutex<()> = Mutex::new(());

    struct Fx {
        _t: tempfile::TempDir,
        t: PathBuf,
        o: UpOpts,
        pool: PathBuf,
    }

    fn git(dir: &Path, args: &[&str]) {
        let o = Command::new("git")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .args(["-c", "commit.gpgsign=false", "-c", "user.name=t", "-c", "user.email=t@example.invalid", "-C"])
            .arg(dir)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .expect("git on PATH");
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    }

    fn pane(name: &str, profile: Option<&str>) -> LoadoutPane {
        LoadoutPane { kind: "claude-code".into(), name: Some(name.into()), pool: true, profile: profile.map(String::from), ..LoadoutPane::default() }
    }

    /// The user loadout `pair` of `panes`, `[workspace] pool = "~/pool"` with directories `a` and `b`.
    fn fx(panes: Vec<LoadoutPane>) -> Fx {
        let td = tempfile::TempDir::new().unwrap();
        let t = td.path().canonicalize().unwrap();
        let c = t.join("app");
        fs::create_dir(&c).unwrap();
        git(&c, &["init", "-q", "-b", "main"]);
        git(&c, &["commit", "-q", "--allow-empty", "-m", "c"]);
        let pool = t.join("home/pool");
        for d in ["a", "b"] {
            fs::create_dir_all(pool.join(d)).unwrap();
        }
        let tmux = t.join("gtmux");
        fs::write(
            &tmux,
            "#!/bin/sh\nfor a in \"$@\"; do if [ \"$a\" = -V ]; then echo 'tmux 3.4'; exit 0; fi; done\n\
             echo 'no server running on /tmp/zygo-none/s' >&2\nexit 1\n",
        )
        .unwrap();
        fs::set_permissions(&tmux, fs::Permissions::from_mode(0o755)).unwrap();
        let paths = Paths {
            config_file: t.join("config.toml"),
            cache_dir: t.join("cache"),
            data_dir: t.join("data"),
            sessions_dir: t.join("cache/sessions"),
            marketplaces_dir: t.join("cache/marketplaces"),
            plugin_store: t.join("data/plugins"),
            approvals_file: t.join("data/approvals.toml"),
            usage_db: t.join("data/usage.db"),
        };
        let mut config = Config::default();
        config.loadout.insert("pair".into(), Loadout { slice: None, window: vec![LoadoutWindow { name: None, layout: None, pane: panes }] });
        config.workspace.pool = Some("~/pool".into());
        let mut vars = BTreeMap::new();
        vars.insert(OsString::from("PATH"), std::env::var_os("PATH").unwrap_or_default());
        vars.insert(OsString::from("HOME"), t.join("home").into_os_string());
        let store = Store::open(&paths, &workspace_id(&c.join(".git").canonicalize().unwrap()));
        let state = store.dir().join("workspace.json");
        let planned = t.join("planned.json");
        up::testing::hook(store.dir(), "before_undo", Some(Box::new(move || fs::copy(&state, &planned).map(|_| ()).map_err(|e| e.to_string()))));
        let o = UpOpts {
            name: None,
            loadout: Some("pair".into()),
            reset: false,
            no_attach: true,
            cwd: c,
            zygo: t.join("zygo"),
            tmux,
            tmux_env: None,
            zygo_session: None,
            vars,
            paths,
            config,
            default_loadout_set: false,
            git: None,
            runtime_dir: None,
            systemd_run: None,
            proc_dir: None,
        };
        Fx { _t: td, t, o, pool }
    }

    impl Fx {
        fn up(&self) -> (i32, String, String) {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = up::testing::run_with(&self.o, &mut out, &mut err);
            (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
        }

        fn planned_json(&self) -> serde_json::Value {
            serde_json::from_slice(&fs::read(self.t.join("planned.json")).expect("a step 8 write")).unwrap()
        }

        fn planned(&self) -> Workspace {
            serde_json::from_value(self.planned_json()).unwrap()
        }

        fn shown(&self) -> String {
            esc(&self.pool.to_string_lossy())
        }
    }

    #[test] // A§5.5 last item, A-D29: a pool member keeps its pool directory as `CLAUDE_CONFIG_DIR`, and is marked `pool`
    fn a_pool_member_keeps_its_pool_directory_as_its_config_dir() {
        let _g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let f = fx(vec![pane("y", None), pane("x", None)]);
        assert_eq!(f.up(), (1, String::new(), format!("zygo: x, y pinned to claude on pool {}\n{GONE}", f.shown())));
        let ws = f.planned();
        let by_name: BTreeMap<String, _> = ws.panes.iter().filter_map(|p| Some((p.name.clone()?, ws.members[&p.key].clone()))).collect();
        for (n, d) in [("x", "a"), ("y", "b")] {
            let m = &by_name[n];
            // `ws run` sets `CLAUDE_CONFIG_DIR` from the saved `config_dir` (`zygo claude --config-dir`).
            assert_eq!(m.launch.config_dir.as_deref(), Some(f.pool.join(d).to_str().unwrap()), "{n}");
            assert_eq!(m.config_dir.as_deref(), Some(f.pool.join(d).as_path()), "{n}");
            assert!(m.launch.pool, "{n}");
        }
    }

    #[test] // A§5.8, R§9.5: no profile applies to a pool member, and the line for the operator says so
    fn no_profile_applies_to_a_pool_member_and_the_line_says_so() {
        let _g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let f = fx(vec![pane("x", Some("rust")), pane("y", None)]);
        let line = format!("zygo: x, y pinned to claude on pool {}; profile rust of x does not apply to a pool member\n{GONE}", f.shown());
        assert_eq!(f.up(), (1, String::new(), line));
    }

    #[test] // R§9.5 "Local mode only": the pool is refused when `[server] url` is set, before any write
    fn the_pool_is_refused_when_server_url_is_set() {
        let _g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let mut f = fx(vec![pane("x", None)]);
        f.o.config.server.url = Some("https://zygo.invalid".into());
        let line = format!("zygo: pool {}: a pool member is local mode only, and [server] url is set; nothing started\n", f.pool.display());
        assert_eq!(f.up(), (1, String::new(), line));
        assert!(!f.t.join("planned.json").exists());
    }

    #[test] // A§5.8: the saved launch of each member holds no `passthrough` value
    fn the_saved_launch_of_a_member_holds_no_passthrough_value() {
        let _g = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        let f = fx(vec![pane("x", None), LoadoutPane { kind: "claude-code".into(), name: Some("plain".into()), ..LoadoutPane::default() }]);
        assert_eq!(f.up().0, 1);
        let v = f.planned_json();
        let members = v["members"].as_object().expect("members");
        assert_eq!(members.len(), 2, "{v}");
        for (k, m) in members {
            assert!(m["launch"].get("passthrough").is_none(), "{k}: {m}");
        }
        let pools: Vec<bool> = members.values().map(|m| m["launch"].get("pool") == Some(&serde_json::Value::Bool(true))).collect();
        assert_eq!(pools.iter().filter(|p| **p).count(), 1, "{v}");
    }
}
