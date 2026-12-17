use std::cell::RefCell;
use std::io::Write;
use std::path::Path;
use std::time::Duration;

use serde_json::{json, Value};
use zygo_config::ResultsConfig;
use zygo_core::esc;
use zygo_core::hook::{error_line, HookInput, HookOutput, HookReply};
use zygo_core::module::{owner, Contribution, Toggles};
use zygo_core::overrides::Overrides;
use zygo_core::paths::Paths;
use zygo_core::session_dir::SessionDir;
use zygo_core::session_view::SessionView;
use zygo_core::Agent;
use zygo_plugin_host::session::Session;
use zygo_plugin_host::{Call, Outcome, Point, Reply};
use zygo_results::kind::sniff;
use zygo_results::shape::{self, command, Filter, Filtered, ShapeInput, Shaped, Shaper, MIN_SAVING_BYTES, SHAPE_MAX_BYTES};
use zygo_results::view::{shaped_view, shaped_view_named, size_view};
use zygo_results::{view, Kind, Store, Stored};
use zygo_usage::{TrimRow, UntrimmedRow};
use zygo_work::hooks::units_on_session;
use zygo_work::log::{self, Kind as LogKind, LogLine};

use crate::pre_compact::flag_path;
use crate::session_start::mechanics_with_overrides;

/// §10.1: the tools whose result text is trimmed.
const HOOKED: [&str; 5] = ["Bash", "Read", "Grep", "Glob", "WebFetch"];

/// Reads `ZYGO_SESSION_DIR` and the user's paths (the usage database, the plugin cache) from the environment; loads no
/// config.
pub fn run(input: &HookInput) -> anyhow::Result<HookOutput> {
    let Some(dir) = SessionDir::from_env() else { return Ok(HookOutput::None) };
    trim_in_paths(input, &dir, &Paths::from_env(), &TrimOpts::default())
}

/// [`trim_in_with`] with the shaping filters of the session's plugins (plugin host design PH§6.3 row "Shaping
/// filter"): the usage database is that of `paths`. The plugins are opened only for an output that the eligibility
/// rules send to the shaping pipeline; with no plugin the output is that of [`trim_in_with`].
pub fn trim_in_paths(input: &HookInput, dir: &SessionDir, paths: &Paths, opts: &TrimOpts) -> anyhow::Result<HookOutput> {
    trim_flagged(input, dir, &paths.usage_db, Some(paths), opts)
}

/// A shaping filter of a plugin: each call goes through the session, which counts its faults (PH§6.5). A fault, or
/// a reply of another kind, is no match and no view.
struct PluginFilter<'s> {
    session: &'s RefCell<Session>,
    c: zygo_plugin_host::Contribution,
    /// The contribution name after the scrub of plugin text (PH§6.16).
    name: String,
    /// True when the plugin is its first-party identity (D64).
    first_party: bool,
}

impl Filter for PluginFilter<'_> {
    fn name(&self) -> &str {
        &self.name
    }

    /// The plugin name of a first-party plugin; empty for a plugin of another source, so a filter of a plugin named
    /// `zygo-shaping` that is not the first-party one never takes the place of a core step (D64).
    fn plugin(&self) -> &str {
        if self.first_party {
            &self.c.plugin
        } else {
            ""
        }
    }

    fn matches(&mut self, command: &str) -> bool {
        let call = Call::FilterMatches { command: command.to_string() };
        matches!(self.session.borrow_mut().call(&self.c, call), Outcome::Contributed(Reply::Matches(true)))
    }

    fn shape(&mut self, command: &str, output: &str) -> Option<String> {
        let call = Call::FilterShape { command: command.to_string(), output: output.to_string() };
        match self.session.borrow_mut().call(&self.c, call) {
            Outcome::Contributed(Reply::Shape(view)) => view,
            _ => None,
        }
    }
}

/// `filenames` as one text, one name per line; `None` unless it is an array of strings.
fn joined_names(resp: &Value) -> Option<String> {
    let names = resp.get("filenames")?.as_array()?;
    let mut out = Vec::with_capacity(names.len());
    for n in names {
        out.push(n.as_str()?);
    }
    Some(out.join("\n"))
}

