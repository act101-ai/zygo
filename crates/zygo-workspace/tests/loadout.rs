use std::collections::BTreeMap;
use std::path::PathBuf;
use zygo_config::repo_def::{repository_loadout, Definition, MemberDef, Pin, WorkspaceFile, REPOSITORY_LOADOUT};
use zygo_config::{Config, Loadout, LoadoutPane, LoadoutWindow, WorkspaceConfig, BUILTIN_LOADOUT, LOADOUT_KINDS};
use zygo_core::Agent;
use zygo_workspace::identity::Worktree;
use zygo_workspace::loadout::*;

fn root() -> PathBuf {
    std::env::temp_dir().join("w5-main")
}
fn pane(kind: &str) -> LoadoutPane {
    LoadoutPane { kind: kind.into(), ..LoadoutPane::default() }
}
fn cwd(kind: &str, cwd: &str) -> LoadoutPane {
    LoadoutPane { cwd: Some(cwd.into()), ..pane(kind) }
}
fn window(panes: Vec<LoadoutPane>) -> LoadoutWindow {
    LoadoutWindow { name: None, layout: None, pane: panes }
}
fn cfg(default: &str, loadouts: Vec<(&str, Vec<LoadoutWindow>)>) -> Config {
    Config {
        workspace: WorkspaceConfig { default_loadout: default.into(), ..WorkspaceConfig::default() },
        loadout: loadouts.into_iter().map(|(n, w)| (n.to_string(), Loadout { slice: None, window: w })).collect(),
        ..Config::default()
    }
}
fn plain(kind: PaneKind) -> PlanPane {
    // the defaults of `zygo claude` and `zygo opencode` (AU45)
    PlanPane {
        kind,
        name: None,
        cwd: root(),
        profile: None,
        args: vec![],
        yolo: false,
        server: None,
        pane_transport: None,
        pane_output_style: None,
        work_size: None,
        pane_role_effort: Default::default(),
        compact: None,
        statusline_program: None,
        learn_capture: None,
        handoff: None,
        config_dir: None,
        job: None,
        pool: false,
        pool_member: false,
        definition: None,
    }
}
fn trees() -> Vec<Worktree> {
    vec![
        Worktree { path: root(), branch: Some("main".into()), bare: false, prunable: false },
        Worktree { path: root().join("wt-x"), branch: Some("feature-x".into()), bare: false, prunable: false },
    ]
}

#[test]
fn builtin_solo_is_one_claude_code_pane_in_the_main_worktree() {
    assert_eq!(BUILTIN_LOADOUT, "solo");
    assert_eq!(builtin_solo(), Loadout { slice: None, window: vec![window(vec![pane("claude-code")])] });
    let solo = Plan {
        loadout: "solo".into(),
        windows: vec![PlanWindow { name: None, layout: None, panes: vec![plain(PaneKind::Agent("claude-code".parse::<Agent>().unwrap()))] }],
        warnings: vec![],
        source: PlanSource::DefaultLoadout,
        slice: None,
    };
    assert_eq!(resolve(&Config::default(), None, &root(), &[]), Ok(solo.clone()));
    let flag = Plan { source: PlanSource::Flag, ..solo };
    assert_eq!(resolve(&cfg("pair", vec![("pair", vec![window(vec![pane("shell")])])]), Some("solo"), &root(), &trees()), Ok(flag));
    // a user [loadout.solo] replaces the built-in one
    let p = resolve(&cfg("solo", vec![("solo", vec![window(vec![pane("shell")])])]), None, &root(), &[]).unwrap();
    assert_eq!(p.windows[0].panes, [plain(PaneKind::Shell)]);
}

#[test] // WS§6.2: the source word of the loadout line is why `zygo up` took the name
fn plan_source_words() {
    assert_eq!(PlanSource::Flag.word(), "--loadout");
    assert_eq!(PlanSource::DefaultLoadout.word(), "default_loadout");
    assert_eq!(PlanSource::WorkspaceFiles.word(), "workspace files");
    assert_eq!(PlanSource::Fallback.word(), "fallback");
}

