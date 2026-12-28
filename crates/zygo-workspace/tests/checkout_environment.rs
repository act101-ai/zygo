use std::path::Path;
use std::process::Command;

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").arg("-C").arg(root).args(args).status().unwrap();
    assert!(status.success());
}

#[test]
fn checkout_ignores_repository_environment() {
    if let Some(root) = std::env::var_os("ZYGO_CHECKOUT_TEST_ROOT") {
        let root = Path::new(&root);
        let checkout = zygo_workspace::checkout::prepare(root, "isolated-checkout", false).unwrap().unwrap().path;
        assert_eq!(checkout, root.join(".worktrees/isolated-checkout").canonicalize().unwrap());
        assert_eq!(zygo_workspace::checkout::verify(root, &checkout).unwrap(), checkout);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("first");
    let second = temp.path().join("second");
    for root in [&first, &second] {
        std::fs::create_dir(root).unwrap();
        git(root, &["init"]);
        git(root, &["-c", "user.name=Test", "-c", "user.email=test@example.invalid", "commit", "--allow-empty", "-m", "initial"]);
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "checkout_ignores_repository_environment"])
        .env("ZYGO_CHECKOUT_TEST_ROOT", &first)
        .env("GIT_DIR", second.join(".git"))
        .env("GIT_WORK_TREE", &second)
        .status()
        .unwrap();
    assert!(status.success());
}