/// The one text field of a tool response that is measured and trimmed; `None` when the tool or shape is not hooked.
fn text_of(tool: &str, resp: &Value) -> Option<String> {
    let field = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    match tool.to_ascii_lowercase().as_str() {
        "bash" => {
            if resp.get("isImage").and_then(Value::as_bool) == Some(true) {
                return None;
            }
            field(resp, "stdout")
        }
        "read" => {
            if resp.get("type").and_then(Value::as_str) != Some("text") {
                return None;
            }
            field(resp.get("file")?, "content")
        }
        "grep" => match resp.get("mode").and_then(Value::as_str)? {
            "content" => field(resp, "content"),
            "files_with_matches" => joined_names(resp),
            _ => None,
        },
        "glob" => joined_names(resp),
        "webfetch" => field(resp, "result"),
        _ => None,
    }
}

/// `resp` with the measured text replaced by `view`; every other field is copied unchanged.
fn with_view(tool: &str, resp: &Value, view: &str) -> Value {
    let mut out = resp.clone();
    let files = |out: &mut Value| {
        let names: Vec<Value> = view.lines().map(|l| json!(l)).collect();
        out["numFiles"] = json!(names.len());
        out["filenames"] = Value::Array(names);
    };
    match tool.to_ascii_lowercase().as_str() {
        "bash" => out["stdout"] = json!(view),
        "read" => out["file"]["content"] = json!(view),
        "grep" if resp.get("mode").and_then(Value::as_str) == Some("content") => out["content"] = json!(view),
        "grep" | "glob" => files(&mut out),
        "webfetch" => out["result"] = json!(view),
        _ => {}
    }
    out
}

/// The tool name and measured text of a hooked `PostToolUse` input.
fn target(input: &HookInput) -> Option<(String, String)> {
    if input.event.as_deref() != Some("PostToolUse") {
        return None;
    }
    let tool = input.tool_name.as_deref()?;
    if !HOOKED.iter().any(|h| h.eq_ignore_ascii_case(tool)) {
        return None;
    }
    let text = text_of(tool, input.raw.get("tool_response")?)?;
    Some((tool.to_owned(), text))
}

/// O§7.8: whether a hook output with `stderr` "" leaves the model no stderr text. True: the hook shapes both
/// streams, sets `stderr` to "" and counts both; false selects "When PO2 fails". O§17 PO2 and the PO2 row of
/// `docs/premises.md` (Claude Code 2.1.332): the hook input carried stderr merged into `stdout` with `stderr` "",
/// and the replaced `stdout` removed the error text; the run did not observe whether `stderr` "" removes a
/// non-empty `stderr`.
pub const PO2_STDERR_CLEARED: bool = true;

/// O§7.13: whether a `PostToolUseFailure` hook output replaces the text the model sees after a failed Bash call.
/// False, as the PO1 row of `docs/premises.md` (failed, Claude Code 2.1.332): `trim` ignores that event and the
/// launcher registers no `trim` under it, so a failed Bash call passes unchanged.
pub const PO1_HOLDS: bool = false;

/// Options of the trim hook.
#[derive(Debug, Clone, Copy)]
pub struct TrimOpts {
    /// O§7.11, O-C10: how long the usage write may wait in total, on a busy database, before the row is dropped.
    pub db_bound: Duration,
    /// O§7.8: true shapes stdout and stderr together and clears `stderr`; false shapes stdout only.
    pub stderr_cleared: bool,
    /// Test seam: steps 1-4 panic (`ZYGO_TEST_SHAPE_PANIC=1`).
    #[cfg(feature = "test-hooks")]
    pub shape_panic: bool,
}

impl Default for TrimOpts {
    fn default() -> Self {
        TrimOpts {
            db_bound: zygo_usage::store::HOOK_DB_BOUND,
            stderr_cleared: PO2_STDERR_CLEARED,
            #[cfg(feature = "test-hooks")]
            shape_panic: std::env::var_os("ZYGO_TEST_SHAPE_PANIC").is_some_and(|v| v == "1"),
        }
    }
}