#[test]
fn unset_pane_fields_take_the_launch_defaults_and_set_fields_are_kept() {
    let set = LoadoutPane {
        kind: "claude-code".into(),
        name: None,
        job: None,
        profile: Some("cheap".into()),
        args: vec!["--model".into(), "lead".into()],
        yolo: true,
        server: Some("https://zygo.example".into()),
        compact: Some("600k".into()),
        statusline_program: Some("ranch-hub".into()),
        learn_capture: serde_json::from_value(serde_json::json!(true)).unwrap(),
        handoff: Some("25".into()),
        config_dir: Some("~/.claude-work".into()),
        pool: false,
        cwd: None,
        ..LoadoutPane::default()
    };
    let w = LoadoutWindow {
        name: Some("agents".into()),
        layout: Some("main-vertical".into()),
        pane: vec![pane("claude-code"), pane("opencode"), pane("shell"), set],
    };
    let p = resolve(&cfg("pair", vec![("pair", vec![w])]), None, &root(), &[]).unwrap();
    assert_eq!((p.loadout.as_str(), p.windows.len(), &p.warnings), ("pair", 1, &vec![]));
    assert_eq!((p.windows[0].name.as_deref(), p.windows[0].layout.as_deref()), (Some("agents"), Some("main-vertical")));
    assert_eq!(
        p.windows[0].panes[..3],
        [
            plain(PaneKind::Agent("claude-code".parse::<Agent>().unwrap())),
            plain(PaneKind::Agent("opencode".parse::<Agent>().unwrap())),
            plain(PaneKind::Shell)
        ]
    );
    assert_eq!(
        p.windows[0].panes[3],
        PlanPane {
            kind: PaneKind::Agent("claude-code".parse::<Agent>().unwrap()),
            name: None,
            cwd: root(),
            profile: Some("cheap".into()),
            args: vec!["--model".into(), "lead".into()],
            yolo: true,
            server: Some("https://zygo.example".into()),
            pane_transport: None,
            pane_output_style: None,
            work_size: None,
            pane_role_effort: Default::default(),
            compact: Some("600k".into()),
            statusline_program: Some("ranch-hub".into()),
            learn_capture: Some(true),
            handoff: Some("25".into()),
            config_dir: Some("~/.claude-work".into()),
            job: None,
            pool: false,
            pool_member: false,
            definition: None,
        }
    );
    for k in LOADOUT_KINDS {
        assert!(resolve(&cfg("x", vec![("x", vec![window(vec![pane(k)])])]), None, &root(), &[]).is_ok(), "{k}");
    }
}

#[test] // M§6, AU84: resolve copies a valid pane name; a name that fails the grammar is not copied
fn member_name_resolve_copies_the_pane_name() {
    let named = |kind: &str, n: &str| LoadoutPane { name: Some(n.into()), ..pane(kind) };
    let w = window(vec![
        named("claude-code", "lead"),
        pane("opencode"),
        named("opencode", "Bad"),
        named("claude-code", "all"),
        named("claude-code", "kabcdefgh"),
    ]);
    let p = resolve(&cfg("team", vec![("team", vec![w])]), None, &root(), &[]).unwrap();
    let names: Vec<Option<&str>> = p.windows[0].panes.iter().map(|pp| pp.name.as_deref()).collect();
    assert_eq!(names, [Some("lead"), None, None, None, None]);
    assert_eq!(p.windows[0].panes[0], PlanPane { name: Some("lead".into()), ..plain(PaneKind::Agent("claude-code".parse::<Agent>().unwrap())) });
}

#[test] // M§6, ML-3 review round 1: a name that an earlier pane of the same plan took reads as no name (the first wins)
fn member_name_resolve_first_pane_wins_a_repeated_name() {
    let named = |kind: &str, n: &str| LoadoutPane { name: Some(n.into()), ..pane(kind) };
    let w1 = window(vec![named("claude-code", "lead"), named("opencode", "lead"), named("opencode", "dev")]);
    let w2 = window(vec![named("claude-code", "dev"), named("claude-code", "ops")]);
    let p = resolve(&cfg("team", vec![("team", vec![w1, w2])]), None, &root(), &[]).unwrap();
    let names: Vec<Vec<Option<&str>>> = p.windows.iter().map(|w| w.panes.iter().map(|pp| pp.name.as_deref()).collect()).collect();
    assert_eq!(names, [vec![Some("lead"), None, Some("dev")], vec![None, Some("ops")]]);
}

