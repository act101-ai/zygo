//! `zygo plugin check` (spec §15.6, §15.7): structure rules, code items and the code digest.

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    Malformed,
    BadName,
    NameNotDir,
    BadDescription,
    BadVersion,
    VersionMismatch,
    FileTooLarge,
    PluginTooLarge,
    Symlink,
    PathOutside,
    /// PH§6.7, PH§6.16: the `.wasm` file of the `zygo/` part is not a valid component.
    BadComponent,
    /// PH§6.7: an export or import of the component that `rights::check` reports.
    Rights,
}
impl Rule {
    pub fn as_str(&self) -> &'static str {
        match self {
            Rule::Malformed => "malformed",
            Rule::BadName => "bad-name",
            Rule::NameNotDir => "name-not-dir",
            Rule::BadDescription => "bad-description",
            Rule::BadVersion => "bad-version",
            Rule::VersionMismatch => "version-mismatch",
            Rule::FileTooLarge => "file-too-large",
            Rule::PluginTooLarge => "plugin-too-large",
            Rule::Symlink => "symlink",
            Rule::PathOutside => "path-outside",
            Rule::BadComponent => "bad-component",
            Rule::Rights => "rights",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub rule: Rule,
    pub path: String,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CodeKind {
    McpServer,
    LspServer,
    HookCommand,
    File,
    InlineShell,
    ShellBlock,
    FrontmatterHooks,
    FrontmatterAllowedTools,
    /// PS§6.4: a copied file of an external plugin that is not a `File` item.
    ExternalFile,
    /// PS§6.4: a file under `output-styles/`.
    OutputStyle,
    /// PH§6.7: the manifest `zygo/plugin.toml`.
    ZygoManifest,
    /// PH§6.7: the component file of the `zygo/` part.
    ZygoWasm,
}
impl CodeKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            CodeKind::McpServer => "mcp-server",
            CodeKind::LspServer => "lsp-server",
            CodeKind::HookCommand => "hook-command",
            CodeKind::File => "file",
            CodeKind::InlineShell => "inline-shell",
            CodeKind::ShellBlock => "shell-block",
            CodeKind::FrontmatterHooks => "frontmatter-hooks",
            CodeKind::FrontmatterAllowedTools => "frontmatter-allowed-tools",
            CodeKind::ExternalFile => "external-file",
            CodeKind::OutputStyle => "output-style",
            CodeKind::ZygoManifest => "zygo-manifest",
            CodeKind::ZygoWasm => "zygo-wasm",
        }
    }
}

/// Field order = sort order. `line` is display only.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CodeItem {
    pub path: String,
    pub kind: CodeKind,
    pub name: String,
    pub data: Vec<u8>,
    pub line: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct PluginReport {
    pub name: String,
    pub version: String,
    pub license: Option<String>,
    pub dir: PathBuf,
    pub violations: Vec<Violation>,
    pub code: Vec<CodeItem>,
    pub digest: Option<String>,
    pub copied: Vec<String>,
    pub total_bytes: u64,
    /// PH§6.6, PH§6.11: the rights and file roots of the `zygo/` manifest, one `rights::approval_lines` line each.
    pub rights: Vec<String>,
}
impl PluginReport {
    pub fn ok(&self) -> bool {
        self.violations.is_empty()
    }
}

/// PS§6.1: an entry whose `source` is an accepted GitHub repository object (`github`, or `git-subdir` with `path`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExternalSource {
    pub plugin: String,
    /// `<owner>/<repo>`.
    pub repo: String,
    /// design.md §4.3: the folder of the plugin in the repository; `None` for a plugin at the root.
    pub path: Option<String>,
    pub git_ref: Option<String>,
    pub sha: Option<String>,
}

/// PS§6.1: an entry with a refused source form; `reason` is the text after `skipped, ` of its line (not escaped).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub plugin: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default)]
pub struct CheckReport {
    pub marketplace: Option<String>,
    pub violations: Vec<Violation>,
    pub plugins: Vec<PluginReport>,
    pub external: Vec<ExternalSource>,
    pub skipped: Vec<Skipped>,
    /// GitHub object entries that are not accepted for a reason other than their form: a fault of the entry (also a
    /// marketplace-level violation) or a `ref` that could not be checked. A selected one is a sync failure, and its
    /// earlier store copy stays (PS§6.3 item 6).
    pub unchecked: Vec<Skipped>,
    pub warnings: Vec<String>,
}
impl CheckReport {
    pub fn ok(&self) -> bool {
        self.violations.is_empty() && self.plugins.iter().all(|p| p.ok())
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        if let Some(m) = &self.marketplace {
            out.push_str(&format!("marketplace {}\n", esc(m)));
        }
        for w in &self.warnings {
            out.push_str(&format!("warning {}\n", esc(w)));
        }
        for v in &self.violations {
            out.push_str(&format!("{}\n", violation_line(v)));
        }
        for x in &self.external {
            out.push_str(&format!("external {}: {}\n", esc(&x.plugin), external_text(x)));
        }
        for s in &self.skipped {
            out.push_str(&format!("skipped {}: {}\n", esc(&s.plugin), esc(&s.reason)));
        }
        for s in &self.unchecked {
            out.push_str(&format!("unchecked {}: {}\n", esc(&s.plugin), esc(&s.reason)));
        }
        for p in &self.plugins {
            let n = p.violations.len();
            let status = match n {
                0 => "ok".to_string(),
                1 => "1 violation".to_string(),
                n => format!("{n} violations"),
            };
            out.push_str(&format!("plugin {} {}: {status}\n", esc(&p.name), esc(&p.version)));
            for v in &p.violations {
                out.push_str(&format!("  {}\n", violation_line(v)));
            }
            for r in &p.rights {
                out.push_str(&format!("  {}\n", esc(r)));
            }
            for c in &p.code {
                let mut head = format!("  code {} {}", c.kind.as_str(), esc(&c.path));
                if !c.name.is_empty() {
                    head.push_str(&format!(" {}", esc(&c.name)));
                }
                if let Some(l) = c.line {
                    head.push_str(&format!(":{l}"));
                }
                let shown = shown(c);
                let mut lines = shown.split('\n');
                out.push_str(&format!("{head}: {}\n", esc(lines.next().unwrap_or(""))));
                for l in lines {
                    out.push_str(&format!("      {}\n", esc(l)));
                }
            }
            match &p.digest {
                Some(d) => out.push_str(&format!("  digest {d}\n")),
                None => out.push_str("  code: none\n"),
            }
        }
        out
    }
}

/// `<owner>/<repo>`, or `<owner>/<repo>:<path>` for a plugin in a subfolder (design.md §4.4). `:` is in no name and no
/// path segment (`windows_unsafe`), so the text is unambiguous. Not escaped.
pub fn repo_path(repo: &str, path: Option<&str>) -> String {
    match path {
        Some(p) => format!("{repo}:{p}"),
        None => repo.to_string(),
    }
}

/// `github:<repo>[:<path>][ ref <ref>][ sha <sha>]`, each value escaped.
fn external_text(x: &ExternalSource) -> String {
    let mut s = format!("github:{}", esc(&repo_path(&x.repo, x.path.as_deref())));
    if let Some(r) = &x.git_ref {
        s.push_str(&format!(" ref {}", esc(r)));
    }
    if let Some(h) = &x.sha {
        s.push_str(&format!(" sha {}", esc(h)));
    }
    s
}

