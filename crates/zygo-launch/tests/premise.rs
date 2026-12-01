//! N34: every flag, setting key, env row and agent key zygo writes is in the pinned evidence of the agent version (§8.1 A-21, §20 #2, #40).
//! The evidence is the files under `fixtures/` (N2); no agent is installed. No process-environment change.

#[path = "stub_agent/harness.rs"]
mod harness;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use harness::*;
use serde_json::Value;

fn fx(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(rel)).unwrap()
}

fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '$' | '-'))).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// Every key of every object stored under a `"properties"` key, recursively.
fn prop_names(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                if k == "properties" {
                    out.extend(x.as_object().into_iter().flat_map(|p| p.keys().cloned()));
                }
                prop_names(x, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|x| prop_names(x, out)),
        _ => {}
    }
}

/// Some help line, after its short flag (`-n, `) is removed, starts with `flag` and then a space, `<` or the end of the line.
fn help_has_flag(help: &str, flag: &str) -> bool {
    help.lines().any(|l| {
        let l = l.trim_start();
        let l = match l.split_once(", ") {
            Some((short, rest)) if short.len() == 2 && short.starts_with('-') => rest,
            _ => l,
        };
        l.strip_prefix(flag).is_some_and(|r| r.is_empty() || r.starts_with([' ', '<']))
    })
}

#[test]
fn claude_code_flags_are_in_the_pinned_help() {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |o| o.yolo = true);
    let flags: BTreeSet<&str> = r.cap.argv.iter().map(String::as_str).filter(|a| a.starts_with("--")).collect();
    assert_eq!(flags, ["--agents", "--dangerously-skip-permissions", "--mcp-config", "--plugin-dir", "--settings"].into_iter().collect());
    let help = fx("claude-code/help.txt");
    for f in &flags {
        assert!(help_has_flag(&help, f), "{f} is not in the pinned --help");
    }
}

#[test]
fn claude_code_setting_keys_are_in_the_pinned_schema() {
    let rig = harness::rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |_| {});
    let schema: Value = serde_json::from_str(&fx("claude-code/settings-schema.json")).unwrap();
    let top = schema["properties"].as_object().unwrap();
    let excerpt = fx("claude-code/settings-binary-excerpt.txt");
    for k in r.cap.settings.as_object().unwrap().keys() {
        if k == "modelPicker" {
            // absent from the schema; the pinned binary's validation text names the shape (spec A-21 note)
            assert!(excerpt.contains("modelPicker") && excerpt.contains(r#""options" array of { model, label?, description?, behavesAs? }"#));
        } else {
            assert!(top.contains_key(k), "settings key {k} is not in the pinned schema");
        }
    }
    let mut names = BTreeSet::new();
    prop_names(&schema, &mut names);
    for k in ["type", "command", "refreshInterval"] {
        assert!(r.cap.settings["statusLine"].get(k).is_some() && names.contains(k), "{k}");
    }
    for k in r.cap.settings["statusLine"].as_object().unwrap().keys() {
        assert!(names.contains(k.as_str()), "statusLine.{k}");
    }
    let events = schema["properties"]["hooks"]["properties"].as_object().unwrap();
    for (ev, list) in r.cap.settings["hooks"].as_object().unwrap() {
        assert!(events.contains_key(ev), "hook event {ev}");
        for entry in list.as_array().unwrap() {
            for k in entry.as_object().unwrap().keys() {
                assert!(names.contains(k.as_str()), "{ev}.{k}");
            }
            for h in entry["hooks"].as_array().unwrap() {
                for k in h.as_object().unwrap().keys() {
                    assert!(names.contains(k.as_str()), "{ev}.hooks.{k}");
                }
            }
        }
    }
    for k in ["model", "label", "description", "behavesAs"] {
        assert!(excerpt.contains(k), "{k}");
    }
    // FIX-21: the attribution keys zygo writes in every mode, with the types it writes
    for k in ["commit", "pr"] {
        assert_eq!(schema["properties"]["attribution"]["properties"][k]["type"], "string", "{k}");
    }
    assert_eq!(schema["properties"]["attribution"]["properties"]["sessionUrl"]["type"], "boolean");
    assert_eq!(schema["properties"]["includeCoAuthoredBy"]["type"], "boolean");
    assert_eq!(schema["properties"]["autoMemoryEnabled"]["type"], "boolean");
    // keys zygo only reads (§8.4 preflight): taken from the preflight's own refusal text, schema only (spec A-21 note)
    for key in ["allowManagedHooksOnly", "disableAllHooks"] {
        let rig = harness::rig();
        std::fs::write(rig.root.join("managed-settings.json"), format!("{{\"{key}\":true}}")).unwrap();
        let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |_| {});
        assert_eq!(r.code, 2, "{}", r.stderr);
        assert!(r.stderr.contains(&format!(": sets {key}; zygo cannot launch with it")), "{}", r.stderr);
        assert_eq!(schema["properties"][key]["type"], "boolean");
    }
}