/// §10.1: store a result over the threshold in the session's results directory and return the head/tail view in its place;
/// first takes the subagent's re-inject flag and adds the mechanics text as `additionalContext` (T§9.2 item 2).
pub fn trim_in(input: &HookInput, dir: &SessionDir, usage_db: &Path) -> anyhow::Result<HookOutput> {
    trim_in_with(input, dir, usage_db, &TrimOpts::default())
}

/// The O§7.2 raw text: `stdout`, then `[stderr]` and `stderr` on a line of their own when `stderr` is not empty.
fn compose(stdout: &str, stderr: &str) -> String {
    let mut raw = stdout.to_string();
    if !stderr.is_empty() {
        if !raw.is_empty() && !raw.ends_with('\n') {
            raw.push('\n');
        }
        raw.push_str("[stderr]\n");
        raw.push_str(stderr);
    }
    raw
}

/// O§7.10: steps 1-4 and the filters under `catch_unwind`; a panic gives the raw text with only the size view. The
/// session's plugins are opened from `plugins` inside the guard, and only when the output has a command.
#[cfg_attr(not(feature = "test-hooks"), allow(unused_variables))]
fn shape_guarded(src: &str, si: &ShapeInput, cmd: Option<&str>, plugins: Option<(&SessionDir, &Paths)>, opts: &TrimOpts) -> (Shaped, Filtered) {
    // Test seam: the built `zygo-shaping` loads outside the guard, so a missing build stops the test.
    #[cfg(feature = "test-hooks")]
    if cmd.is_some() {
        test_default_set::load();
    }
    let steps = || {
        #[cfg(feature = "test-hooks")]
        if opts.shape_panic {
            panic!("forced by ZYGO_TEST_SHAPE_PANIC");
        }
        let session = if src.len() >= zygo_results::shape::MIN_SAVING_BYTES {
            plugins
                .zip(cmd)
                .filter(|((dir, _), _)| {
                    zygo_core::plugin_set::ActiveSet::load(dir)
                        .is_some_and(|a| zygo_plugin_host::session::active_declares_point(dir, &a, Point::Filter, None))
                })
                .and_then(|((dir, paths), _)| crate::plugin_session(dir, paths))
                .map(RefCell::new)
        } else {
            None
        };
        let mut filters: Vec<Box<dyn Filter + '_>> = plugin_filters(session.as_ref()).into_iter().map(|f| Box::new(f) as Box<dyn Filter>).collect();
        #[cfg(feature = "test-hooks")]
        if cmd.is_some() && !filters.iter().any(|f| shape::filter::place(&**f).is_some()) {
            filters.extend(test_default_set::filters());
        }
        let mut dyns: Vec<&mut dyn Filter> = filters.iter_mut().map(|f| &mut **f as &mut dyn Filter).collect();
        shape::run_with(src, si, cmd.unwrap_or(""), &mut dyns)
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(steps)).unwrap_or_else(|_| (size_only(src, si.threshold), Filtered::default()))
}

/// The shaping filters of the session's plugins, in the order of PH§6.3: none when there is no session.
fn plugin_filters(session: Option<&RefCell<Session>>) -> Vec<PluginFilter<'_>> {
    let Some(session) = session else { return Vec::new() };
    let (contributions, first_party) = {
        let s = session.borrow();
        let contributions = s.contributions(Point::Filter, &|t| crate::toggle_on(&s, t));
        let first_party: Vec<bool> = contributions.iter().map(|c| s.is_first_party(&c.plugin)).collect();
        (contributions, first_party)
    };
    contributions.into_iter().zip(first_party).map(|(c, first_party)| PluginFilter { session, name: esc(&c.name), c, first_party }).collect()
}