fn violation_line(v: &Violation) -> String {
    format!("violation {} {}: {}", v.rule.as_str(), esc(&v.path), esc(&v.detail))
}

/// The text `render()` shows for an item: a file's size, a server without its env values, else the data.
fn shown(c: &CodeItem) -> String {
    match c.kind {
        CodeKind::File | CodeKind::ExternalFile | CodeKind::OutputStyle | CodeKind::ZygoWasm => format!("{} bytes", c.data.len()),
        CodeKind::McpServer | CodeKind::LspServer => {
            let mut v: Value = serde_json::from_slice(&c.data).unwrap_or_default();
            if let Some(env) = v.get_mut(5) {
                *env = Value::Array(env.as_array().map(|a| a.iter().filter_map(|kv| kv.get(0).cloned()).collect()).unwrap_or_default());
            }
            v.to_string()
        }
        _ => String::from_utf8_lossy(&c.data).into_owned(),
    }
}

/// Displayed text with `\n`, `\r`, `\t` and every other control or bidi character escaped, so it cannot forge a line.
pub use zygo_core::esc;

fn viol(rule: Rule, path: &str, detail: impl Into<String>) -> Violation {
    Violation { rule, path: path.to_string(), detail: detail.into() }
}

const MARKETPLACE_JSON: &str = ".claude-plugin/marketplace.json";
const PLUGIN_JSON: &str = ".claude-plugin/plugin.json";
/// The plugin parts §15.1 copies to the store.
const PARTS: &[&str] = &[
    PLUGIN_JSON,
    "skills",
    "agents",
    "commands",
    "hooks/hooks.json",
    ".mcp.json",
    ".lsp.json",
    "scripts",
    "bin",
    "output-styles",
    "work-sizes",
    "opencode/plugin.js",
    ZYGO_DIR,
];
/// PH§6.7: the zygo part of a plugin, its manifest and the one file with the larger size limit.
pub(crate) const ZYGO_DIR: &str = "zygo";
pub(crate) const ZYGO_MANIFEST: &str = "zygo/plugin.toml";
pub(crate) const ZYGO_WASM: &str = "zygo/plugin.wasm";

/// Check a marketplace or single-plugin directory.
pub fn check_dir(dir: &Path) -> CheckReport {
    check_dir_by(dir, Instant::now() + Duration::from_secs(2))
}

/// `check_dir` with its git call bounded by `min(2 s, deadline)`.
pub fn check_dir_by(dir: &Path, deadline: Instant) -> CheckReport {
    check_dir_modes(dir, deadline, None)
}

/// `check_dir_by` with `Some(modes)` (`dir`-relative path → git index mode) used in place of the git call.
pub fn check_dir_modes(dir: &Path, deadline: Instant, modes: Option<HashMap<String, String>>) -> CheckReport {
    check_dir_git(dir, deadline, modes, &crate::sync::git_command)
}

/// `check_dir_modes` whose `git check-ref-format` calls use `git` (sync passes its program and global config).
pub(crate) fn check_dir_git(dir: &Path, deadline: Instant, modes: Option<HashMap<String, String>>, git: GitFn) -> CheckReport {
    let mut r = CheckReport::default();
    let index = modes.or_else(|| git_modes(dir, deadline)).unwrap_or_else(|| {
        r.warnings.push("git index unavailable: exec bits and symlinks read from disk only".to_string());
        HashMap::new()
    });
    let ctx = Ctx { root: dir.to_path_buf(), index, deadline, git };
    if dir.join(MARKETPLACE_JSON).is_file() {
        check_marketplace(&ctx, &mut r);
    } else if dir.join(PLUGIN_JSON).is_file() {
        r.plugins.push(check_plugin(&ctx, String::new(), false));
    } else {
        r.violations.push(viol(Rule::Malformed, ".", "no .claude-plugin/marketplace.json or .claude-plugin/plugin.json"));
    }
    r
}

/// PS§6.3 item 4, PS§6.4: the root of `dir` (a source checkout) checked as one plugin; each copied file is a code
/// item (`external-file` when it is not a `file` item). `marketplace.json` is never read. `modes` replaces the git call.
pub fn check_external(dir: &Path, deadline: Instant, modes: Option<HashMap<String, String>>) -> PluginReport {
    check_external_at(dir, None, deadline, modes)
}

/// `check_external` for the folder `path` of the checkout `dir` (design.md §4.4); the paths of the report are relative
/// to that folder. No segment of `path` is a symbolic link, on disk or in the index, and `path` is a folder of the
/// commit: each other case is one violation and nothing is read. `modes` are the paths of the whole checkout.
pub fn check_external_at(dir: &Path, path: Option<&str>, deadline: Instant, modes: Option<HashMap<String, String>>) -> PluginReport {
    let index = modes.or_else(|| git_modes(dir, deadline)).unwrap_or_default();
    let ctx = Ctx { root: dir.to_path_buf(), index, deadline, git: &crate::sync::git_command };
    check_plugin(&ctx, path.unwrap_or_default().to_string(), true)
}

/// A git command builder for a working directory.
pub(crate) type GitFn<'a> = &'a dyn Fn(&Path) -> std::process::Command;

/// The check root, its git index (D6), the deadline of its git calls and their builder.
struct Ctx<'a> {
    root: PathBuf,
    index: HashMap<String, String>,
    deadline: Instant,
    git: GitFn<'a>,
}
impl Ctx<'_> {
    /// D7: `key` (root-relative, `/`-separated) is a symlink on disk or in the git index.
    fn is_link(&self, key: &str) -> bool {
        std::fs::symlink_metadata(self.root.join(key)).is_ok_and(|m| m.file_type().is_symlink()) || self.index.get(key).is_some_and(|m| m == "120000")
    }
}

/// `rel` (`/`-separated) exists under `base` with each segment's name byte-equal to a `read_dir` entry
/// (a case-insensitive file system would otherwise match `Scripts` for `scripts`).
fn exists_exact(base: &Path, rel: &str) -> bool {
    let mut dir = base.to_path_buf();
    for seg in rel.split('/') {
        let Ok(rd) = std::fs::read_dir(&dir) else { return false };
        if !rd.flatten().any(|e| e.file_name() == std::ffi::OsStr::new(seg)) {
            return false;
        }
        dir.push(seg);
    }
    true
}

/// D6: `git ls-files -s -z` as root-relative path → mode; empty when `dir` is not in a work tree; `None` when
/// git is absent, fails or runs over `min(2 s, deadline)`. Runs through the sync builder (`sync::git_command`):
/// nothing from the checked repository runs (no fsmonitor, no hooks), no inherited repository or config
/// variables, the process group is killed at the deadline. Round 3: without the builder's
/// `GIT_CEILING_DIRECTORIES`, so `dir` may be a subdirectory of a work tree (sync keeps the ceiling).
pub fn git_modes(dir: &Path, deadline: Instant) -> Option<HashMap<String, String>> {
    let mut c = crate::sync::git_command(dir);
    c.env_remove("GIT_CEILING_DIRECTORIES");
    git_modes_by(c, deadline)
}