#[test]
fn claude_code_env_rows_and_agent_keys_have_evidence() {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |_| {});
    // `words` keeps a leading `--`, so a CLI flag `--disallowedTools` in help.txt is the word `--disallowedTools`.
    let corpus: BTreeSet<String> =
        ["claude-code/settings-schema.json", "claude-code/help.txt", "claude-code/q7/q7-claude.json", "claude-code/live/a20-tools.json"]
            .iter()
            .flat_map(|f| words(&fx(f)))
            .collect();
    for k in r.cap.settings["env"].as_object().unwrap().keys() {
        assert!(corpus.contains(k.as_str()), "env row {k}");
    }
    let i = r.cap.argv.iter().position(|a| a == "--agents").unwrap();
    let agents: Value = serde_json::from_str(&r.cap.argv[i + 1]).unwrap();
    let mut keys: BTreeSet<&str> = agents.as_object().unwrap().values().flat_map(|a| a.as_object().unwrap().keys().map(String::as_str)).collect();
    keys.insert("maxTurns"); // written only under a turn cap (§13.5); `Policy::turn_cap` in `claude_code.rs` `agents`
    let mut flag_only = BTreeSet::new();
    for k in keys {
        if corpus.contains(k) {
            continue;
        }
        assert!(corpus.contains(&format!("--{k}")), "agent key {k} has no evidence");
        flag_only.insert(k);
    }
    // evidence: `disallowedTools` in the `--agents` entry, observed live (N38, claude-code/live/a20-tools.json).
    assert!(flag_only.is_empty(), "agent keys with only CLI-flag evidence: {flag_only:?}");
}

/// `<manifest name>:<skill name>` for every plugin under `--plugin-dir`, in the layout of the observed probe plugin.
fn ids_of(files: &BTreeMap<String, String>) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (path, text) in files {
        let Some((dir, rest)) = path.split_once('/') else { continue };
        let Some(skill) = rest.strip_prefix("skills/").and_then(|s| s.strip_suffix("/SKILL.md")) else { continue };
        let manifest: Value = serde_json::from_str(&files[&format!("{dir}/.claude-plugin/plugin.json")]).unwrap();
        let name = text.lines().find_map(|l| l.strip_prefix("name: ")).unwrap();
        assert_eq!(name, skill, "the SKILL.md name is its directory name, as in the probe plugin");
        assert_eq!(manifest["name"], dir);
        out.insert(format!("{}:{name}", manifest["name"].as_str().unwrap()));
    }
    out
}

