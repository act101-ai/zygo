#![cfg(unix)]

use std::{fs, process::Command, time::Duration};
use zygo_core::{paths::Paths, Agent};
use zygo_workspace::{
    identity::workspace_id,
    mail::peer::{self, Grant},
    state::{MemberRecord, MemberState, Phase, Store},
};

#[test]
fn missing_binding_does_not_stop_intake() {
    let home = tempfile::tempdir().unwrap();
    let root = home.path();
    let source = root.join("source");
    let target = root.join("target");
    for repo in [&source, &target] {
        fs::create_dir(repo).unwrap();
        assert!(Command::new("git").args(["init", "-q"]).current_dir(repo).status().unwrap().success());
    }
    let cache_dir = root.join("cache");
    let data_dir = root.join("data");
    let paths = Paths {
        config_file: root.join("config.toml"),
        sessions_dir: cache_dir.join("sessions"),
        marketplaces_dir: cache_dir.join("marketplaces"),
        plugin_store: data_dir.join("plugins"),
        approvals_file: data_dir.join("approvals.toml"),
        usage_db: data_dir.join("usage.db"),
        cache_dir,
        data_dir,
    };
    let source_id = workspace_id(&source.join(".git").canonicalize().unwrap());
    let target_id = workspace_id(&target.join(".git").canonicalize().unwrap());
    let bound = Duration::from_secs(2);
    for (id, repo, name) in [(&source_id, &source, "source"), (&target_id, &target, "target")] {
        Store::open(&paths, id)
            .update(bound, &mut |w| {
                w.name = name.into();
                w.tmux_session = format!("zygo-{name}");
                w.main_root = repo.into();
                w.common_dir = repo.join(".git").canonicalize().unwrap();
                w.phase = Phase::Up;
                let mut member = MemberRecord::new(Agent::DEFAULT);
                member.name = Some(format!("{name}-agent"));
                member.name_derived = true;
                member.state = MemberState::Running;
                member.direct = true;
                member.zygo_session = Some("session".into());
                member.agent_session = Some("00000000-0000-4000-8000-000000000002".into());
                w.members.insert("kaaaaaaaa".into(), member);
                Ok(())
            })
            .unwrap();
    }
    let grant = Grant {
        from: source_id.clone(),
        to: target_id.clone(),
        from_root: source,
        to_root: target,
        granted_at: "2026-01-01T00:00:00Z".into(),
        extra: Default::default(),
    };
    peer::change(&paths, &[grant], true).unwrap();
    let target_store = Store::open(&paths, &target_id);
    let dir = target_store.dir().join("mail/peer/in").join(&source_id);
    fs::create_dir_all(&dir).unwrap();
    let id = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
    fs::write(dir.join(format!("{id}.json")), b"{}").unwrap();
    assert_eq!(peer::intake(&target_store, bound).unwrap(), 0);
    assert!(!dir.join(format!("{id}.json")).exists());
}