#[test] // M§6, AU53, ML-3 review round 1: a shell pane has no name, and its name does not take one from a later agent pane
fn member_name_shell_pane_name_is_dropped_and_does_not_block() {
    let named = |kind: &str, n: &str| LoadoutPane { name: Some(n.into()), ..pane(kind) };
    let w = window(vec![named("shell", "lead"), named("claude-code", "lead")]);
    let p = resolve(&cfg("team", vec![("team", vec![w])]), None, &root(), &[]).unwrap();
    let names: Vec<Option<&str>> = p.windows[0].panes.iter().map(|pp| pp.name.as_deref()).collect();
    assert_eq!(names, [None, Some("lead")]);
}

#[test]
fn cwd_is_absolute_relative_or_a_branch_worktree() {
    let abs = root().join("elsewhere");
    let panes =
        vec![cwd("shell", abs.to_str().unwrap()), cwd("shell", "sub/dir"), cwd("shell", "branch:feature-x"), cwd("claude-code", "branch:main")];
    let p = resolve(&cfg("pair", vec![("pair", vec![window(panes)])]), None, &root(), &trees()).unwrap();
    let got: Vec<&PathBuf> = p.windows[0].panes.iter().map(|x| &x.cwd).collect();
    assert_eq!(got, [&abs, &root().join("sub/dir"), &root().join("wt-x"), &root()]);
    assert_eq!(p.warnings, Vec::<String>::new());
}

#[test]
fn branch_without_a_worktree_gives_the_main_worktree_and_one_warning() {
    let panes = vec![cwd("shell", "branch:gone"), cwd("claude-code", "branch:gone"), cwd("shell", "branch:feature-x"), cwd("shell", "branch:other")];
    let p = resolve(&cfg("pair", vec![("pair", vec![window(panes)])]), None, &root(), &trees()).unwrap();
    let got: Vec<&PathBuf> = p.windows[0].panes.iter().map(|x| &x.cwd).collect();
    assert_eq!(got, [&root(), &root(), &root().join("wt-x"), &root()]);
    assert_eq!(
        p.warnings,
        [
            "loadout pair: no worktree has branch `gone` checked out; using the main worktree",
            "loadout pair: no worktree has branch `other` checked out; using the main worktree",
        ]
    );
    // no worktree list at all
    let p = resolve(&cfg("pair", vec![("pair", vec![window(vec![cwd("shell", "branch:main")])])]), None, &root(), &[]).unwrap();
    assert_eq!((&p.windows[0].panes[0].cwd, p.warnings.len()), (&root(), 1));
}

#[test]
fn errors_name_the_loadout_and_the_place() {
    let c = cfg(
        "nope",
        vec![("empty", vec![]), ("hole", vec![window(vec![pane("shell")]), window(vec![])]), ("vim", vec![window(vec![pane("shell"), pane("vim")])])],
    );
    let r = |name| resolve(&c, name, &root(), &[]).unwrap_err();
    assert_eq!(r(None), LoadoutError::Unknown { name: "nope".into() });
    assert_eq!(r(Some("x")), LoadoutError::Unknown { name: "x".into() });
    assert_eq!(r(Some("empty")), LoadoutError::NoWindow { name: "empty".into() });
    assert_eq!(r(Some("hole")), LoadoutError::NoPane { name: "hole".into(), window: 1 });
    assert_eq!(r(Some("vim")), LoadoutError::Kind { name: "vim".into(), window: 0, pane: 1 });
    assert_eq!(r(Some("x")).to_string(), "unknown loadout `x`");
    assert_eq!(r(Some("empty")).to_string(), "loadout empty: must have at least one window");
    assert_eq!(r(Some("hole")).to_string(), "loadout hole: window[1] must have at least one pane");
    assert_eq!(r(Some("vim")).to_string(), "loadout vim: window[0].pane[1].kind must be \"agy\", \"claude-code\", \"opencode\" or \"shell\"");
    assert_eq!(LoadoutError::Unknown { name: "a\nb".into() }.to_string(), "unknown loadout `a\\nb`");
}