/// `git_modes` with a prepared git command (sync passes its program and global config).
pub(crate) fn git_modes_by(mut c: std::process::Command, deadline: Instant) -> Option<HashMap<String, String>> {
    let deadline = deadline.min(Instant::now() + Duration::from_secs(2));
    if Instant::now() >= deadline {
        return None;
    }
    c.args(["ls-files", "-s", "-z"]);
    let stdout = match crate::sync::run_bounded(c, deadline) {
        Ok(b) => b,
        Err(e) => return e.to_string().contains("not a git repository").then(HashMap::new),
    };
    Some(
        String::from_utf8_lossy(&stdout)
            .split('\0')
            .filter_map(|rec| {
                let (meta, path) = rec.split_once('\t')?;
                Some((path.to_string(), meta.split(' ').next()?.to_string()))
            })
            .collect(),
    )
}

/// `prefix/rel`, or `rel` when `prefix` is empty.
fn join_rel(prefix: &str, rel: &str) -> String {
    if prefix.is_empty() {
        rel.to_string()
    } else {
        format!("{prefix}/{rel}")
    }
}

/// The first symlink among the cumulative prefixes of `rel` (`a`, `a/b`, …) under `prefix`.
fn first_link(ctx: &Ctx, prefix: &str, rel: &str) -> Option<String> {
    let mut cur = String::new();
    for seg in rel.split('/') {
        cur = join_rel(&cur, seg);
        if ctx.is_link(&join_rel(prefix, &cur)) {
            return Some(cur);
        }
    }
    None
}

fn check_marketplace(ctx: &Ctx, r: &mut CheckReport) {
    if let Some(l) = first_link(ctx, "", MARKETPLACE_JSON) {
        return r.violations.push(viol(Rule::Symlink, &l, "symlinks are refused"));
    }
    let dir = &ctx.root;
    let m = match read_json(&dir.join(MARKETPLACE_JSON)) {
        Ok(m) => m,
        Err(e) => return r.violations.push(viol(Rule::Malformed, MARKETPLACE_JSON, e)),
    };
    let mname = m.get("name").and_then(Value::as_str).unwrap_or("");
    if !valid_name(mname) {
        r.violations.push(viol(Rule::BadName, MARKETPLACE_JSON, format!("marketplace name {mname:?}")));
    }
    r.marketplace = Some(mname.to_string());
    let Some(entries) = m.get("plugins").and_then(Value::as_array) else {
        return r.violations.push(viol(Rule::Malformed, MARKETPLACE_JSON, "plugins is not an array"));
    };
    let entry_name = |e: &Value| e.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for e in entries {
        *seen.entry(entry_name(e)).or_default() += 1;
    }
    for e in entries {
        let name = entry_name(e);
        let skip = |r: &mut CheckReport, reason: String| r.skipped.push(Skipped { plugin: name.clone(), reason });
        let source = match e.get("source") {
            Some(Value::String(s)) if outside(s) => {
                r.violations.push(viol(Rule::PathOutside, MARKETPLACE_JSON, format!("plugin {name}: source {s} is outside the marketplace")));
                continue;
            }
            Some(Value::String(s)) if s.starts_with("./") => s.as_str(),
            Some(Value::Object(o)) => {
                match o.get("source").and_then(Value::as_str) {
                    Some("github") => match github_source(ctx, o) {
                        Ok((repo, git_ref, sha)) => match external_entry_fault(r, e, &name, seen[&name]) {
                            None => r.external.push(ExternalSource { plugin: name.clone(), repo, path: None, git_ref, sha }),
                            Some(v) => r.unchecked.push(Skipped { plugin: name.clone(), reason: crate::sync::check_failed(&v) }),
                        },
                        Err(Refused::Field(field)) => skip(r, format!("source is not a valid GitHub source ({field})")),
                        Err(Refused::Unchecked(why)) => {
                            r.unchecked.push(Skipped { plugin: name.clone(), reason: format!("the ref could not be checked ({why})") })
                        }
                    },
                    Some("git-subdir") => match git_subdir_source(ctx, o) {
                        Ok((repo, path, git_ref, sha)) => match external_entry_fault(r, e, &name, seen[&name]) {
                            None => r.external.push(ExternalSource { plugin: name.clone(), repo, path: Some(path), git_ref, sha }),
                            Some(v) => r.unchecked.push(Skipped { plugin: name.clone(), reason: crate::sync::check_failed(&v) }),
                        },
                        Err(Refused::Field(field)) => skip(r, format!("source is not a valid git-subdir source ({field})")),
                        Err(Refused::Unchecked(why)) => {
                            r.unchecked.push(Skipped { plugin: name.clone(), reason: format!("the ref could not be checked ({why})") })
                        }
                    },
                    t => skip(r, format!("source type {} is not supported", t.unwrap_or("none").chars().take(32).collect::<String>())),
                }
                continue;
            }
            _ => {
                skip(r, "source is not a relative path".into());
                continue;
            }
        };
        let prefix = segments(source).collect::<Vec<_>>().join("/");
        if !prefix.is_empty()
            && let Some(l) = first_link(ctx, "", &prefix)
        {
            r.violations.push(viol(Rule::Symlink, &l, format!("plugin {name}: symlinks are refused")));
            continue;
        }
        let mut p = check_plugin(ctx, prefix, false);
        if !valid_name(&name) {
            p.violations.push(viol(Rule::BadName, MARKETPLACE_JSON, format!("plugin entry name {name:?}")));
        }
        if name != p.name {
            p.violations.push(viol(Rule::BadName, MARKETPLACE_JSON, format!("plugin entry name {name:?} is not plugin.json name {:?}", p.name)));
        }
        if seen[&name] > 1 {
            p.violations.push(viol(Rule::BadName, MARKETPLACE_JSON, format!("plugin entry name {name:?} is listed more than once")));
        }
        if e.get("description").is_some_and(|d| !description_ok(d)) {
            p.violations.push(viol(Rule::BadDescription, MARKETPLACE_JSON, format!("plugin {name}: description is not 1-1024 characters")));
        }
        if let Some(v) = e.get("version") {
            match v.as_str().map(semver::Version::parse) {
                Some(Ok(ev)) => {
                    if semver::Version::parse(&p.version).is_ok_and(|pv| pv != ev) {
                        p.violations.push(viol(
                            Rule::VersionMismatch,
                            MARKETPLACE_JSON,
                            format!("plugin {name}: marketplace version {ev} is not plugin.json version {}", p.version),
                        ));
                    }
                }
                _ => p.violations.push(viol(Rule::BadVersion, MARKETPLACE_JSON, format!("plugin {name}: version is not semver"))),
            }
        }
        r.plugins.push(p);
    }
}

