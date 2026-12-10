//! The `zygo/` part of a marketplace plugin (plugin host design PH§6.7, PH§6.11, PH§6.16): the check, the store, the
//! code items, the snapshot, `zygo_part::read` and the approval text. The marketplaces are local git repositories; the
//! components are made from WAT text by `zygo_plugin_host::testing::component`. No network, no environment mutation.

mod common;

use common::*;
use zygo_core::Agent;
use zygo_plugin_host::testing::component;
use zygo_plugin_host::{rights, Manifest};
use zygo_plugins::check::{check_dir, CheckReport, CodeKind, Rule};
use zygo_plugins::select::selection;
use zygo_plugins::snapshot::{approval_of, Approval};
use zygo_plugins::store::{entry_dir, inspect, state};
use zygo_plugins::{approve, zygo_part};

const MIB: usize = 1_048_576;

/// A component that exports the hook point and imports nothing. `$n` changes its bytes and nothing else.
fn hook_component(n: u32) -> Vec<u8> {
    component(&format!(
        r#"(module
  (memory (export "memory") 1)
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
  (func (export "zygo:host/hook@1.0.0#on-hook") (param i32 i32 i32 i32 i32 i32) (result i32) i32.const {n})
)"#,
        n = 1024 + n
    ))
}

/// `hook_component` with a data segment of `size` bytes: a component over the 1 MiB limit of other files.
fn big_component(size: usize) -> Vec<u8> {
    component(&format!(
        r#"(module
  (memory (export "memory") 64)
  (data (i32.const 65536) "{}")
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
  (func (export "zygo:host/hook@1.0.0#on-hook") (param i32 i32 i32 i32 i32 i32) (result i32) i32.const 1024)
)"#,
        "z".repeat(size)
    ))
}

/// The manifest of plugin `zp` 1.0.0: one hook, the rights `exec tmux` and `git`, the roots `repo:read` and
/// `workspace`.
const MANIFEST: &str = r#"name = "zp"
version = "1.0.0"
interface = [1]
wasm = "plugin.wasm"
exec = ["tmux"]
git = true
fs = ["data", "repo:read", "workspace"]

[contributes]
hooks = ["h"]
"#;

/// Plugin `zp` with a valid `zygo/` part.
fn zp() -> PluginSpec {
    PluginSpec::new("zp").file("zygo/plugin.toml", MANIFEST).file("zygo/plugin.wasm", hook_component(0))
}

/// Plugin `zp` with `rel` replaced by `bytes`.
fn zp_with(rel: &'static str, bytes: impl AsRef<[u8]>) -> PluginSpec {
    let mut s = zp();
    s.files.retain(|(r, _)| *r != rel);
    s.file(rel, bytes)
}

/// The report of the one plugin of the marketplace `fx/origin`.
fn check_market(fx: &Fx) -> CheckReport {
    let r = check_dir(&fx.path("origin"));
    assert!(r.violations.is_empty(), "{}", r.render());
    assert_eq!(r.plugins.len(), 1, "{}", r.render());
    r
}

/// The marketplace `team` with `spec` at `fx/origin`, synced once: the paths and the sync failures.
fn sync_market(fx: &Fx, spec: PluginSpec) -> (zygo_core::paths::Paths, Vec<(String, String)>) {
    let r = build_market(fx, "origin", &[spec]);
    let cfg = merged(fx, &mp("team", &r.src(), "v1.0.0", None, &["zp"]), None);
    let paths = paths(fx);
    let rep = zygo_plugins::sync::sync_with(&cfg, &paths, WIDE_TOTAL, &opts(fx));
    (paths, rep.failures)
}

/// `spec` fails the check with `rule` at `path`, the sync reports it, and the store holds no copy of it.
fn refused(spec: PluginSpec, rule: Rule, path: &str) -> CheckReport {
    let fx = Fx::new();
    let (paths, failures) = sync_market(&fx, spec);
    let r = check_market(&fx);
    let p = &r.plugins[0];
    assert!(!p.ok(), "{}", r.render());
    assert!(p.violations.iter().any(|v| v.rule == rule && v.path == path), "want {rule:?} at {path}:\n{}", r.render());
    assert!(failures.iter().any(|(id, _)| id == "team:zp"), "{failures:?}");
    assert!(state(&paths.plugin_store).plugins.iter().all(|p| p.entry.plugin != "zp"), "a failed plugin is not stored");
    assert!(!paths.plugin_store.join("team/zp").exists(), "no staged copy is left");
    r
}