/// Test seam (feature `test-hooks`; no other build has it): the filters of `zygo-shaping` (PH-20) from the plugin of
/// the default set built from `plugins/` (`sh scripts/build-plugins.sh`, into `$ZYGO_PLUGINS_DIR`, else
/// `target/plugins` of this repository). A trim with a command whose session gives no filter of `zygo-shaping` (no
/// `plugins.json`, or none with the plugin) shapes with them, so a shaping test holds the bytes of a launch with the
/// default set (plugin host design PH§6.13). The plugin is loaded once in each process, from its precompiled file
/// (`target/plugins-cwasm/`, named by a hash of the `.wasm`; a debug build compiles the component in seconds), and
/// called with no deadline.
#[cfg(feature = "test-hooks")]
pub mod test_default_set {
    use std::hash::{Hash, Hasher};
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex, OnceLock};

    use zygo_plugin_host::cache::Cache;
    use zygo_plugin_host::{
        Call, Contribution, Epoch, Host, HostOpts, LoadedSet, Manifest, MemoryFaults, MemoryLog, Outcome, PluginSource, Point, Reply,
    };
    use zygo_results::shape::{Filter, SHAPING_PLUGIN};

    /// The folder of the built plugins: `$ZYGO_PLUGINS_DIR`, else `target/plugins` of this repository.
    pub fn built_dir() -> PathBuf {
        match std::env::var_os("ZYGO_PLUGINS_DIR") {
            Some(d) if !d.is_empty() => PathBuf::from(d),
            _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/plugins"),
        }
    }

    /// A filter of the built `zygo-shaping`.
    struct Built {
        c: Contribution,
    }

    impl Filter for Built {
        fn name(&self) -> &str {
            &self.c.name
        }

        fn plugin(&self) -> &str {
            &self.c.plugin
        }

        fn matches(&mut self, command: &str) -> bool {
            let call = Call::FilterMatches { command: command.to_string() };
            matches!(set().0.lock().unwrap_or_else(|e| e.into_inner()).call(&self.c, call), Outcome::Contributed(Reply::Matches(true)))
        }

        fn shape(&mut self, command: &str, output: &str) -> Option<String> {
            let call = Call::FilterShape { command: command.to_string(), output: output.to_string() };
            match set().0.lock().unwrap_or_else(|e| e.into_inner()).call(&self.c, call) {
                Outcome::Contributed(Reply::Shape(view)) => view,
                _ => None,
            }
        }
    }

    /// The filters of `zygo-shaping`, in the order of its manifest.
    pub fn filters() -> Vec<Box<dyn Filter>> {
        set()
            .1
            .iter()
            .map(|name| {
                let c = Contribution { plugin: SHAPING_PLUGIN.to_string(), point: Point::Filter, name: name.clone() };
                Box::new(Built { c }) as Box<dyn Filter>
            })
            .collect()
    }

    /// Loads the built plugin once in this process.
    pub fn load() {
        set();
    }

    /// The built `zygo-shaping`, loaded once in this process. A plugin that is not built, or that does not load,
    /// stops the test with a line that names the build command.
    fn set() -> &'static (Mutex<LoadedSet>, Vec<String>) {
        static SET: OnceLock<(Mutex<LoadedSet>, Vec<String>)> = OnceLock::new();
        SET.get_or_init(|| {
            let folder = built_dir().join(SHAPING_PLUGIN);
            let read = |rel: &str| {
                std::fs::read(folder.join(rel)).unwrap_or_else(|e| {
                    panic!("{}: {e}: the default set is not built; run `sh scripts/build-plugins.sh`", folder.join(rel).display())
                })
            };
            let manifest: Manifest =
                toml::from_slice(&read("zygo/plugin.toml")).unwrap_or_else(|e| panic!("{}: {e}", folder.join("zygo/plugin.toml").display()));
            let filter_names = manifest.contributes.filters.clone();
            let wasm = read("zygo/plugin.wasm");
            let mut h = std::collections::hash_map::DefaultHasher::new();
            wasm.hash(&mut h);
            let digest = format!("shaping{:016x}{}", h.finish(), wasm.len());
            let source = PluginSource { marketplace: "built".into(), manifest, wasm, digest };
            let host = Host::new(HostOpts { log: Arc::new(MemoryLog::default()), epoch: Epoch::Manual }).expect("the plugin engine");
            let cache = Cache::new(&built_dir().with_file_name("plugins-cwasm"));
            let set = host.load_set_cached(vec![source], &cache, Box::new(MemoryFaults::default()));
            assert!(set.lines.is_empty(), "the built zygo-shaping did not load: {:?}", set.lines);
            (Mutex::new(set), filter_names)
        })
    }
}