/// Why a GitHub object is not accepted: a bad field (a refused form), or a `ref` git could not check.
enum Refused {
    Field(&'static str),
    Unchecked(String),
}

/// PS§6.1: `(repo, ref, sha)` of a `"source": "github"` object, read in that order; `Field` names the first bad
/// field (see `ref_and_sha`).
fn github_source(ctx: &Ctx, o: &serde_json::Map<String, Value>) -> Result<(String, Option<String>, Option<String>), Refused> {
    let repo =
        o.get("repo").and_then(Value::as_str).filter(|r| crate::sync::clone_url(&format!("github:{r}")).is_ok()).ok_or(Refused::Field("repo"))?;
    let (git_ref, sha) = ref_and_sha(ctx, o)?;
    Ok((repo.to_string(), git_ref, sha))
}

/// design.md §4.3: `(repo, path, ref, sha)` of a `"source": "git-subdir"` object, read in that order. `url` is
/// `https://github.com/<owner>/<repo>[.git]` or `<owner>/<repo>`, the owner and the repository passing `clone_url`;
/// `repo` is `<owner>/<repo>` in each form.
fn git_subdir_source(ctx: &Ctx, o: &serde_json::Map<String, Value>) -> Result<(String, String, Option<String>, Option<String>), Refused> {
    let repo = o.get("url").and_then(Value::as_str).and_then(subdir_repo).ok_or(Refused::Field("url"))?;
    let path = o.get("path").and_then(Value::as_str).filter(|p| subdir_path_ok(p)).ok_or(Refused::Field("path"))?;
    let (git_ref, sha) = ref_and_sha(ctx, o)?;
    Ok((repo, path.to_string(), git_ref, sha))
}

/// `<owner>/<repo>` of a `git-subdir` `url`, or `None` for a value that is not an accepted form.
fn subdir_repo(url: &str) -> Option<String> {
    let repo = match url.strip_prefix("https://github.com/") {
        Some(rest) => rest.strip_suffix(".git").unwrap_or(rest),
        None => url,
    };
    crate::sync::clone_url(&format!("github:{repo}")).ok().map(|_| repo.to_string())
}

/// design.md §4.3: at most 255 characters; each segment is non-empty, is not `.`, `..` or `.git`, has no `\` and no
/// control character, and is usable on Windows (`windows_unsafe`). A leading or trailing `/` makes an empty segment.
fn subdir_path_ok(p: &str) -> bool {
    p.chars().count() <= 255
        && p.split('/').all(|seg| {
            !seg.is_empty()
                && seg != "."
                && seg != ".."
                && !is_dot_git(seg)
                && !seg.contains('\\')
                && !seg.chars().any(char::is_control)
                && !windows_unsafe(seg)
        })
}

/// The optional `ref` then `sha` of a GitHub object; `Field` names the first bad one. `ref` is checked by
/// `git check-ref-format refs/tags/<ref>`, bounded by `min(2 s, deadline)`: exit 0 accepts, exit 1 refuses, and each
/// other outcome (no start, a timeout, another exit) is `Unchecked`.
fn ref_and_sha(ctx: &Ctx, o: &serde_json::Map<String, Value>) -> Result<(Option<String>, Option<String>), Refused> {
    let field = Refused::Field;
    let git_ref = match o.get("ref") {
        None => None,
        Some(Value::String(s)) if !s.is_empty() && !s.starts_with('-') && !s.chars().any(char::is_control) => {
            let mut c = (ctx.git)(&ctx.root);
            c.args(["check-ref-format", &format!("refs/tags/{s}")]);
            match crate::sync::run_status(c, ctx.deadline.min(Instant::now() + Duration::from_secs(2))) {
                Ok(st) if st.success() => Some(s.clone()),
                Ok(st) if st.code() == Some(1) => return Err(field("ref")),
                Ok(st) => return Err(Refused::Unchecked(format!("git failed: {st}"))),
                Err(why) => return Err(Refused::Unchecked(why)),
            }
        }
        Some(_) => return Err(field("ref")),
    };
    let sha = match o.get("sha") {
        None => None,
        Some(Value::String(s)) if crate::sync::hex40(s) => Some(s.clone()),
        Some(_) => return Err(field("sha")),
    };
    Ok((git_ref, sha))
}

/// R1: the entry rules of an external entry that need no `plugin.json` (name, one entry, description, semver
/// version), as marketplace-level violations with the texts of a relative entry. The first fault, or `None`.
fn external_entry_fault(r: &mut CheckReport, e: &Value, name: &str, count: usize) -> Option<Violation> {
    let before = r.violations.len();
    if !valid_name(name) {
        r.violations.push(viol(Rule::BadName, MARKETPLACE_JSON, format!("plugin entry name {name:?}")));
    }
    if count > 1 {
        r.violations.push(viol(Rule::BadName, MARKETPLACE_JSON, format!("plugin entry name {name:?} is listed more than once")));
    }
    if e.get("description").is_some_and(|d| !description_ok(d)) {
        r.violations.push(viol(Rule::BadDescription, MARKETPLACE_JSON, format!("plugin {name}: description is not 1-1024 characters")));
    }
    if e.get("version").is_some_and(|v| v.as_str().map(semver::Version::parse).is_none_or(|p| p.is_err())) {
        r.violations.push(viol(Rule::BadVersion, MARKETPLACE_JSON, format!("plugin {name}: version is not semver")));
    }
    r.violations.get(before).cloned()
}

/// 1–64 of `[a-z0-9-]`, no leading, trailing or double `-`.
pub fn valid_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !s.contains("--")
}

fn description_ok(v: &Value) -> bool {
    v.as_str().is_some_and(|d| (1..=1024).contains(&d.chars().count()))
}

/// One top-level frontmatter key and its scalar value.
pub(crate) struct FmEntry {
    pub(crate) key: String,
    pub(crate) value: String,
}

/// The lines between a first `---` line (after an optional UTF-8 BOM) and the next `---` line; the first
/// returned line is line 2 of the file. `None` without a block.
pub(crate) fn frontmatter_lines(text: &str) -> Option<Vec<&str>> {
    let mut lines = text.strip_prefix('\u{FEFF}').unwrap_or(text).lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return None;
    }
    let body: Vec<&str> = lines.collect();
    let end = body.iter().position(|l| l.trim_end() == "---")?;
    Some(body[..end].to_vec())
}

/// `s` without one pair of matching quotes around it.
fn unquote(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 2 && (b[0] == b'"' || b[0] == b'\'') && b[b.len() - 1] == b[0] {
        &s[1..s.len() - 1]
    } else {
        s
    }
}

/// The top-level `key: value` entries of the frontmatter block.
pub(crate) fn frontmatter(text: &str) -> Option<Vec<FmEntry>> {
    let mut lines = frontmatter_lines(text)?;
    lines.insert(0, "---");
    let end = lines.len();
    let mut out = vec![];
    let mut i = 1;
    while i < end {
        let l = lines[i];
        let Some((k, rest)) = l.split_once(':').filter(|_| !l.starts_with([' ', '\t'])) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while j < end && lines[j].starts_with([' ', '\t']) {
            j += 1;
        }
        let cont: Vec<&str> = lines[i + 1..j].iter().map(|c| c.trim()).collect();
        let rest = rest.trim();
        let value = if rest.starts_with('>') {
            cont.join(" ")
        } else if rest.starts_with('|') {
            cont.join("\n")
        } else {
            let q = rest.len() >= 2 && ((rest.starts_with('"') && rest.ends_with('"')) || (rest.starts_with('\'') && rest.ends_with('\'')));
            if q {
                rest[1..rest.len() - 1].to_string()
            } else {
                rest.to_string()
            }
        };
        out.push(FmEntry { key: unquote(k.trim()).to_string(), value });
        i = j;
    }
    Some(out)
}

/// D8: a manifest path string that leaves the plugin, tested on the string on every OS. A `.git` segment
/// (any ASCII case) counts as outside: it names a repository's own data, never plugin content.
fn outside(s: &str) -> bool {
    let b = s.as_bytes();
    s.contains('\\')
        || s.starts_with('/')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || s.split('/').any(|seg| seg == ".." || is_dot_git(seg))
        || s.split('/').any(windows_unsafe)
}

/// A path segment `.git` in any ASCII case.
pub(crate) fn is_dot_git(seg: &str) -> bool {
    seg.eq_ignore_ascii_case(".git")
}