#[test]
fn a_plugin_with_a_valid_zygo_part_passes_the_check_and_is_stored() {
    let fx = Fx::new();
    let (paths, failures) = sync_market(&fx, zp());
    assert!(failures.is_empty(), "{failures:?}");
    let r = check_market(&fx);
    assert!(r.ok(), "{}", r.render());
    let e = entry_of(&paths, "team", "zp");
    assert!(e.files.contains_key("zygo/plugin.toml") && e.files.contains_key("zygo/plugin.wasm"), "{:?}", e.files.keys());
    assert_eq!(e.digest, r.plugins[0].digest);
    assert!(inspect(&paths.plugin_store, &e).is_ok());
}

#[test]
fn the_check_fails_for_a_manifest_that_does_not_parse() {
    refused(zp_with("zygo/plugin.toml", "name = \"zp\"\nversion = ["), Rule::Malformed, "zygo/plugin.toml");
    refused(zp_with("zygo/plugin.toml", "name = \"zp\"\nversion = \"1.0.0\"\n"), Rule::Malformed, "zygo/plugin.toml");
    refused(PluginSpec::new("zp").file("zygo/plugin.wasm", hook_component(0)), Rule::Malformed, "zygo/plugin.toml");
}

/// A component that exports the proxy-stage point and imports nothing.
fn stage_component() -> Vec<u8> {
    component(
        r#"(module
  (memory (export "memory") 1)
  (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) i32.const 4096)
  (func (export "zygo:host/proxy-stage@1.0.0#on-request") (param i32 i32 i32 i32 i32 i32 i32 i32 i32 i32) (result i32) i32.const 1024)
  (func (export "zygo:host/proxy-stage@1.0.0#on-response") (param i32 i32 i32 i32 i32 i32 i32) (result i32) i32.const 1024)
)"#,
    )
}

#[test] // D4, D18: `concurrent` is a bool and needs a proxy-stage contribution
fn concurrent_takes_a_bool_and_the_check_refuses_a_text() {
    let with = |v: &str| {
        let manifest = MANIFEST.replace("git = true\n", &format!("git = true\nconcurrent = {v}\n")).replace("hooks = [\"h\"]", "stages = [\"s\"]");
        let mut spec = zp_with("zygo/plugin.wasm", stage_component());
        spec.files.retain(|(r, _)| *r != "zygo/plugin.toml");
        spec.file("zygo/plugin.toml", manifest)
    };
    let fx = Fx::new();
    let (_, failures) = sync_market(&fx, with("true"));
    assert!(failures.is_empty(), "{failures:?}");
    assert!(check_market(&fx).ok());
    refused(with("\"yes\""), Rule::Malformed, "zygo/plugin.toml");
}

#[test] // D18: the check refuses `concurrent` on a plugin with no proxy-stage contribution
fn concurrent_without_a_stage_is_refused_by_the_check() {
    let r =
        refused(zp_with("zygo/plugin.toml", MANIFEST.replace("git = true\n", "git = true\nconcurrent = true\n")), Rule::Rights, "zygo/plugin.wasm");
    assert!(r.render().contains("concurrent = true and no proxy-stage contribution"), "{}", r.render());
}

#[test]
fn the_check_fails_for_a_name_that_differs_from_the_entry() {
    let r = refused(zp_with("zygo/plugin.toml", MANIFEST.replace("name = \"zp\"", "name = \"other\"")), Rule::BadName, "zygo/plugin.toml");
    assert!(r.render().contains("\"other\""), "{}", r.render());
}

#[test]
fn the_check_fails_for_a_version_that_differs_from_plugin_json() {
    refused(zp_with("zygo/plugin.toml", MANIFEST.replace("version = \"1.0.0\"", "version = \"1.0.1\"")), Rule::VersionMismatch, "zygo/plugin.toml");
}

#[test]
fn the_check_fails_for_a_wasm_file_that_is_not_a_component() {
    refused(zp_with("zygo/plugin.wasm", b"\0asm\x01\0\0\0"), Rule::BadComponent, "zygo/plugin.wasm");
    refused(zp_with("zygo/plugin.wasm", b"not wasm"), Rule::BadComponent, "zygo/plugin.wasm");
    refused(zp_with("zygo/plugin.toml", MANIFEST.replace("wasm = \"plugin.wasm\"", "wasm = \"gone.wasm\"")), Rule::Malformed, "zygo/plugin.toml");
}