/// Step 5 only, on `src` (O§7.3 above `SHAPE_MAX_BYTES`, O§7.10 on a panic).
fn size_only(src: &str, threshold: u64) -> Shaped {
    let over = src.len() as u64 > threshold;
    Shaped { text: src.to_string(), steps: vec![], shaper: over.then_some(Shaper::Size), size_view: over }
}

/// A result that may get a view: the stored raw text, the counted bytes, and the shaping result (`None` on the shape-off path).
struct Pending {
    raw: String,
    counted: u64,
    shaped: Option<Shaped>,
    command: Option<String>,
    /// The `trims.shaper` value: the name of a `Shaper`, or of the filter that made the last change.
    shaper: String,
    /// The names of the filters that changed the text, after the core steps in the shaped marker.
    filters: Vec<String>,
    clear_stderr: bool,
    /// The kind sniffed on stdout (O§7.3); `None` on the shape-off path, where the stored kind is that of stdout.
    kind: Option<Kind>,
}

/// An eligible tool output that passed without producing a replacement view (D11).
struct Untrimmed {
    kind: Kind,
    command: Option<String>,
    bytes: u64,
}

enum Plan {
    Trim(Pending),
    Untrimmed(Untrimmed),
}

/// O§7.1, O§7.2, O§9: routes the call to the shape-on or shape-off path, or to an untrimmed observation when no
/// replacement view applies. On the shape-on path, below `SHAPE_MAX_BYTES`, the session's plugins are opened from
/// `plugins` for their filters (PH§6.3): the eligibility rules of today come first.
fn plan(input: &HookInput, text: String, sv: &SessionView, threshold: u64, plugins: Option<(&SessionDir, &Paths)>, opts: &TrimOpts) -> Plan {
    let bash = input.tool_name.as_deref().is_some_and(|t| t.eq_ignore_ascii_case("bash"));
    let cmd = input.tool_input.as_ref().and_then(|t| t.get("command")).and_then(Value::as_str);
    let parsed = cmd.filter(|_| bash).map(command::parse);
    let command = bash.then(|| parsed.as_ref().map_or_else(|| "other".to_string(), |p| p.name.clone()));
    if !bash || !sv.shape || parsed.as_ref().is_some_and(|p| p.file_printer) {
        let bytes = text.len() as u64;
        if bytes <= threshold {
            return Plan::Untrimmed(Untrimmed { kind: sniff(text.as_bytes()), command, bytes });
        }
        return Plan::Trim(Pending {
            counted: bytes,
            raw: text,
            shaped: None,
            command,
            shaper: Shaper::Size.as_str().into(),
            filters: Vec::new(),
            clear_stderr: false,
            kind: None,
        });
    }
    // Only a string `stderr` is read and cleared; any other value stays in the output as it is.
    let stderr = input.raw.get("tool_response").and_then(|r| r.get("stderr")).and_then(Value::as_str);
    let raw = compose(&text, stderr.unwrap_or(""));
    let src = if opts.stderr_cleared { raw.as_str() } else { text.as_str() };
    let si = ShapeInput { parsed, kind: sniff(text.as_bytes()), threshold };
    // O§7.3: the bound is on the raw text in both branches.
    let (shaped, filtered) =
        if raw.len() > SHAPE_MAX_BYTES { (size_only(src, threshold), Filtered::default()) } else { shape_guarded(src, &si, cmd, plugins, opts) };
    let counted = src.len() as u64;
    let shaper = match filtered.names.last() {
        Some(name) if filtered.last => Some(name.clone()),
        _ => shaped.shaper.map(|s| s.as_str().into()),
    };
    let Some(shaper) = shaper else {
        return Plan::Untrimmed(Untrimmed { kind: si.kind, command, bytes: counted });
    };
    let clear_stderr = opts.stderr_cleared && stderr.is_some();
    Plan::Trim(Pending { raw, counted, shaped: Some(shaped), command, shaper, filters: filtered.names, clear_stderr, kind: Some(si.kind) })
}