/// A path segment Windows cannot use as a plain file name: the part before its first `.` is a reserved device
/// name (`con`, `prn`, `aux`, `nul`, `com1`-`com9`, `lpt1`-`lpt9`, any ASCII case), or it contains `:`.
pub(crate) fn windows_unsafe(seg: &str) -> bool {
    let stem = seg.split('.').next().unwrap_or("");
    let b = stem.as_bytes();
    seg.contains(':')
        || ["con", "prn", "aux", "nul"].iter().any(|n| stem.eq_ignore_ascii_case(n))
        || (b.len() == 4 && (b[..3].eq_ignore_ascii_case(b"com") || b[..3].eq_ignore_ascii_case(b"lpt")) && matches!(b[3], b'1'..=b'9'))
}

/// The `/`-separated segments of an inside path string, without `.` and empty segments.
fn segments(s: &str) -> impl Iterator<Item = &str> {
    s.split('/').filter(|x| !x.is_empty() && *x != ".")
}

fn read_json(p: &Path) -> Result<Value, String> {
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// `external`: each copied file that is not a `file` item becomes an `external-file` item (PS§6.4).
fn check_plugin(ctx: &Ctx, prefix: String, external: bool) -> PluginReport {
    let mut dir = ctx.root.clone();
    for seg in segments(&prefix) {
        dir.push(seg);
    }
    let mut p = PluginReport {
        name: String::new(),
        version: String::new(),
        license: None,
        dir,
        violations: vec![],
        code: vec![],
        digest: None,
        copied: vec![],
        total_bytes: 0,
        rights: vec![],
    };
    if external && !prefix.is_empty() {
        // design.md §4.4: the folder of a subfolder plugin is read only when no segment of its path is a link.
        if let Some(l) = first_link(ctx, "", &prefix) {
            p.violations.push(viol(Rule::Symlink, &l, "symlinks are refused"));
            return p;
        }
        if !p.dir.is_dir() {
            p.violations.push(viol(Rule::Malformed, &prefix, "path is not a folder of the commit"));
            return p;
        }
    }
    if let Some(l) = first_link(ctx, &prefix, PLUGIN_JSON) {
        p.violations.push(viol(Rule::Symlink, &l, "symlinks are refused"));
        return p;
    }
    let pj = match read_json(&p.dir.join(PLUGIN_JSON)) {
        Ok(v) => v,
        Err(e) => {
            p.violations.push(viol(Rule::Malformed, PLUGIN_JSON, e));
            return p;
        }
    };
    p.name = pj.get("name").and_then(Value::as_str).unwrap_or("").to_string();
    p.version = pj.get("version").and_then(Value::as_str).unwrap_or("").to_string();
    if !valid_name(&p.name) {
        p.violations.push(viol(Rule::BadName, PLUGIN_JSON, format!("plugin name {:?}", p.name)));
    }
    if semver::Version::parse(&p.version).is_err() {
        p.violations.push(viol(Rule::BadVersion, PLUGIN_JSON, format!("version {:?} is not semver", p.version)));
    }
    if pj.get("description").is_some_and(|d| !description_ok(d)) {
        p.violations.push(viol(Rule::BadDescription, PLUGIN_JSON, "description is not 1-1024 characters"));
    }
    p.license = pj.get("license").and_then(Value::as_str).map(str::to_string);
    let named = named_paths(&pj, &mut p.violations);
    let named_of = |key: &str, default: &str| -> Vec<String> {
        std::iter::once(default.to_string()).chain(named.iter().filter(|(k, _)| *k == key).map(|(_, r)| r.clone())).collect()
    };

    let mut copied = BTreeSet::new();
    let mut links = BTreeSet::new();
    let roots = PARTS.iter().map(|s| s.to_string()).chain(named.iter().map(|(_, r)| r.clone())).filter(|r| !r.is_empty());
    for part in roots {
        let part = part.as_str();
        if !ctx.index.contains_key(&join_rel(&prefix, part)) && !exists_exact(&p.dir, part) {
            continue;
        }
        if let Some(l) = first_link(ctx, &prefix, part) {
            links.insert(l);
            continue;
        }
        let walk = walkdir::WalkDir::new(p.dir.join(part))
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_str().is_some_and(is_dot_git));
        for e in walk {
            let e = match e {
                Ok(e) => e,
                Err(err) => {
                    p.violations.push(viol(Rule::Malformed, part, err.to_string()));
                    continue;
                }
            };
            let rel = rel_of(&p.dir, e.path());
            if e.file_type().is_symlink() || ctx.is_link(&join_rel(&prefix, &rel)) {
                links.insert(rel);
            } else if e.file_type().is_file() {
                if rel.split('/').any(windows_unsafe) {
                    p.violations.push(viol(Rule::PathOutside, &rel, "path is not usable on Windows"));
                    continue;
                }
                copied.insert(rel);
            }
        }
    }
    for l in links {
        p.violations.push(viol(Rule::Symlink, &l, "symlinks are refused"));
    }
    p.copied = copied.into_iter().collect();

    // D1, D9: limits count raw bytes as stored (§15.6 note); the copied files are read normalized.
    // PH§6.7 (D19): `zygo/plugin.wasm` and the total of a plugin with a zygo part have larger limits.
    let mut files: Vec<(&str, Vec<u8>)> = vec![];
    let copied = p.copied.clone();
    let has_zygo = copied.iter().any(|c| in_zygo(c));
    for rel in &copied {
        let abs = p.dir.join(rel);
        let raw = std::fs::metadata(&abs).map(|m| m.len()).unwrap_or(0);
        p.total_bytes += raw;
        let limit = file_limit(rel);
        if raw > limit {
            p.violations.push(viol(Rule::FileTooLarge, rel, format!("{raw} bytes, limit {limit}")));
            continue;
        }
        let bytes = match std::fs::read(&abs) {
            Ok(b) => normalize(b),
            Err(e) => {
                p.violations.push(viol(Rule::Malformed, rel, e.to_string()));
                continue;
            }
        };
        files.push((rel, bytes));
    }
    let plugin_limit = plugin_limit(has_zygo);
    if p.total_bytes > plugin_limit {
        p.violations.push(viol(Rule::PluginTooLarge, ".", format!("{} bytes, limit {plugin_limit}", p.total_bytes)));
    }
    if has_zygo {
        check_zygo(&mut p, &files);
    }

    let skill_roots = named_of("skills", "skills");
    let hook_files = named_of("hooks", "hooks/hooks.json");
    let mcp_files = named_of("mcpServers", ".mcp.json");
    let lsp_files = named_of("lspServers", ".lsp.json");
    let style_roots = ["output-styles".to_string()];
    let under = |roots: &[String], rel: &str| roots.iter().any(|r| rel == r || rel.strip_prefix(r.as_str()).is_some_and(|x| x.starts_with('/')));
    for (rel, bytes) in &files {
        let rel = *rel;
        let text = String::from_utf8_lossy(bytes);
        if is_code_file(ctx, &join_rel(&prefix, rel), &p.dir.join(rel), rel) {
            p.code.push(CodeItem { path: rel.to_string(), kind: CodeKind::File, name: String::new(), data: bytes.clone(), line: None });
        }
        let json_kind = if under(&hook_files, rel) {
            Some(CodeKind::HookCommand)
        } else if under(&mcp_files, rel) {
            Some(CodeKind::McpServer)
        } else if under(&lsp_files, rel) {
            Some(CodeKind::LspServer)
        } else {
            None
        };
        if let Some(kind) = json_kind {
            match serde_json::from_slice::<Value>(bytes) {
                Ok(v) => {
                    let key = if kind == CodeKind::McpServer { "mcpServers" } else { "lspServers" };
                    let v = if kind == CodeKind::HookCommand { &v } else { v.get(key).filter(|m| m.is_object()).unwrap_or(&v) };
                    json_items(&mut p, rel, kind, v);
                }
                Err(e) => p.violations.push(viol(Rule::Malformed, rel, e.to_string())),
            }
        }
        if rel.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case("md")) {
            markdown_items(&mut p.code, rel, &text);
        }
        if let Some(skill) = skill_roots.iter().find_map(|root| skill_dir(root, rel)) {
            check_skill(&mut p.violations, rel, skill, &text);
        }
        // PS§6.4: each file under `output-styles/`, at any depth and with any suffix, is one item.
        if under(&style_roots, rel) {
            p.code.push(CodeItem { path: rel.to_string(), kind: CodeKind::OutputStyle, name: String::new(), data: bytes.clone(), line: None });
            check_style(&mut p.violations, rel, &text);
        }
    }
    for (key, kind) in [("hooks", CodeKind::HookCommand), ("mcpServers", CodeKind::McpServer), ("lspServers", CodeKind::LspServer)] {
        if let Some(v) = pj.get(key).filter(|v| v.is_object()) {
            json_items(&mut p, PLUGIN_JSON, kind, v);
        }
    }
    // A copied file that a code item names by path is code too: one pass over all items, one over the files it adds.
    let by_path: HashMap<&str, &Vec<u8>> = files.iter().map(|(r, b)| (*r, b)).collect();
    let mut code_files: BTreeSet<String> = p.code.iter().filter(|c| c.kind == CodeKind::File).map(|c| c.path.clone()).collect();
    let mut scan: Vec<CodeItem> = p.code.clone();
    for _ in 0..2 {
        let mut added = vec![];
        for c in &scan {
            let base = if c.kind == CodeKind::File { c.path.rsplit_once('/').map_or("", |(d, _)| d) } else { "" };
            for t in ref_texts(c) {
                for r in named_refs(&t, base) {
                    if let Some(b) = by_path.get(r.as_str())
                        && code_files.insert(r.clone())
                    {
                        added.push(CodeItem { path: r, kind: CodeKind::File, name: String::new(), data: (*b).clone(), line: None });
                    }
                }
            }
        }
        p.code.extend(added.iter().cloned());
        scan = added;
    }
    // PS§6.4: an external plugin's code covers each byte it delivers. A file over the limit is a violation, not an item.
    // A file that has an `output-style`, `zygo-manifest` or `zygo-wasm` item is covered by it.
    if external {
        let styled: BTreeSet<&str> = p
            .code
            .iter()
            .filter(|c| matches!(c.kind, CodeKind::OutputStyle | CodeKind::ZygoManifest | CodeKind::ZygoWasm))
            .map(|c| c.path.as_str())
            .collect();
        let mut extra = vec![];
        for (rel, bytes) in &files {
            if !code_files.contains(*rel) && !styled.contains(*rel) {
                extra.push(CodeItem { path: rel.to_string(), kind: CodeKind::ExternalFile, name: String::new(), data: bytes.clone(), line: None });
            }
        }
        p.code.extend(extra);
    }
    p.code.sort();
    if !p.code.is_empty() {
        p.digest = Some(code_digest(&p.code));
    }
    p
}