#[test]
fn list_gives_each_name_with_its_source_in_name_order() {
    let s = |n: &str, src| (n.to_string(), src);
    assert_eq!(list(&Config::default(), false), [s("solo", Source::Builtin)]);
    let w = || vec![window(vec![pane("shell")])];
    assert_eq!(
        list(&cfg("solo", vec![("pair", w()), ("alpha", w()), ("zed", w())]), false),
        [s("alpha", Source::User), s("pair", Source::User), s("solo", Source::Builtin), s("zed", Source::User)]
    );
    assert_eq!(list(&cfg("solo", vec![("solo", w())]), false), [s("solo", Source::User)]);
}

#[test] // FIX-27 D6; kills: a `pane_cwd` that differs from `resolve`
fn pane_cwd_is_the_folder_rule_of_resolve() {
    assert_eq!(pane_cwd(None, &root(), &trees()), (root(), None));
    for t in trees() {
        let Some(b) = t.branch.as_deref() else { continue };
        assert_eq!(pane_cwd(Some(&format!("branch:{b}")), &root(), &trees()), (t.path.clone(), None));
    }
    assert_eq!(pane_cwd(Some("branch:nope"), &root(), &trees()), (root(), Some("nope".to_string())));
    let tmp = std::env::temp_dir();
    assert_eq!(pane_cwd(Some(tmp.to_str().unwrap()), &root(), &trees()), (tmp.clone(), None));
    assert_eq!(pane_cwd(Some("sub/dir"), &root(), &trees()), (root().join("sub/dir"), None));
}

fn pin() -> Pin {
    Pin::new("c".repeat(40), "d".repeat(64))
}
fn def(members: BTreeMap<String, MemberDef>) -> Definition {
    Definition { workspace: Some(WorkspaceFile { version: 1, layout: None, members }), profiles: BTreeMap::new(), filters: None }
}

#[test] // R§9.2, R§7.4, R§9.3 effect 2: each pane of the default set has its job, pool and the pin, in the main worktree
fn repository_default_set_panes_carry_job_pool_and_the_pin() {
    let member = |n: &str, job: &str| PlanPane {
        name: Some(n.into()),
        job: Some(job.into()),
        pool: true,
        definition: Some(pin()),
        ..plain(PaneKind::Agent("claude-code".parse::<Agent>().unwrap()))
    };
    let l = repository_loadout(&def(BTreeMap::new())).unwrap();
    assert_eq!(
        resolve_repository(&l, &pin(), &root(), &trees()),
        Ok(Plan {
            loadout: "repository".into(),
            windows: vec![PlanWindow {
                name: None,
                layout: Some("main-vertical".into()),
                panes: vec![
                    member("orchestrator", "orchestrator"),
                    member("worker-1", "worker"),
                    member("worker-2", "worker"),
                    member("worker-3", "worker"),
                    member("worker-4", "worker"),
                ]
            }],
            warnings: vec![],
            source: PlanSource::WorkspaceFiles,
            slice: None,
        })
    );
}

#[test] // R§9.1: `cwd` resolves as W§11; a branch with no worktree gives the main worktree and the existing warning
fn repository_branch_cwd_without_a_worktree_gives_the_main_worktree_and_the_warning() {
    let m = MemberDef { kind: None, job: None, profile: None, pool: false, cwd: Some("branch:x".into()), learn_capture: None };
    let l = repository_loadout(&def(BTreeMap::from([("a".to_string(), m)]))).unwrap();
    let p = resolve_repository(&l, &pin(), &root(), &trees()).unwrap();
    assert_eq!((&p.windows[0].panes[0].cwd, &p.windows[0].panes[0].definition), (&root(), &Some(pin())));
    assert_eq!(p.warnings, ["loadout repository: no worktree has branch `x` checked out; using the main worktree"]);
}

#[test] // R§9.1, R§9.3: a user loadout pane carries `job` and `pool`; only resolve_repository gives a pin
fn repository_user_loadout_pane_carries_job_and_pool_and_no_pin() {
    let set = LoadoutPane { job: Some("orchestrator".into()), pool: true, ..pane("claude-code") };
    let want = vec![
        PlanPane { job: Some("orchestrator".into()), pool: true, ..plain(PaneKind::Agent("claude-code".parse::<Agent>().unwrap())) },
        plain(PaneKind::Shell),
    ];
    for name in ["team", REPOSITORY_LOADOUT] {
        let p = resolve(&cfg(name, vec![(name, vec![window(vec![set.clone(), pane("shell")])])]), None, &root(), &[]).unwrap();
        assert_eq!(p.windows[0].panes, want, "{name}");
    }
}