#[test]
fn the_check_fails_for_an_export_that_rights_check_reports() {
    let r = refused(zp_with("zygo/plugin.toml", MANIFEST.replace("hooks = [\"h\"]", "tools = [\"t\"]")), Rule::Rights, "zygo/plugin.wasm");
    let n = r.plugins[0].violations.iter().filter(|v| v.rule == Rule::Rights).count();
    assert_eq!(n, 2, "the hook export and the missing tool export:\n{}", r.render());
}

#[test]
fn the_check_fails_for_an_import_that_rights_check_reports() {
    let exec = component("(component (import \"zygo:host/exec@1.0.0\" (instance)))");
    let manifest = "name = \"zp\"\nversion = \"1.0.0\"\ninterface = [1]\nwasm = \"plugin.wasm\"\n";
    let mut spec = zp_with("zygo/plugin.wasm", &exec);
    spec.files.retain(|(r, _)| *r != "zygo/plugin.toml");
    let r = refused(spec.file("zygo/plugin.toml", manifest), Rule::Rights, "zygo/plugin.wasm");
    assert!(r.render().contains("zygo:host/exec@1.0.0"), "{}", r.render());

    let net = component("(component (import \"wasi:sockets/tcp@0.2.12\" (instance)))");
    let mut spec = zp_with("zygo/plugin.wasm", &net);
    spec.files.retain(|(r, _)| *r != "zygo/plugin.toml");
    refused(spec.file("zygo/plugin.toml", manifest), Rule::Rights, "zygo/plugin.wasm");
}

#[test]
fn the_check_fails_for_a_plugin_wasm_over_16_mib() {
    refused(zp_with("zygo/plugin.wasm", vec![0u8; 16 * MIB + 1]), Rule::FileTooLarge, "zygo/plugin.wasm");
}

#[test]
fn the_check_fails_for_a_plugin_total_over_20_mib() {
    let mut spec = zp_with("zygo/plugin.wasm", vec![0u8; 15 * MIB]);
    for f in ["scripts/a", "scripts/b", "scripts/c", "scripts/d", "scripts/e", "scripts/f"] {
        spec = spec.file(f, vec![b'#'; MIB]);
    }
    let r = refused(spec, Rule::PluginTooLarge, ".");
    assert!(r.plugins[0].violations.iter().all(|v| v.rule != Rule::FileTooLarge), "{}", r.render());
}

#[test]
fn the_check_fails_for_another_file_over_1_mib() {
    refused(zp().file("zygo/extra.wasm", vec![0u8; MIB + 1]), Rule::FileTooLarge, "zygo/extra.wasm");
    refused(zp().file("skills/hello/big.txt", vec![b'a'; MIB + 1]), Rule::FileTooLarge, "skills/hello/big.txt");
}