/// O§7.8: the view of `p` with the marker of `s`, the stored raw text; the marker names the core steps, then the
/// filters.
fn view_for(p: &Pending, s: &Stored, cfg: &ResultsConfig) -> String {
    match &p.shaped {
        None => view(s, cfg),
        Some(sh) if sh.size_view => size_view(&sh.text, s, cfg),
        Some(sh) if p.filters.is_empty() => shaped_view(&sh.steps, &sh.text, s),
        Some(sh) => {
            let names: Vec<&str> = sh.steps.iter().map(|s| s.as_str()).chain(p.filters.iter().map(String::as_str)).collect();
            shaped_view_named(&names, &sh.text, s)
        }
    }
}

/// Shape off: the view is smaller than the text. Shape on: the O§7.8 use rule, on the final view.
fn used(p: &Pending, tool: &str, cfg: &ResultsConfig) -> bool {
    // The marker length does not depend on the id's value, so a placeholder id sizes the view.
    let preview = Stored {
        id: "0".repeat(26),
        tool: tool.to_string(),
        bytes: p.raw.len() as u64,
        lines: p.raw.lines().count() as u64,
        kind: Kind::Text,
        created_at: 0,
        session: None,
        data: p.raw.as_bytes().to_vec(),
    };
    let pv = view_for(p, &preview, cfg).len() as u64;
    if p.shaped.is_none() {
        pv < p.counted
    } else {
        p.counted.saturating_sub(pv) >= MIN_SAVING_BYTES as u64
    }
}

/// T§9.2 item 2: the flag first, then the trim of §10.1, O§7.8.
pub fn trim_in_with(input: &HookInput, dir: &SessionDir, usage_db: &Path, opts: &TrimOpts) -> anyhow::Result<HookOutput> {
    trim_flagged(input, dir, usage_db, None, opts)
}

/// [`trim_in_with`], with the plugins of `paths` when it is `Some`.
fn trim_flagged(input: &HookInput, dir: &SessionDir, usage_db: &Path, paths: Option<&Paths>, opts: &TrimOpts) -> anyhow::Result<HookOutput> {
    let m = take_flag(input, dir)?;
    match trim_out(input, dir, usage_db, paths, opts) {
        Ok(updated) => Ok(with_context(input.agent, updated, m)),
        Err(e) if m.is_some() => {
            error_line(&format!("{e:#}"));
            Ok(with_context(input.agent, None, m))
        }
        Err(e) => Err(e),
    }
}

/// T§9.2 item 2: for a `PostToolUse` input whose `agent_id` passes `flag_path`, removes the flag and returns M.
/// No flag, or a flag that cannot be stat'ed or removed, gives `None`; a stat error other than NotFound or a failed
/// remove writes one stderr line (T§14 item 2). The rule of `pre_compact`'s flag (FX-37): `reinject/` must be a real
/// folder, not a link, and the flag a regular file; any other entry is not a flag (no text, no removal, one stderr
/// line). On unix `reinject/` is opened once with `O_DIRECTORY | O_NOFOLLOW` and the flag is checked with `fstatat`
/// (`AT_SYMLINK_NOFOLLOW`, so it is never opened and a FIFO cannot make the hook wait) and removed with `unlinkat`,
/// both through that handle.
fn take_flag(input: &HookInput, dir: &SessionDir) -> anyhow::Result<Option<String>> {
    if input.event.as_deref() != Some("PostToolUse") {
        return Ok(None);
    }
    let Some(id) = input.agent_id.as_deref() else { return Ok(None) };
    let Some(p) = flag_path(dir, id) else { return Ok(None) };
    let not_taken = |why: String| {
        error_line(&format!("trim: cannot remove {}: {why}", p.display()));
        Ok(None)
    };
    let missing = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
    #[cfg(unix)]
    {
        let r = dir.reinject();
        let folder = match crate::pre_compact::at::open_folder(&r) {
            Ok(f) => f,
            Err(e) if missing(&e) => return Ok(None),
            Err(e) => return not_taken(format!("{}: {e}", r.display())),
        };
        match crate::pre_compact::at::is_regular(&folder, id) {
            Ok(true) => {}
            Ok(false) => return not_taken("is not a regular file".into()),
            Err(e) if missing(&e) => return Ok(None),
            Err(e) => return not_taken(e.to_string()),
        }
        let v = SessionView::load(dir)?;
        match crate::pre_compact::at::unlink(&folder, id) {
            Ok(()) => Ok(Some(mechanics_with_overrides(dir, &v))),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => not_taken(e.to_string()),
        }
    }
    #[cfg(not(unix))]
    {
        use crate::session_start::{folder_state, Folder};
        match std::fs::symlink_metadata(&p) {
            Ok(m) if m.is_file() => {}
            Ok(_) => return not_taken("is not a regular file".into()),
            Err(e) if missing(&e) => return Ok(None),
            Err(e) => return not_taken(e.to_string()),
        }
        if !matches!(folder_state(&dir.reinject()), Folder::Usable) {
            return not_taken(format!("{}: is a link or not a folder", dir.reinject().display()));
        }
        let v = SessionView::load(dir)?;
        match std::fs::remove_file(&p) {
            Ok(()) => Ok(Some(mechanics_with_overrides(dir, &v))),
            Err(e) if missing(&e) => Ok(None),
            Err(e) => not_taken(e.to_string()),
        }
    }
}