/// The `plugin.json` keys whose string values name plugin paths (D9).
const PATH_KEYS: &[&str] = &["hooks", "mcpServers", "lspServers", "commands", "agents", "skills"];

/// D8: each string path in a `PATH_KEYS` field, as `(key, plugin-relative path)`; outside strings are violations.
fn named_paths(pj: &Value, out: &mut Vec<Violation>) -> Vec<(&'static str, String)> {
    let mut named = vec![];
    for key in PATH_KEYS {
        let strs: Vec<&str> = match pj.get(*key) {
            Some(Value::String(s)) => vec![s],
            Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
            _ => continue,
        };
        for s in strs {
            if outside(s) {
                out.push(viol(Rule::PathOutside, PLUGIN_JSON, format!("{key}: {s} is outside the plugin")));
            } else {
                named.push((*key, segments(s).collect::<Vec<_>>().join("/")));
            }
        }
    }
    named
}

/// Hook commands in a hooks value, or servers in a name → server map (`kind` says which), as code items.
fn json_items(p: &mut PluginReport, rel: &str, kind: CodeKind, v: &Value) {
    let item = |name: &str, data: Vec<u8>| CodeItem { path: rel.to_string(), kind, name: name.to_string(), data, line: None };
    if kind == CodeKind::HookCommand {
        for (name, c) in hook_commands(v) {
            check_root_refs(&mut p.violations, rel, c);
            p.code.push(item(&name, c.as_bytes().to_vec()));
        }
        return;
    }
    let Some(map) = v.as_object() else { return };
    for (name, srv) in map {
        let Some(srv) = srv.as_object() else { continue };
        let g = |k: &str| srv.get(k).cloned().unwrap_or(Value::Null);
        let args: Vec<&str> = srv.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        let command = srv.get("command").and_then(Value::as_str);
        for x in command.into_iter().chain(args.iter().copied()) {
            check_root_refs(&mut p.violations, rel, x);
        }
        let mut env: Vec<(&String, &Value)> = srv.get("env").and_then(Value::as_object).map(|m| m.iter().collect()).unwrap_or_default();
        env.sort_by_key(|kv| kv.0);
        let env: Vec<Value> = env.into_iter().map(|(k, v)| serde_json::json!([k, v])).collect();
        let mut headers: Vec<&String> = srv.get("headers").and_then(Value::as_object).map(|m| m.keys().collect()).unwrap_or_default();
        headers.sort();
        let data = serde_json::json!([g("type"), g("command"), g("args"), g("cwd"), g("url"), env, headers]);
        p.code.push(item(name, serde_json::to_vec(&data).unwrap_or_default()));
    }
}

/// Inline `` !`…` `` spans (across lines too), ```` ```! ```` blocks indented up to 3 spaces (to a closing fence
/// of at least as many backticks, or end of file), and the whole frontmatter block when it has a `hooks` or
/// `allowed-tools` key (quoted or not) at column 0.
fn markdown_items(code: &mut Vec<CodeItem>, rel: &str, text: &str) {
    static SPAN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"!`([^`]+)`").unwrap());
    static OPEN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^ {0,3}(`{3,})!").unwrap());
    static KEY: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"^["']?(hooks|allowed-tools)["']?\s*:"#).unwrap());
    let mut item = |kind, data: String, line: usize| {
        code.push(CodeItem { path: rel.to_string(), kind, name: String::new(), data: data.into_bytes(), line: Some(line as u32 + 1) });
    };
    let mut lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        if let Some(n) = OPEN.captures(lines[i]).map(|c| c[1].len()) {
            let close = |l: &str| {
                let t = l.trim_start_matches(' ');
                let ticks = t.len() - t.trim_start_matches('`').len();
                l.len() - t.len() <= 3 && ticks >= n && t[ticks..].trim().is_empty()
            };
            let end = (i + 1..lines.len()).find(|&j| close(lines[j])).unwrap_or(lines.len());
            item(CodeKind::ShellBlock, lines[i + 1..end].join("\n"), i);
            // Block lines are not prose: blank them before looking for spans.
            let stop = (end + 1).min(lines.len());
            for l in &mut lines[i..stop] {
                *l = "";
            }
            i = end + 1;
            continue;
        }
        i += 1;
    }
    let prose = lines.join("\n");
    for c in SPAN.captures_iter(&prose) {
        item(CodeKind::InlineShell, c[1].to_string(), prose[..c.get(0).unwrap().start()].matches('\n').count());
    }
    let Some(block) = frontmatter_lines(text) else { return };
    let keys: Vec<(usize, bool)> = block.iter().enumerate().filter_map(|(i, l)| KEY.captures(l).map(|c| (i, &c[1] == "hooks"))).collect();
    if let Some(&(first, _)) = keys.first() {
        let kind = if keys.iter().any(|k| k.1) { CodeKind::FrontmatterHooks } else { CodeKind::FrontmatterAllowedTools };
        item(kind, block.join("\n"), first + 1);
    }
}