#[test]
fn the_manifest_and_the_wasm_file_are_code_items_and_change_the_digest() {
    let fx = Fx::new();
    let dir = fx.path("zp");
    let write_plugin = |manifest: &str, wasm: &[u8]| {
        fx.write("zp/.claude-plugin/plugin.json", r#"{"name":"zp","version":"1.0.0","description":"Demo plugin"}"#);
        fx.write("zp/zygo/plugin.toml", manifest);
        fx.write("zp/zygo/plugin.wasm", wasm);
    };
    write_plugin(MANIFEST, &hook_component(0));
    let r = check_dir(&dir);
    assert!(r.ok(), "{}", r.render());
    let p = &r.plugins[0];
    let kinds: Vec<(CodeKind, &str)> = p.code.iter().map(|c| (c.kind, c.path.as_str())).collect();
    assert!(kinds.contains(&(CodeKind::ZygoManifest, "zygo/plugin.toml")), "{}", r.render());
    assert!(kinds.contains(&(CodeKind::ZygoWasm, "zygo/plugin.wasm")), "{}", r.render());
    let first = p.digest.clone().expect("a plugin with a zygo part always has code");

    write_plugin(&MANIFEST.replace("exec = [\"tmux\"]", "exec = [\"tmux\", \"open\"]"), &hook_component(0));
    let second = check_dir(&dir).plugins[0].digest.clone().unwrap();
    assert_ne!(first, second, "the manifest enters the digest");

    write_plugin(MANIFEST, &hook_component(1));
    let third = check_dir(&dir).plugins[0].digest.clone().unwrap();
    assert_ne!(first, third, "the wasm file enters the digest");
    assert_ne!(second, third);
}

#[test]
fn the_client_snapshot_holds_no_zygo_folder() {
    let fx = Fx::new();
    let (paths, cfg) = stored(&fx, &[zp()], "");
    approve(&paths, "team", "zp");
    let session = fx.path("session");
    let s = snap(&paths, &session, "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    assert!(s.lines.is_empty() && s.details.is_empty(), "{:?} {:?}", s.lines, s.details);
    let files = tree(&session.join("plugins/zp"));
    assert!(files.contains("skills/hello/SKILL.md"), "{files:?}");
    assert!(files.iter().all(|f| !f.starts_with("zygo/")), "{files:?}");
    assert!(!session.join("plugins/zp/zygo").exists());
}

#[test]
fn zygo_part_read_reads_a_stored_wasm_over_1_mib_and_refuses_a_changed_one() {
    let fx = Fx::new();
    let wasm = big_component(MIB + MIB / 2);
    assert!(wasm.len() > MIB, "{}", wasm.len());
    let (paths, _cfg) = stored(&fx, &[zp_with("zygo/plugin.wasm", &wasm), PluginSpec::new("plain")], "");
    let e = entry_of(&paths, "team", "zp");
    let part = zygo_part::read(&paths.plugin_store, &e).expect("read").expect("a zygo part");
    assert_eq!(part.wasm, wasm);
    assert_eq!(part.manifest.name, "zp");
    assert_eq!(part.manifest.exec, vec!["tmux".to_string()]);
    assert_eq!(Some(part.digest.clone()), e.digest);

    let plain = entry_of(&paths, "team", "plain");
    assert!(zygo_part::read(&paths.plugin_store, &plain).expect("read").is_none());

    let stored_wasm = entry_dir(&paths.plugin_store, &e).join("zygo/plugin.wasm");
    let mut changed = wasm.clone();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    std::fs::write(&stored_wasm, &changed).unwrap();
    assert!(zygo_part::read(&paths.plugin_store, &e).is_err(), "a changed wasm file is refused");

    std::fs::write(&stored_wasm, &wasm).unwrap();
    assert!(zygo_part::read(&paths.plugin_store, &e).is_ok());
    let toml = entry_dir(&paths.plugin_store, &e).join("zygo/plugin.toml");
    std::fs::write(&toml, MANIFEST.replace("git = true", "git = false")).unwrap();
    assert!(zygo_part::read(&paths.plugin_store, &e).is_err(), "a changed manifest is refused");
}

#[test]
fn the_approval_text_holds_each_line_of_approval_lines() {
    let fx = Fx::new();
    let (paths, _cfg) = stored(&fx, &[zp()], "");
    let e = entry_of(&paths, "team", "zp");
    let report = inspect(&paths.plugin_store, &e).unwrap();
    let text = approve::approval_text(&report);
    let manifest: Manifest = toml::from_str(MANIFEST).unwrap();
    let lines = rights::approval_lines(&manifest);
    assert_eq!(lines, vec!["right exec tmux", "right git (any folder)", "right fs repo:read", "right fs workspace"]);
    for l in &lines {
        assert!(text.lines().any(|t| t.trim() == l), "{l:?} missing from:\n{text}");
    }
    assert!(!text.contains("right fs data"), "{text}");
}

#[test]
fn a_plugin_of_a_third_party_marketplace_is_never_pre_approved() {
    let fx = Fx::new();
    let (paths, _cfg) = stored(&fx, &[zp()], "");
    let digest = digest(&paths, "team", "zp");
    // The user's own config lists the digest as a marketplace approval: only the team layer pre-approves, so the
    // plugin still needs the approval step.
    let user =
        format!("{}[[marketplace.approvals]]\nplugin = \"zp\"\ndigest = \"{digest}\"\n", mp("team", &origin_src(&fx), "v1.0.0", None, &["zp"]));
    let cfg = merged(&fx, &user, None);
    let sel = selection(&cfg, None);
    assert!(sel.pre_approved.is_empty(), "{:?}", sel.pre_approved);
    assert_eq!(approval_of(&paths, &sel, &entry_of(&paths, "team", "zp")), Approval::Needed);

    // A marketplace that the user adds under the built-in name gets none of the built-in digests.
    let user = mp("act101", &origin_src(&fx), "v1.0.0", None, &["zp"]);
    let sel = selection(&merged(&fx, &user, None), None);
    assert!(sel.pre_approved.iter().all(|a| a.marketplace != "act101"), "{:?}", sel.pre_approved);

    let s = snap(&paths, &fx.path("session"), "claude-code".parse::<Agent>().unwrap(), &selection(&cfg, None), None).unwrap();
    assert_eq!(s.lines, vec!["plugin team:zp: code needs approval; run zygo plugins approve team:zp".to_string()]);
}