/// The hook output of the updated tool output `updated` with the context text `m`, rendered for `agent`: a tool
/// output reply when `updated` is `Some`, a `PostToolUse` context reply when only `m` is, else nothing.
fn with_context(agent: Agent, updated: Option<Value>, m: Option<String>) -> HookOutput {
    let render = agent.spec().hook_output;
    match (updated, m) {
        (Some(u), m) => HookOutput::Json(render(&HookReply::ToolOutput { output: &u, context: m.as_deref() })),
        (None, Some(m)) => HookOutput::Json(render(&HookReply::Context { event: "PostToolUse", text: &m })),
        (None, None) => HookOutput::None,
    }
}

/// §10.1, O§7.8: store a result in the session's results directory and return its shaped or head/tail view in its place.
fn trim_out(input: &HookInput, dir: &SessionDir, usage_db: &Path, paths: Option<&Paths>, opts: &TrimOpts) -> anyhow::Result<Option<Value>> {
    let Some((tool, text)) = target(input) else { return Ok(None) };
    let sv = SessionView::load(dir)?;
    // §17.1: `overrides.json` is read on every call.
    let ov = Overrides::load(dir);
    let threshold = ov.results_threshold.unwrap_or(sv.trim_threshold_bytes);
    // FM§6.1, HC§6.3: the toggle of the module of this hook, through `Toggles`, with the sources overrides and view only
    // (the hook loads no config).
    let no_config = |_: &str| None;
    let view = || Some(&sv);
    let overrides = || Some(&ov);
    let toggles = Toggles::new(&no_config, &view, &overrides);
    if !owner(Contribution::Hook, "trim").is_some_and(|m| toggles.on(m)) {
        return Ok(None);
    }
    let p = match plan(input, text, &sv, threshold, paths.map(|p| (dir, p)), opts) {
        Plan::Trim(p) => p,
        Plan::Untrimmed(u) => {
            record_untrimmed(usage_db, opts, &sv.session, input.agent_id.as_deref(), &tool, u);
            return Ok(None);
        }
    };
    let cfg = ResultsConfig { trim_threshold_bytes: threshold, head_lines: sv.head_lines, tail_lines: sv.tail_lines, shape: sv.shape };
    if !used(&p, &tool, &cfg) {
        let u = Untrimmed { kind: p.kind.unwrap_or_else(|| sniff(p.raw.as_bytes())), command: p.command, bytes: p.counted };
        record_untrimmed(usage_db, opts, &sv.session, input.agent_id.as_deref(), &tool, u);
        return Ok(None);
    }
    // C3: the store's own error text holds paths, so the error is a fixed text.
    let stored =
        Store::put(&dir.results(), &tool, Some(&sv.session), p.raw.as_bytes()).map_err(|_| anyhow::anyhow!("cannot store the tool result"))?;
    let v = view_for(&p, &stored, &cfg);
    let ts = time::OffsetDateTime::now_utc().unix_timestamp();
    if tool.eq_ignore_ascii_case("Bash") && p.shaped.as_ref().is_some_and(|sh| !sh.size_view) && zygo_work::hooks::learn_capture_enabled(dir) {
        record_shaped_meta(dir, &stored.id, &sv.session, p.command.as_deref(), &p.shaper, ts);
    }
    let row = TrimRow {
        ts,
        session: sv.session,
        agent_id: input.agent_id.clone(),
        tool: tool.clone(),
        kind: p.kind.unwrap_or(stored.kind).as_str().into(),
        stored_bytes: p.counted,
        view_bytes: v.len() as u64,
        result_id: Some(stored.id.clone()),
        command: p.command.clone(),
        shaper: Some(p.shaper.clone()),
    };
    // C6, O§7.11: busy past the bound or broken: no row, the view stands.
    if zygo_usage::Store::open_bounded_total(usage_db, opts.db_bound).and_then(|u| u.insert_trim(&row)).is_err() {
        note("usage store unavailable");
    }
    let cwd = input.raw.get("cwd").and_then(Value::as_str).unwrap_or(".");
    // An `agent_id` that is present but not a string names no agent: no line, as in N24's hooks.
    let agent = match input.raw.get("agent_id") {
        None => Some("main"),
        Some(_) => input.agent_id.as_deref(),
    };
    if let Some(agent) = agent
        && units_on_session(dir, Path::new(cwd))
        && log::append(&dir.work(), agent, &LogLine { n: 0, ts, kind: LogKind::Trimmed }).is_err()
    {
        note("work log unavailable");
    }
    let resp = input.raw.get("tool_response").cloned().unwrap_or(Value::Null);
    let mut updated = with_view(&tool, &resp, &v);
    if p.clear_stderr {
        updated["stderr"] = json!("");
    }
    Ok(Some(updated))
}

