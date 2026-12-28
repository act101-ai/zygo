//! Selection and persistence of registered linked checkouts.
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use zygo_core::Agent;

use crate::state::{CheckoutRecord, Workspace, IDENTITIES_MAX};

/// Positive adjectives used for generated checkout names.
pub const ADJECTIVES: &[&str] = &["bright", "brave", "cheerful", "eager", "hopeful", "kind", "lively", "smiling"];

/// Generates a checkout name `<adjective>-<slug>` from the agent's name without its workspace prefix.
pub fn generated(workspace: &str, agent_name: &str) -> String {
    let name = zygo_core::agent_name::display(workspace, agent_name, true);
    let slug: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let slug = slug.trim_matches('-');
    let slug = if slug.is_empty() { "agent" } else { slug };
    let adjective = ADJECTIVES[(rand::random::<u64>() % ADJECTIVES.len() as u64) as usize];
    format!("{adjective}-{slug}")
}

fn git(root: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = zygo_config::repo_file::git_command()
        .arg("-C")
        .arg(root)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .with_context(|| format!("cannot run git in {}", root.display()))?;
    if !output.status.success() {
        bail!("git {} failed in {}: {}", args.join(" "), root.display(), String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(output.stdout)
}

fn registered(root: &Path) -> Result<Vec<PathBuf>> {
    let output = git(root, &["worktree", "list", "--porcelain", "-z"])?;
    let mut paths = Vec::new();
    for entry in output.split(|b| *b == 0) {
        if let Some(path) = entry.strip_prefix(b"worktree ") {
            let path = std::str::from_utf8(path).context("git returned a non-UTF-8 checkout path")?;
            paths.push(PathBuf::from(path));
        }
    }
    if paths.is_empty() {
        bail!("git returned no checkouts for {}", root.display());
    }
    Ok(paths)
}

/// Checks that an existing path is a registered linked checkout of the repository.
pub fn verify(main: &Path, actual: &Path) -> Result<PathBuf> {
    let paths = registered(main)?;
    let actual = actual.canonicalize().with_context(|| format!("checkout {} is missing", actual.display()))?;
    let primary = paths[0].canonicalize().context("main checkout is missing")?;
    if actual == primary || !paths.iter().skip(1).any(|p| p.canonicalize().is_ok_and(|p| p == actual)) {
        bail!("{} is not a registered linked checkout of {}", actual.display(), main.display());
    }
    let top = git(&actual, &["rev-parse", "--show-toplevel"])?;
    let top = std::str::from_utf8(&top).context("git returned a non-UTF-8 checkout path")?.trim_end_matches(['\r', '\n']);
    if Path::new(top).canonicalize()? != actual {
        bail!("{} is not the root of a registered checkout", actual.display());
    }
    let common = git(&actual, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    let expected = git(main, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    if common != expected {
        bail!("{} belongs to another repository", actual.display());
    }
    Ok(actual)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && name != "."
        && name != ".."
        && !name.starts_with('-')
        && name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}

/// A checkout that zygo can start in. `base` is the start commit of a checkout that this call created.
pub struct Checkout {
    pub path: PathBuf,
    pub base: Option<String>,
}

/// Reuses a named checkout, delegates native creation, or creates it with Git.
pub fn prepare(main: &Path, name: &str, native: bool) -> Result<Option<Checkout>> {
    if !safe_name(name) {
        bail!("unsafe checkout name {name:?}");
    }
    git(main, &["check-ref-format", "--branch", name])?;
    let paths = registered(main)?;
    let root = paths[0].canonicalize().context("main checkout is missing")?;
    let roots = [root.join(".worktrees"), root.join(Agent::DEFAULT.spec().config_dir).join("worktrees")];
    for directory in &roots {
        let mut ancestor = directory.as_path();
        while !ancestor.exists() {
            ancestor = ancestor.parent().context("checkout root has no existing ancestor")?;
        }
        if !ancestor.canonicalize()?.starts_with(&root) {
            bail!("checkout root {} leaves the main checkout", directory.display());
        }
    }
    let candidates = [roots[0].join(name), roots[1].join(name)];
    let mut matches = Vec::new();
    for candidate in &candidates {
        if candidate.symlink_metadata().is_ok() {
            let path = verify(&root, candidate).with_context(|| format!("checkout candidate {} is not usable", candidate.display()))?;
            if !path.starts_with(&root) {
                bail!("checkout candidate {} leaves the main checkout", candidate.display());
            }
            matches.push(path);
        } else if paths.iter().any(|p| p == candidate) {
            bail!("registered checkout {} is missing", candidate.display());
        }
    }
    if matches.len() > 1 {
        bail!(
            "ambiguous checkout: {} and {}; launch from the desired directory with `cd '{}' && zygo` or `cd '{}' && zygo`",
            matches[0].display(),
            matches[1].display(),
            matches[0].display(),
            matches[1].display()
        );
    }
    if let Some(path) = matches.pop() {
        return Ok(Some(Checkout { path, base: None }));
    }
    if native {
        return Ok(None);
    }
    let parent = root.join(".worktrees");
    std::fs::create_dir_all(&parent).with_context(|| format!("cannot create {}", parent.display()))?;
    if !parent.canonicalize()?.starts_with(&root) {
        bail!("checkout root {} leaves the main checkout", parent.display());
    }
    let path = &candidates[0];
    let output = zygo_config::repo_file::git_command()
        .arg("-C")
        .arg(&root)
        .args(["worktree", "add", "-b", name, "--"])
        .arg(path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .context("cannot run git worktree add")?;
    if !output.status.success() {
        bail!("git worktree add failed: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    let path = verify(&root, path)?;
    let base = head(&path)?;
    Ok(Some(Checkout { path, base: Some(base) }))
}

fn head(root: &Path) -> Result<String> {
    Ok(String::from_utf8_lossy(&git(root, &["rev-parse", "HEAD"])?).trim().to_owned())
}

/// Removes a checkout that zygo created, and its branch, when it has no changes, is on that branch and is at `base`.
/// Returns `false` when the checkout is in use. An ignored file is not a change.
pub fn discard_unused(main: &Path, path: &Path, name: &str, base: &str) -> Result<bool> {
    let path = verify(main, path)?;
    // The explicit flag wins over `status.showUntrackedFiles=no`.
    let changed = !git(&path, &["status", "--porcelain", "--untracked-files=normal"])?.is_empty();
    let branch = git(&path, &["rev-parse", "--symbolic-full-name", "HEAD"])?;
    if changed || String::from_utf8_lossy(&branch).trim() != format!("refs/heads/{name}") || head(&path)? != base {
        return Ok(false);
    }
    // `branch -d` refuses a branch that `main` does not contain: find that before the checkout is gone.
    if git(main, &["merge-base", "--is-ancestor", base, "HEAD"]).is_err() {
        return Ok(false);
    }
    let path = path.to_str().context("checkout path is not UTF-8")?;
    git(main, &["worktree", "remove", "--", path])?;
    git(main, &["branch", "-d", "--", name])?;
    Ok(true)
}

/// Returns the path previously associated with a session, including a now-missing path.
pub fn saved(ws: &Workspace, kind: Agent, agent_session: &str) -> Option<PathBuf> {
    ws.checkouts.iter().rev().find(|r| r.kind == kind && r.agent_session == agent_session).map(|r| r.path.clone())
}

/// Verifies and saves the actual path associated with a session.
pub fn remember(ws: &mut Workspace, kind: Agent, agent_session: &str, actual: &Path) -> Result<()> {
    if agent_session.is_empty() || agent_session.len() > 200 {
        bail!("invalid agent session id");
    }
    let path = verify(&ws.main_root, actual)?;
    ws.checkouts.retain(|r| r.kind != kind || r.agent_session != agent_session);
    ws.checkouts.push(CheckoutRecord { kind, agent_session: agent_session.to_owned(), path });
    let over = ws.checkouts.len().saturating_sub(IDENTITIES_MAX);
    ws.checkouts.drain(..over);
    Ok(())
}