/// Every `command` string in an object with `"type": "command"`, at any depth, with its name: the JSON
/// `[event, matcher]` (event = the nearest enclosing key other than `hooks` whose value is an array;
/// matcher = the nearest enclosing `matcher`, else null).
fn hook_commands(v: &Value) -> Vec<(String, &str)> {
    let mut out = vec![];
    fn walk<'a>(v: &'a Value, event: &'a str, matcher: &'a Value, out: &mut Vec<(String, &'a str)>) {
        match v {
            Value::Object(m) => {
                let matcher = m.get("matcher").unwrap_or(matcher);
                if m.get("type").and_then(Value::as_str) == Some("command")
                    && let Some(c) = m.get("command").and_then(Value::as_str)
                {
                    out.push((serde_json::json!([event, matcher]).to_string(), c));
                }
                for (k, x) in m {
                    walk(x, if x.is_array() && k != "hooks" { k } else { event }, matcher, out);
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, event, matcher, out)),
            _ => {}
        }
    }
    walk(v, "", &Value::Null, &mut out);
    out
}

/// `${CLAUDE_PLUGIN_ROOT}/<path>` or `$CLAUDE_PLUGIN_ROOT/<path>`, quotes allowed around the variable and the
/// path; group 1 is the path up to whitespace, a quote or a shell operator.
static ROOT_REF: LazyLock<regex::Regex> =
    LazyLock::new(|| regex::Regex::new(r#"\$(?:\{CLAUDE_PLUGIN_ROOT\}|CLAUDE_PLUGIN_ROOT\b)["']?/["']?([^\s"'`;|&<>()]*)"#).unwrap());
/// `./<path>` at the start of a word; group 1 is the path.
static DOT_REF: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#"(?:^|[\s"'=(:;|&])\./([^\s"'`;|&<>()]+)"#).unwrap());

/// D8: the path after each plugin-root reference must stay inside.
fn check_root_refs(out: &mut Vec<Violation>, rel: &str, s: &str) {
    for c in ROOT_REF.captures_iter(s) {
        if outside(&c[1]) {
            out.push(viol(Rule::PathOutside, rel, format!("{} is outside the plugin", &c[0])));
        }
    }
}

/// Plugin-relative paths `text` names by a plugin-root reference or `./` (from the plugin root, and from
/// `base`, the referencing file's directory, when it has one).
fn named_refs(text: &str, base: &str) -> Vec<String> {
    let mut out = vec![];
    let mut add = |s: &str| {
        for c in [s, s.trim_end_matches(['.', ',', ':'])] {
            if !outside(c) {
                out.push(segments(c).collect::<Vec<_>>().join("/"));
            }
        }
    };
    for c in ROOT_REF.captures_iter(text) {
        add(&c[1]);
    }
    for c in DOT_REF.captures_iter(text) {
        add(&c[1]);
        if !base.is_empty() {
            add(&format!("{base}/{}", &c[1]));
        }
    }
    out
}

/// The strings of an item that may name a file: a server's command and args, else the item's text.
fn ref_texts(c: &CodeItem) -> Vec<String> {
    if !matches!(c.kind, CodeKind::McpServer | CodeKind::LspServer) {
        return vec![String::from_utf8_lossy(&c.data).into_owned()];
    }
    let v: Value = serde_json::from_slice(&c.data).unwrap_or_default();
    let args: Vec<&str> = v.get(2).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    v.get(1).and_then(Value::as_str).into_iter().chain(args).map(str::to_string).collect()
}

const SCRIPT_EXTS: &[&str] = &["sh", "bash", "zsh", "py", "js", "mjs", "ts", "rb", "pl", "ps1", "bat", "cmd"];

/// D4: `opencode/plugin.js`, a file under `scripts/` or `bin/`, an executable, or a script extension.
fn is_code_file(ctx: &Ctx, key: &str, abs: &Path, rel: &str) -> bool {
    let ext = rel.rsplit('/').next().and_then(|f| f.rsplit_once('.')).map(|(_, e)| e);
    rel == "opencode/plugin.js"
        || rel.starts_with("scripts/")
        || rel.starts_with("bin/")
        || ext.is_some_and(|e| SCRIPT_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
        || executable(ctx, key, abs)
}

/// D5: the Unix mode bits; elsewhere the git index mode `100755`.
#[cfg(unix)]
fn executable(_ctx: &Ctx, _key: &str, abs: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(abs).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}
#[cfg(not(unix))]
fn executable(ctx: &Ctx, key: &str, _abs: &Path) -> bool {
    ctx.index.get(key).is_some_and(|m| m == "100755")
}

/// D3: `SHA-256("zygo-code-digest-v1\n" ‖ f(kind) ‖ f(path) ‖ f(name) ‖ f(data) …)` over the sorted items,
/// `f(x) = u64_le(len x) ‖ x`; lower-case hex.
pub fn code_digest(items: &[CodeItem]) -> String {
    let mut sorted = items.to_vec();
    sorted.sort();
    let mut h = Sha256::new();
    h.update(b"zygo-code-digest-v1\n");
    for i in &sorted {
        for x in [i.kind.as_str().as_bytes(), i.path.as_bytes(), i.name.as_bytes(), &i.data] {
            h.update((x.len() as u64).to_le_bytes());
            h.update(x);
        }
    }
    hex::encode(h.finalize())
}

/// `<skill>` when `rel` is `<root>/<skill>/SKILL.md`.
fn skill_dir<'a>(root: &str, rel: &'a str) -> Option<&'a str> {
    let rest = rel.strip_prefix(root)?.strip_prefix('/')?;
    let (skill, file) = rest.split_once('/')?;
    (file == "SKILL.md").then_some(skill)
}

fn check_skill(out: &mut Vec<Violation>, rel: &str, skill: &str, text: &str) {
    if !valid_name(skill) {
        out.push(viol(Rule::BadName, rel, format!("skill name {skill:?}")));
    }
    let fm = frontmatter(text).unwrap_or_default();
    let get = |k: &str| fm.iter().find(|e| e.key == k).map(|e| e.value.as_str());
    if get("name") != Some(skill) {
        out.push(viol(Rule::NameNotDir, rel, format!("skill name {:?} is not its directory {skill:?}", get("name").unwrap_or(""))));
    }
    if !get("description").is_some_and(|d| (1..=1024).contains(&d.chars().count())) {
        out.push(viol(Rule::BadDescription, rel, "description is not 1-1024 characters"));
    }
}

/// D5: the name of a style file (`.md` under `output-styles/`) holds no `·`, `(`, `)` or control character, so it
/// cannot fake a field or a mark in a `plugins list` row.
fn check_style(out: &mut Vec<Violation>, rel: &str, text: &str) {
    if !rel.ends_with(".md") {
        return;
    }
    let name = crate::style::style_name(rel, text);
    if name.chars().any(|c| matches!(c, '·' | '(' | ')') || c.is_control()) {
        out.push(viol(Rule::BadName, rel, format!("style name {name:?} holds `·`, `(`, `)` or a control character")));
    }
}

const FILE_LIMIT: u64 = 1_048_576;
const PLUGIN_LIMIT: u64 = 4_194_304;
/// PH§6.7 (D19): the limit of `zygo/plugin.wasm` and of the total of a plugin with a zygo part.
const WASM_LIMIT: u64 = 16 * 1_048_576;
const ZYGO_PLUGIN_LIMIT: u64 = 20 * 1_048_576;

/// The raw-byte limit of the copied file `rel`: 16 MiB for `zygo/plugin.wasm`, 1 MiB for every other file.
pub(crate) fn file_limit(rel: &str) -> u64 {
    if rel == ZYGO_WASM {
        WASM_LIMIT
    } else {
        FILE_LIMIT
    }
}

/// The raw-byte limit of a whole plugin: 20 MiB with a zygo part, else the 4 MiB of §15.6.
pub(crate) fn plugin_limit(has_zygo: bool) -> u64 {
    if has_zygo {
        ZYGO_PLUGIN_LIMIT
    } else {
        PLUGIN_LIMIT
    }
}

/// A plugin-relative path of the zygo part: `zygo` itself or a path under `zygo/`.
pub(crate) fn in_zygo(rel: &str) -> bool {
    rel.strip_prefix(ZYGO_DIR).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}

/// PH§6.7, PH§6.16: the zygo part of `p` (whose copied files under the limits are `files`). The manifest parses; its
/// name and version equal `plugin.json` (the marketplace check holds the entry name equal to it); its `wasm` file is
/// a copied file under `zygo/` and a valid component whose exports and imports `rights::check` accepts. The manifest
/// and the `.wasm` file become code items; the manifest's rights go to `p.rights`.
fn check_zygo(p: &mut PluginReport, files: &[(&str, Vec<u8>)]) {
    let file = |rel: &str| files.iter().find(|(r, _)| *r == rel).map(|(_, b)| b);
    let Some(text) = file(ZYGO_MANIFEST) else {
        if !p.copied.iter().any(|c| c == ZYGO_MANIFEST) {
            p.violations.push(viol(Rule::Malformed, ZYGO_MANIFEST, "a plugin with a zygo folder needs zygo/plugin.toml"));
        }
        return;
    };
    let item = |kind, path: &str, data: &[u8]| CodeItem { path: path.to_string(), kind, name: String::new(), data: data.to_vec(), line: None };
    p.code.push(item(CodeKind::ZygoManifest, ZYGO_MANIFEST, text));
    let m: zygo_plugin_host::Manifest =
        match std::str::from_utf8(text).map_err(|e| e.to_string()).and_then(|t| toml::from_str(t).map_err(|e| e.to_string())) {
            Ok(m) => m,
            Err(e) => return p.violations.push(viol(Rule::Malformed, ZYGO_MANIFEST, e.trim_end().to_string())),
        };
    if m.name != p.name {
        p.violations.push(viol(Rule::BadName, ZYGO_MANIFEST, format!("manifest name {:?} is not plugin.json name {:?}", m.name, p.name)));
    }
    if m.version != p.version {
        p.violations.push(viol(
            Rule::VersionMismatch,
            ZYGO_MANIFEST,
            format!("manifest version {:?} is not plugin.json version {:?}", m.version, p.version),
        ));
    }
    p.rights = zygo_plugin_host::rights::approval_lines(&m);
    let wasm_rel = match wasm_path(&m.wasm) {
        Some(w) if p.copied.contains(&w) => w,
        _ => return p.violations.push(viol(Rule::Malformed, ZYGO_MANIFEST, format!("wasm {:?} is not a file of the zygo folder", m.wasm))),
    };
    // A file over its limit is a violation already, and is not read.
    let Some(wasm) = file(&wasm_rel) else { return };
    p.code.push(item(CodeKind::ZygoWasm, &wasm_rel, wasm));
    let inspected = match zygo_plugin_host::inspect(wasm) {
        Ok(i) => i,
        Err(e) => return p.violations.push(viol(Rule::BadComponent, &wasm_rel, e.to_string())),
    };
    for e in zygo_plugin_host::rights::check(&m, &inspected) {
        p.violations.push(viol(Rule::Rights, &wasm_rel, e));
    }
}

/// `zygo/<wasm>` for a manifest `wasm` that is a plain relative path, else `None`.
pub fn wasm_path(wasm: &str) -> Option<String> {
    let ok = !wasm.is_empty() && !wasm.contains('\\') && wasm.split('/').all(|s| !s.is_empty() && s != "." && s != "..");
    ok.then(|| format!("{ZYGO_DIR}/{wasm}"))
}

/// D1: a text file (no NUL in its first 8000 bytes) is read with each CRLF as LF; any other file raw.
fn normalize(b: Vec<u8>) -> Vec<u8> {
    if b[..b.len().min(8000)].contains(&0) {
        return b;
    }
    let mut out = Vec::with_capacity(b.len());
    for (i, &c) in b.iter().enumerate() {
        if !(c == b'\r' && b.get(i + 1) == Some(&b'\n')) {
            out.push(c);
        }
    }
    out
}

/// `/`-separated path of `abs` relative to `base`.
fn rel_of(base: &Path, abs: &Path) -> String {
    let rel = abs.strip_prefix(base).unwrap_or(abs);
    rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(rel: &str, text: &str) -> Vec<Violation> {
        let mut v = vec![];
        check_style(&mut v, rel, text);
        v
    }

    #[test]
    fn style_name_quoted_key_is_found() {
        let fm = frontmatter("---\n\"name\": Fancy\n'description': x\n---\n").unwrap();
        assert_eq!(fm[0].key, "name");
        assert_eq!(fm[0].value, "Fancy");
        assert_eq!(fm[1].key, "description");
        let odd = frontmatter("---\n\"name': Fancy\n---\n").unwrap();
        assert_eq!(odd[0].key, "\"name'");
    }

    #[test]
    fn style_name_with_row_separators_is_refused() {
        for name in ["a · source: x", "a (forced", "a)", "a\tb", "a\u{7}b"] {
            let v = bad("output-styles/s.md", &format!("---\nname: \"{name}\"\n---\n"));
            assert_eq!(v.len(), 1, "{name:?}");
            assert_eq!(v[0].rule, Rule::BadName);
            assert_eq!(v[0].path, "output-styles/s.md");
        }
        assert!(bad("output-styles/a (x).md", "Be plain.\n").len() == 1);
    }

    #[test]
    fn style_name_plain_is_accepted() {
        assert!(bad("output-styles/s.md", "---\n\"name\": Fancy\n---\n").is_empty());
        assert!(bad("output-styles/notes.txt", "(x) · y").is_empty());
    }
}