/// Records one closed-list untrimmed observation under the bounded non-blocking database open (D11).
/// Fails open when `usage.db` is missing, on an older schema without `untrimmed`, or past `opts.db_bound`.
fn record_untrimmed(usage_db: &Path, opts: &TrimOpts, session: &str, agent_id: Option<&str>, tool: &str, u: Untrimmed) {
    if !usage_db.exists() {
        return;
    }
    let row = UntrimmedRow {
        ts: time::OffsetDateTime::now_utc().unix_timestamp(),
        session: session.to_string(),
        agent_id: agent_id.map(str::to_owned),
        tool: tool.to_string(),
        kind: u.kind.as_str().into(),
        command: u.command,
        bytes: u.bytes,
    };
    let _ = zygo_usage::Store::open_bounded_total(usage_db, opts.db_bound).and_then(|s| s.insert_untrimmed(&row));
}

/// One fixed stderr line; never tool output (C3).
fn note(msg: &str) {
    let _ = writeln!(std::io::stderr(), "zygo hook: {msg}");
}

/// Records shaped `Bash` result metadata in `learn-state/shaped/<id>.json` (`0600`) when `learn.capture` is active,
/// allowing `result_view`/`result_search` to identify the shaper and command even if `usage.db` was busy (D5, D12).
fn record_shaped_meta(dir: &SessionDir, result_id: &str, session: &str, command: Option<&str>, shaper: &str, ts: i64) {
    if !zygo_results::is_id(result_id) {
        return;
    }
    let shaped_dir = dir.root.join("learn-state").join("shaped");
    match std::fs::symlink_metadata(&shaped_dir) {
        Ok(m) if m.file_type().is_symlink() || !m.file_type().is_dir() => return,
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut b = std::fs::DirBuilder::new();
            b.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                b.mode(0o700);
            }
            if b.create(&shaped_dir).is_err() {
                return;
            }
        }
        Err(_) => return,
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&shaped_dir, std::fs::Permissions::from_mode(0o700));
    }
    let target = shaped_dir.join(format!("{result_id}.json"));
    if let Ok(m) = std::fs::symlink_metadata(&target)
        && (m.file_type().is_symlink() || !m.file_type().is_file())
    {
        return;
    }
    let payload = json!({
        "session": session,
        "command": command,
        "shaper": shaper,
        "ts": ts,
    });
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let _ = zygo_core::session_dir::write_atomic(&target, &bytes);
    }
}