#[test] // R§10 `loadout list`: the loadout that apply_to_config (WD-7) adds is listed with Source::Repository
fn repository_list_reports_the_added_loadout_as_repository() {
    let s = |n: &str, src| (n.to_string(), src);
    let mut c = cfg("solo", vec![("pair", vec![window(vec![pane("shell")])])]);
    // what WD-7's apply_to_config adds: config.loadout["repository"] = repository_loadout(def)
    c.loadout.insert(REPOSITORY_LOADOUT.to_string(), repository_loadout(&def(BTreeMap::new())).unwrap());
    assert_eq!(list(&c, true), [s("pair", Source::User), s("repository", Source::Repository), s("solo", Source::Builtin)]);
}

#[test] // R§10, WD-10 review F1: a `[loadout.repository]` that the user wrote is listed as User
fn repository_user_written_key_lists_as_user() {
    let c = cfg("solo", vec![(REPOSITORY_LOADOUT, vec![window(vec![pane("shell")])])]);
    assert_eq!(list(&c, false), [(REPOSITORY_LOADOUT.to_string(), Source::User), ("solo".to_string(), Source::Builtin)]);
}

/// `cfg` with `slice` set on the loadout `name` (workspace slice design WS§6.3).
fn with_slice(mut c: Config, name: &str, slice: &str) -> Config {
    c.loadout.get_mut(name).unwrap().slice = Some(slice.into());
    c
}

#[test] // WS§6.3 "The key": the plan holds the slice of the loadout
fn slice_key_plan_holds_the_slice_of_the_loadout() {
    let c = with_slice(cfg("team", vec![("team", vec![window(vec![pane("shell")])])]), "team", "capped.slice");
    assert_eq!(resolve(&c, Some("team"), &root(), &[]).unwrap().slice.as_deref(), Some("capped.slice"));
    assert_eq!(resolve(&c, None, &root(), &[]).unwrap().slice.as_deref(), Some("capped.slice"));
    let plain = cfg("team", vec![("team", vec![window(vec![pane("shell")])])]);
    assert_eq!(resolve(&plain, None, &root(), &[]).unwrap().slice, None);
}

#[test] // WS-D11: the built-in solo and the repository loadout have no slice; a user [loadout.solo] can have one
fn slice_key_plan_of_solo_and_of_the_repository_loadout_has_no_slice() {
    assert_eq!(resolve(&Config::default(), None, &root(), &[]).unwrap().slice, None);
    let l = repository_loadout(&def(BTreeMap::new())).unwrap();
    assert_eq!(resolve_repository(&l, &pin(), &root(), &trees()).unwrap().slice, None);
    let c = with_slice(cfg("solo", vec![("solo", vec![window(vec![pane("shell")])])]), "solo", "capped.slice");
    assert_eq!(resolve(&c, None, &root(), &[]).unwrap().slice.as_deref(), Some("capped.slice"));
}

#[test] // WS§6.3 item 3: `up` checks the value (WS-5); the plan copies it as written
fn slice_key_plan_copies_the_value_and_does_not_check_it() {
    let c = with_slice(cfg("team", vec![("team", vec![window(vec![pane("shell")])])]), "team", "a b");
    assert_eq!(resolve(&c, None, &root(), &[]).unwrap().slice.as_deref(), Some("a b"));
}

#[test]
fn loadout_pane_and_member_def_preserve_learn_capture_and_warn_on_non_bool() {
    let m = MemberDef { learn_capture: Some(true), ..MemberDef::default() };
    let l = repository_loadout(&def(BTreeMap::from([("lead".to_string(), m)]))).unwrap();
    let p_repo = resolve_repository(&l, &pin(), &root(), &trees()).unwrap();
    assert_eq!(p_repo.windows[0].panes[0].learn_capture, Some(true));

    let bad: LoadoutPane = serde_json::from_value(serde_json::json!({"kind": "claude-code", "learn_capture": "yes"})).unwrap();
    let p_bad = resolve(&cfg("team", vec![("team", vec![window(vec![bad])])]), None, &root(), &[]).unwrap();
    assert_eq!(p_bad.windows[0].panes[0].learn_capture, None);
    assert_eq!(p_bad.warnings, ["loadout pane learn_capture ignored: must be true or false"]);
}