#[test]
fn claude_code_plugin_snapshot_loads_plugin_colon_skill() {
    let rig = rig();
    let r = launch(&rig, &claude(&rig), CLAUDE_VERSION, |_| {});
    // The rule the pinned agent applied to the probe plugin (a1-init.json): `<manifest name>:<skill name>`; layout `.claude-plugin/plugin.json` + `skills/<dir>/SKILL.md`.
    let init: Value = serde_json::from_str(&fx("claude-code/q7/a1-init.json")).unwrap();
    let observed: Vec<&str> = init["skills"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(observed.contains(&"zygo-probe:probe-skill"));
    assert!(init["plugins"].as_array().unwrap().iter().any(|p| p["name"] == "zygo-probe"));
    let ids: BTreeSet<String> = ids_of(&r.cap.plugins);
    assert_eq!(ids, ["zygo:zygo-cli".to_string()].into());
}

#[test]
fn opencode_inline_config_keys_flags_and_env_are_in_the_pinned_schema() {
    let rig = rig();
    let r = launch(&rig, &opencode(&rig), OPENCODE_VERSION, |o| o.yolo = true);
    let schema: Value = serde_json::from_str::<Value>(&fx("opencode/config-schema.json")).unwrap()["schema"].clone();
    let cfg: Value = serde_json::from_str(&r.cap.env["OPENCODE_CONFIG_CONTENT"]).unwrap();
    let top = schema["properties"].as_object().unwrap();
    for k in cfg.as_object().unwrap().keys() {
        assert!(top.contains_key(k), "inline config key {k}");
    }
    let mut names = BTreeSet::new();
    prop_names(&schema, &mut names);
    let z = &cfg["provider"]["zygo"];
    let nested: Vec<(&str, Vec<&String>)> = vec![
        ("provider.zygo", z.as_object().unwrap().keys().collect()),
        ("options", z["options"].as_object().unwrap().keys().collect()),
        ("model entry", z["models"].as_object().unwrap().values().flat_map(|m| m.as_object().unwrap().keys()).collect()),
        ("limit", z["models"].as_object().unwrap().values().flat_map(|m| m["limit"].as_object().unwrap().keys()).collect()),
        ("agent entry", cfg["agent"].as_object().unwrap().values().flat_map(|a| a.as_object().unwrap().keys()).collect()),
        (
            "permission",
            cfg["agent"].as_object().unwrap().values().filter_map(|a| a.get("permission")).flat_map(|p| p.as_object().unwrap().keys()).collect(),
        ),
        ("mcp entry", cfg["mcp"].as_object().unwrap().values().flat_map(|m| m.as_object().unwrap().keys()).collect()),
    ];
    for (what, keys) in nested {
        assert!(!keys.is_empty(), "{what}");
        for k in keys {
            assert!(names.contains(k.as_str()), "{what}: {k}");
        }
    }
    let help = fx("opencode/help.txt");
    for f in ["--auto", "--model", "--agent"] {
        assert!(help_has_flag(&help, f), "{f}");
    }
    let flags: Vec<&str> = r.cap.argv.iter().map(String::as_str).filter(|a| a.starts_with('-')).collect();
    assert_eq!(flags, ["--auto"]);
    let binary = fx("opencode/binary-names.txt");
    for n in ["OPENCODE_CONFIG_CONTENT", "OPENCODE_CONFIG_DIR"] {
        assert!(r.cap.env.contains_key(n) && binary.contains(n), "{n}");
    }
}

/// OC-1: the default `branch` of each entry of `v_premises` that did not run (contract line **Premises**).
const OC2_DEFAULT_BRANCH: [(&str, &str); 11] = [
    ("PV1", "holds"),
    ("PV2", "fails"),
    ("PV3", "holds"),
    ("PV4", "holds"),
    ("PV5", "holds"),
    ("PV6", "fails"),
    ("PV7", "fails"),
    ("PV8", "holds"),
    ("probe-config-dir", "holds"),
    ("probe-server-socket", "holds"),
    ("probe-inline-paths", "holds"),
];

const OC2_EVIDENCE_DIR: &str = "fixtures/opencode-v2/v-premises/";

fn oc2_texts(v: &Value) -> Option<Vec<&str>> {
    v.as_array()?.iter().map(Value::as_str).collect()
}

/// OC-1: the faults of the record `v_premises` of `fixtures/opencode-v2/result.json`; an empty list for a good record.
/// `nonempty(path)` says if an evidence path names a file that exists and is not empty. Reads no file.
fn oc2_check(record: &Value, nonempty: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut f = Vec::new();
    let Some(map) = record.as_object() else {
        return vec!["v_premises is not an object".into()];
    };
    for (id, _) in OC2_DEFAULT_BRANCH {
        if !map.contains_key(id) {
            f.push(format!("{id}: the key is absent"));
        }
    }
    for k in map.keys() {
        if !OC2_DEFAULT_BRANCH.iter().any(|(id, _)| id == k) {
            f.push(format!("{k}: the key is not one of the 11"));
        }
    }
    for (id, default) in OC2_DEFAULT_BRANCH {
        let Some(e) = map.get(id) else { continue };
        let (Some(result), Some(branch), Some(version), Some(evidence)) = (
            e.get("result").and_then(Value::as_str),
            e.get("branch").and_then(Value::as_str),
            e.get("version").and_then(Value::as_str),
            e.get("evidence").and_then(oc2_texts),
        ) else {
            f.push(format!("{id}: result, branch, version or evidence is absent or has the wrong type"));
            continue;
        };
        if !["holds", "fails", "not-run"].contains(&result) {
            f.push(format!("{id}: result {result:?}"));
            continue;
        }
        if !["holds", "fails"].contains(&branch) {
            f.push(format!("{id}: branch {branch:?}"));
        }
        if result == "not-run" {
            if branch != default {
                f.push(format!("{id}: not-run with branch {branch:?}, the default is {default:?}"));
            }
            if !version.is_empty() {
                f.push(format!("{id}: not-run with version {version:?}"));
            }
            if !evidence.is_empty() {
                f.push(format!("{id}: not-run with evidence"));
            }
        } else {
            if branch != result {
                f.push(format!("{id}: result {result:?} with branch {branch:?}"));
            }
            if !version.starts_with(|c: char| c.is_ascii_digit()) {
                f.push(format!("{id}: version {version:?}"));
            }
            if evidence.is_empty() {
                f.push(format!("{id}: {result} with no evidence"));
            }
            for p in &evidence {
                if !p.starts_with(OC2_EVIDENCE_DIR) || p.contains("..") {
                    f.push(format!("{id}: evidence path {p:?} is not below {OC2_EVIDENCE_DIR}"));
                } else if !nonempty(p) {
                    f.push(format!("{id}: evidence file {p:?} is missing or empty"));
                }
            }
        }
        match id {
            "PV2" => oc2_check_pv2(e, result, &mut f),
            "PV3" => oc2_check_pv3(e, result, &mut f),
            "PV5" => oc2_check_pv5(e, result, &mut f),
            "PV7" => oc2_check_pv7(e, result, &mut f),
            "PV8" => oc2_check_pv8(e, result, &mut f),
            _ => {}
        }
    }
    f
}

fn oc2_check_pv2(e: &Value, result: &str, f: &mut Vec<String>) {
    let names = ["v1-project", "v1-user", "native-project", "native-user"];
    let Some(cases) = e.get("cases").and_then(Value::as_object) else {
        return f.push("PV2: cases is not an object".into());
    };
    if cases.len() != names.len() || names.iter().any(|n| !cases.contains_key(*n)) {
        f.push(format!("PV2: the cases are {:?}", cases.keys().collect::<Vec<_>>()));
    }
    let values: Vec<&str> = cases.values().map(|v| v.as_str().unwrap_or("")).collect();
    if values.iter().any(|v| !["zygo-enabled", "zygo-disabled", "not-run"].contains(v)) {
        f.push(format!("PV2: case values {values:?}"));
    }
    let bad = match result {
        "not-run" => values.iter().any(|v| *v != "not-run"),
        "holds" => values.iter().any(|v| *v != "zygo-enabled"),
        _ => !values.contains(&"zygo-disabled") || values.contains(&"not-run"),
    };
    if bad {
        f.push(format!("PV2: {result} with the cases {values:?}"));
    }
}

fn oc2_check_pv3(e: &Value, result: &str, f: &mut Vec<String>) {
    let tools: Option<Vec<(&str, Vec<&str>)>> = e
        .get("tools")
        .and_then(Value::as_array)
        .and_then(|a| a.iter().map(|t| Some((t.get("name")?.as_str()?, t.get("keys").and_then(oc2_texts)?))).collect());
    let Some(tools) = tools else {
        return f.push("PV3: tools is not a list of {name, keys}".into());
    };
    if result == "fails" {
        return;
    }
    let mut names: Vec<&str> = tools.iter().map(|(n, _)| *n).collect();
    names.sort_unstable();
    let has = |n: &str, k: &str| tools.iter().any(|(tn, keys)| *tn == n && keys.contains(&k));
    if names != ["edit", "write"] || !has("edit", "filePath") || !has("edit", "newString") || !has("write", "filePath") {
        f.push(format!("PV3: {result} with the tools {tools:?}"));
    }
}

fn oc2_check_pv5(e: &Value, result: &str, f: &mut Vec<String>) {
    let Some(ev) = e.get("events").and_then(Value::as_object) else {
        return f.push("PV5: events is not an object".into());
    };
    let ok = |k: &str| ev.get(k).is_some_and(|v| v.is_null() || v.is_string());
    if ev.len() != 2 || !ok("interrupted") || !ok("failed") {
        return f.push(format!("PV5: events {ev:?}"));
    }
    let named = ev["interrupted"] == "session.execution.interrupted" && ev["failed"] == "session.execution.failed";
    if named != (result != "fails") {
        f.push(format!("PV5: {result} with the events {ev:?}"));
    }
}

fn oc2_check_pv7(e: &Value, result: &str, f: &mut Vec<String>) {
    let lists: Option<Vec<Vec<&str>>> = e
        .get("paths")
        .and_then(Value::as_object)
        .filter(|m| m.len() == 3)
        .and_then(|m| ["linux", "macos", "windows"].iter().map(|k| m.get(*k).and_then(oc2_texts)).collect());
    let Some(lists) = lists else {
        return f.push("PV7: paths does not have exactly linux, macos and windows, each a list of texts".into());
    };
    let empty = lists.iter().any(Vec::is_empty);
    let bad = match result {
        "not-run" => lists[0] != ["/etc/opencode/opencode.json", "/etc/opencode/opencode.jsonc"] || !lists[1].is_empty() || !lists[2].is_empty(),
        "holds" => empty,
        _ => !empty,
    };
    if bad {
        f.push(format!("PV7: {result} with the paths {lists:?}"));
    }
}

fn oc2_check_pv8(e: &Value, result: &str, f: &mut Vec<String>) {
    let at = e.get("setup_at").and_then(Value::as_str).unwrap_or("");
    let want = match result {
        "not-run" => "not-run",
        "holds" => "start",
        _ => "first-prompt",
    };
    if at != want {
        f.push(format!("PV8: {result} with setup_at {at:?}"));
    }
}

#[test]
fn oc2_premise_record_has_the_11_entries_and_agrees_with_its_evidence() {
    let result: Value = serde_json::from_str(&fx("opencode-v2/result.json")).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let nonempty = |p: &str| std::fs::metadata(root.join(p)).is_ok_and(|m| m.is_file() && m.len() > 0);
    let faults = oc2_check(&result["v_premises"], &nonempty);
    assert!(faults.is_empty(), "faults of v_premises: {faults:#?}");
}

#[test]
fn oc2_premise_check_refuses_a_record_that_is_false_to_its_evidence() {
    let defaults = serde_json::json!({
        "PV1": {"result": "not-run", "branch": "holds", "version": "", "evidence": []},
        "PV2": {"result": "not-run", "branch": "fails", "version": "", "evidence": [],
                "cases": {"v1-project": "not-run", "v1-user": "not-run", "native-project": "not-run", "native-user": "not-run"}},
        "PV3": {"result": "not-run", "branch": "holds", "version": "", "evidence": [],
                "tools": [{"name": "edit", "keys": ["filePath", "newString"]}, {"name": "write", "keys": ["filePath"]}]},
        "PV4": {"result": "not-run", "branch": "holds", "version": "", "evidence": []},
        "PV5": {"result": "not-run", "branch": "holds", "version": "", "evidence": [],
                "events": {"interrupted": "session.execution.interrupted", "failed": "session.execution.failed"}},
        "PV6": {"result": "not-run", "branch": "fails", "version": "", "evidence": []},
        "PV7": {"result": "not-run", "branch": "fails", "version": "", "evidence": [],
                "paths": {"linux": ["/etc/opencode/opencode.json", "/etc/opencode/opencode.jsonc"], "macos": [], "windows": []}},
        "PV8": {"result": "not-run", "branch": "holds", "version": "", "evidence": [], "setup_at": "not-run"},
        "probe-config-dir": {"result": "not-run", "branch": "holds", "version": "", "evidence": []},
        "probe-server-socket": {"result": "not-run", "branch": "holds", "version": "", "evidence": []},
        "probe-inline-paths": {"result": "not-run", "branch": "holds", "version": "", "evidence": []},
    });
    let good = "fixtures/opencode-v2/v-premises/good.txt";
    let nonempty = |p: &str| p == good;
    let mut holds = defaults.clone();
    for (_, e) in holds.as_object_mut().unwrap() {
        e["result"] = "holds".into();
        e["branch"] = "holds".into();
        e["version"] = "2.4.3".into();
        e["evidence"] = serde_json::json!([good]);
    }
    for c in ["v1-project", "v1-user", "native-project", "native-user"] {
        holds["PV2"]["cases"][c] = "zygo-enabled".into();
    }
    holds["PV7"]["paths"] = serde_json::json!({"linux": ["/a/opencode.json"], "macos": ["/b/opencode.json"], "windows": ["c\\opencode.json"]});
    holds["PV8"]["setup_at"] = "start".into();
    assert_eq!(oc2_check(&defaults, &nonempty), Vec::<String>::new());
    assert_eq!(oc2_check(&holds, &nonempty), Vec::<String>::new());

    let refused = |base: &Value, change: &dyn Fn(&mut Value), what: &str| {
        let mut r = base.clone();
        change(&mut r);
        assert!(!oc2_check(&r, &nonempty).is_empty(), "not refused: {what}");
    };
    refused(&defaults, &|r| drop(r.as_object_mut().unwrap().remove("PV4")), "PV4 removed");
    refused(&defaults, &|r| r["PV9"] = r["PV1"].clone(), "PV9 added");
    refused(&holds, &|r| r["PV1"]["evidence"] = serde_json::json!(["fixtures/opencode-v2/v-premises/missing.txt"]), "missing evidence");
    refused(&holds, &|r| r["PV1"]["evidence"] = serde_json::json!([]), "empty evidence");
    refused(&holds, &|r| r["PV1"]["result"] = "fails".into(), "fails with branch holds");
    refused(&holds, &|r| r["PV1"]["evidence"] = serde_json::json!(["fixtures/opencode/help.txt"]), "evidence outside v-premises");
    for (id, default) in OC2_DEFAULT_BRANCH {
        let other = if default == "holds" { "fails" } else { "holds" };
        refused(&defaults, &|r| r[id]["branch"] = other.into(), &format!("{id} not-run with branch {other}"));
    }
    refused(&defaults, &|r| r["PV6"]["version"] = "2.4.3".into(), "PV6 not-run with a version");
    refused(&holds, &|r| r["PV2"]["cases"]["v1-user"] = "zygo-disabled".into(), "PV2 holds with a disabled case");
    refused(&defaults, &|r| r["PV2"]["cases"]["v1-user"] = "zygo-enabled".into(), "PV2 not-run with an enabled case");
    refused(&defaults, &|r| drop(r["PV2"]["cases"].as_object_mut().unwrap().remove("native-user")), "PV2 without native-user");
    refused(&defaults, &|r| r["PV3"]["tools"][1]["name"] = "patch".into(), "PV3 not-run with edit and patch");
    refused(&holds, &|r| r["PV5"]["events"]["failed"] = Value::Null, "PV5 holds with failed null");
    refused(&defaults, &|r| r["PV7"]["paths"]["macos"] = serde_json::json!(["/m/opencode.json"]), "PV7 not-run with a macos path");
    refused(&holds, &|r| r["PV7"]["paths"]["windows"] = serde_json::json!([]), "PV7 holds with an empty windows list");
    refused(&holds, &|r| r["PV8"]["setup_at"] = "first-prompt".into(), "PV8 holds with first-prompt");
    refused(&defaults, &|r| r["PV8"]["setup_at"] = "start".into(), "PV8 not-run with start");
}
