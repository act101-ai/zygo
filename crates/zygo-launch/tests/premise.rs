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
    assert_eq!(flags, ["--agents", "--dangerously-skip-permissions", "--mcp-config", "--settings"].into_iter().collect());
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
    // MK-8: the binary writes no plugin of its own; with no marketplace plugin delivered, the snapshot is empty.
    assert!(ids.is_empty(), "{ids:?}");
    assert!(!r.cap.argv.iter().any(|a| a == "--plugin-dir"), "no --plugin-dir without a delivered plugin");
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
    let z = &cfg["providers"]["zygo"];
    fn rules(v: &Value) -> Vec<&Value> {
        v.as_array().unwrap().iter().collect()
    }
    let nested: Vec<(&str, Vec<&String>)> = vec![
        ("providers.zygo", z.as_object().unwrap().keys().collect()),
        ("settings", z["settings"].as_object().unwrap().keys().collect()),
        ("model entry", z["models"].as_object().unwrap().values().flat_map(|m| m.as_object().unwrap().keys()).collect()),
        ("limit", z["models"].as_object().unwrap().values().flat_map(|m| m["limit"].as_object().unwrap().keys()).collect()),
        ("agent entry", cfg["agents"].as_object().unwrap().values().flat_map(|a| a.as_object().unwrap().keys()).collect()),
        (
            "permissions",
            cfg["agents"]
                .as_object()
                .unwrap()
                .values()
                .filter_map(|a| a.get("permissions"))
                .flat_map(rules)
                .flat_map(|p| p.as_object().unwrap().keys())
                .collect(),
        ),
        ("mcp", cfg["mcp"].as_object().unwrap().keys().collect()),
        ("mcp entry", cfg["mcp"]["servers"].as_object().unwrap().values().flat_map(|m| m.as_object().unwrap().keys()).collect()),
        ("policies", rules(&cfg["policies"]).into_iter().flat_map(|p| p.as_object().unwrap().keys()).collect()),
    ];
    for (what, keys) in nested {
        assert!(!keys.is_empty(), "{what}");
        for k in keys {
            assert!(names.contains(k.as_str()), "{what}: {k}");
        }
    }
    // OC-7 (V§6.6): the flags zygo writes are in the OpenCode 2 root help.
    let help = fx("opencode/help/opencode.txt");
    for f in ["--standalone", "--auto"] {
        assert!(help_has_flag(&help, f), "{f}");
    }
    let flags: Vec<&str> = r.cap.argv.iter().map(String::as_str).filter(|a| a.starts_with('-')).collect();
    assert_eq!(flags, ["--standalone", "--auto"]);
    let binary = fx("opencode/binary-env-names.txt");
    assert!(r.cap.env.contains_key("OPENCODE_CONFIG_CONTENT") && binary.contains("OPENCODE_CONFIG_CONTENT"));
    // OC-4, V§6.1.4: zygo sets no `OPENCODE_CONFIG_DIR`; the preflight reads the user's own value (V§6.2.3 item 2).
    assert!(!r.cap.env.contains_key("OPENCODE_CONFIG_DIR") && binary.contains("OPENCODE_CONFIG_DIR"));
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

const OC2_EVIDENCE_DIR: &str = "fixtures/opencode/v-premises/";

/// OC-1: the evidence file of each entry that ran (`v2_probe.py v-analyze`).
const OC2_EVIDENCE_FILE: [(&str, &str); 11] = [
    ("PV1", "pv1-skill.json"),
    ("PV2", "pv2-cases.json"),
    ("PV3", "pv3-tools.json"),
    ("PV4", "pv4-order.txt"),
    ("PV5", "pv5-events.txt"),
    ("PV6", "pv6-acp.txt"),
    ("PV7", "pv7-paths.txt"),
    ("PV8", "pv8-setup.txt"),
    ("probe-config-dir", "probe-config-dir.json"),
    ("probe-server-socket", "probe-server-socket.txt"),
    ("probe-inline-paths", "probe-inline-paths.json"),
];

/// The marker line of `pv7-paths.txt` after which only the summary lines of the rule follow (the strings lines are above it).
const OC2_PV7_MARKER: &str = "documentation: not read (the run makes no call to an outside host)";

/// OC-1 review rounds 1 and 2 (M3, R2-M1): an entry that ran agrees with its own evidence file `text`: the more keys, and
/// the `result` that the rule of `v2_probe.py v-analyze` gives from the evidence.
fn oc2_check_against_evidence(id: &str, e: &Value, result: &str, text: &str, f: &mut Vec<String>) {
    let line_after = |prefix: &str| text.lines().find_map(|l| l.strip_prefix(prefix)).map(str::trim);
    let ev: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let rule = |holds: bool, f: &mut Vec<String>| {
        let want = if holds { "holds" } else { "fails" };
        if result != want {
            f.push(format!("{id}: result {result}, the rule gives {want} from the evidence"));
        }
    };
    match id {
        "PV1" => rule(ev["inline"]["named in the main request"] == true, f),
        "PV4" => {
            // A line of the child before its first tool call is session.prompt or event:session.created.
            let lines: Vec<&str> = text.lines().collect();
            let holds = lines.iter().position(|l| l.ends_with("<- the first tool call of the child")).is_some_and(|i| {
                lines[..i].iter().any(|l| {
                    let mut w = l.split_whitespace();
                    w.next() == Some("child") && matches!(w.next(), Some("session.prompt" | "event:session.created"))
                })
            });
            rule(holds, f);
        }
        "PV6" => rule(
            line_after("server is the acp process or below it: ") == Some("yes")
                && line_after("mark in the server environment: ") == Some("yes")
                && line_after("--service in a command line: ") == Some("no")
                && line_after("processes left after the end of acp: ") == Some("0"),
            f,
        ),
        "probe-config-dir" => {
            let a = &ev["run A (OPENCODE_CONFIG_DIR set to an empty folder)"];
            let b = &ev["run B (no OPENCODE_CONFIG_DIR)"];
            // A status that is not 0 makes the rule give not run (R2-M2): such an entry has no result.
            if [a, b].iter().any(|r| r["debug agents status"] != "0" || r["run status"] != "0") {
                return f.push(format!("probe-config-dir: result {result}, but a status in the evidence is not 0 (the rule gives not run)"));
            }
            rule(
                a["user agent listed"] == false && a["user plugin ran"] == false && b["user agent listed"] == true && b["user plugin ran"] == true,
                f,
            );
        }
        "probe-server-socket" => {
            let listen: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix("listen ")).collect();
            let codes: Vec<&str> = text.lines().filter(|l| l.starts_with("GET ")).filter_map(|l| l.rsplit(": ").next()).collect();
            rule(
                !listen.is_empty()
                    && listen.iter().all(|a| a.starts_with("127.0.0.1:"))
                    && line_after("OPENCODE_PASSWORD in the server environment: ") == Some("yes")
                    && codes.len() == 3
                    && codes.iter().all(|c| *c == "401"),
                f,
            );
        }
        "probe-inline-paths" => {
            rule(ev["inline plugin ran"] == true && ev["user plugin ran"] == true && ev["skill folder in debug config"] == true, f);
            let seen = ev["skill.updated event after a new file in the skill folder"] == "seen";
            if seen == e.get("unconfirmed").is_some() {
                f.push(format!("probe-inline-paths: the key unconfirmed must be there exactly when skill.updated was not seen (seen: {seen})"));
            }
        }
        _ => {}
    }
    match id {
        "PV2" => {
            let ev: Value = serde_json::from_str(text).unwrap_or(Value::Null);
            for c in ["v1-project", "v1-user", "native-project", "native-user"] {
                let want = match ev[c]["request reached the mock"].as_bool() {
                    Some(true) => "zygo-enabled",
                    Some(false) => "zygo-disabled",
                    None => "absent from the evidence",
                };
                if e["cases"][c].as_str() != Some(want) {
                    f.push(format!("PV2: case {c} is {}, the evidence gives {want}", e["cases"][c]));
                }
            }
        }
        "PV3" => {
            if ev["tools"] != e["tools"] {
                f.push(format!("PV3: tools {} differ from the evidence {}", e["tools"], ev["tools"]));
            }
            // The rule: the tools are exactly edit and write, with filePath (and newString for edit), and the plugin hook
            // saw an input with these keys for each.
            let has = |list: &Value, name_key: &str, keys_key: &str, n: &str, ks: &[&str]| {
                list.as_array().is_some_and(|a| {
                    a.iter().any(|t| t[name_key] == n && ks.iter().all(|k| t[keys_key].as_array().is_some_and(|x| x.iter().any(|v| v == k))))
                })
            };
            let mut names: Vec<&str> = ev["tools"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str()).collect();
            names.sort_unstable();
            let hooks = &ev["tool.execute.before of the edit run"];
            let holds = names == ["edit", "write"]
                && has(&ev["tools"], "name", "keys", "edit", &["filePath", "newString"])
                && has(&ev["tools"], "name", "keys", "write", &["filePath"])
                && has(hooks, "tool", "input keys", "edit", &["filePath", "newString"])
                && has(hooks, "tool", "input keys", "write", &["filePath"]);
            rule(holds, f);
        }
        "PV5" => {
            for case in ["interrupted", "failed"] {
                let want = line_after(&format!("case {case}: "))
                    .map(|types| types.split_whitespace().filter(|t| *t != "session.execution.started").last().map_or(Value::Null, Value::from));
                if want.as_ref() != Some(&e["events"][case]) {
                    f.push(format!("PV5: event {case} is {}, the evidence gives {want:?}", e["events"][case]));
                }
            }
        }
        "PV7" => {
            // Only the summary lines after the last marker line: a strings line may start with "linux: " too.
            let summary: Vec<&str> = text.rsplit_once(OC2_PV7_MARKER).map_or(vec![], |(_, s)| s.lines().collect());
            for p in ["linux", "macos", "windows"] {
                let want: Option<Value> =
                    summary.iter().find_map(|l| l.strip_prefix(&format!("{p}: "))).and_then(|j| serde_json::from_str(j.trim()).ok());
                if want.as_ref() != Some(&e["paths"][p]) {
                    f.push(format!("PV7: paths of {p} are {}, the evidence gives {want:?}", e["paths"][p]));
                }
            }
        }
        "PV8" => {
            let want = match line_after("setup.start before the first prompt: ") {
                Some("yes") => "start",
                Some("no") => "first-prompt",
                _ => "absent from the evidence",
            };
            if e["setup_at"].as_str() != Some(want) {
                f.push(format!("PV8: setup_at is {}, the evidence gives {want}", e["setup_at"]));
            }
        }
        _ => {}
    }
}

fn oc2_texts(v: &Value) -> Option<Vec<&str>> {
    v.as_array()?.iter().map(Value::as_str).collect()
}

/// OC-1: the faults of the record `v_premises` of `fixtures/opencode/result.json`; an empty list for a good record.
/// `read(path)` gives the text of an evidence file (a path from the repository root), or None. Reads no file itself.
fn oc2_check(record: &Value, read: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let nonempty = |p: &str| read(p).is_some_and(|t| !t.is_empty());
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
            let own = OC2_EVIDENCE_FILE.iter().find(|(i, _)| *i == id).map(|(_, n)| format!("{OC2_EVIDENCE_DIR}{n}")).unwrap();
            if evidence != [own.as_str()] {
                f.push(format!("{id}: the evidence is {evidence:?}, not exactly its own file {own:?}"));
            } else if let Some(text) = read(&own) {
                oc2_check_against_evidence(id, e, result, &text, &mut f);
            }
        }
        // The keys of the entry: the four, `reason` for an entry that did not run, the more keys of the id, and the note
        // keys of v2_probe.py v-notes (PV7 `notes`, probe-inline-paths `unconfirmed`), which are lists of texts.
        let more: &[&str] = match id {
            "PV2" => &["cases"],
            "PV3" => &["tools"],
            "PV5" => &["events"],
            "PV7" => &["paths", "notes"],
            "PV8" => &["setup_at"],
            "probe-inline-paths" => &["unconfirmed"],
            _ => &[],
        };
        for k in e.as_object().into_iter().flat_map(|m| m.keys()) {
            let known = ["result", "branch", "version", "evidence"].contains(&k.as_str())
                || (k == "reason" && result == "not-run")
                || more.contains(&k.as_str());
            if !known {
                f.push(format!("{id}: unknown key {k:?}"));
            }
        }
        for k in ["notes", "unconfirmed"] {
            if e.get(k).is_some_and(|v| oc2_texts(v).is_none_or(|t| t.is_empty())) {
                f.push(format!("{id}: {k} is not a list of texts"));
            }
        }
        if id == "PV7" && result != "not-run" && e.get("notes").is_none() {
            f.push("PV7: the key notes (v2_probe.py v-notes) is absent".into());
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
    let mut names: Vec<&str> = tools.iter().map(|(n, _)| *n).collect();
    names.sort_unstable();
    let has = |n: &str, k: &str| tools.iter().any(|(tn, keys)| *tn == n && keys.contains(&k));
    let form = names == ["edit", "write"] && has("edit", "filePath") && has("edit", "newString") && has("write", "filePath");
    // holds and not-run need the form; for fails the rule applied to the evidence decides (oc2_check_against_evidence).
    if result != "fails" && !form {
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
    let result: Value = serde_json::from_str(&fx("opencode/result.json")).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |p: &str| std::fs::read_to_string(root.join(p)).ok();
    let faults = oc2_check(&result["v_premises"], &read);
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
    // The evidence files of a record where each entry holds, in memory: the name of each entry's own file and a content
    // that agrees with the values of the record.
    let dir = "fixtures/opencode/v-premises/";
    let hooks = serde_json::json!([{"tool": "write", "input keys": ["content", "filePath"]},
        {"tool": "edit", "input keys": ["filePath", "newString", "oldString"]}]);
    let run = serde_json::json!({"debug agents status": "0", "run status": "0"});
    let mut run_a = run.clone();
    run_a["user agent listed"] = false.into();
    run_a["user plugin ran"] = false.into();
    let mut run_b = run.clone();
    run_b["user agent listed"] = true.into();
    run_b["user plugin ran"] = true.into();
    let files: Vec<(&str, &str, String)> = vec![
        ("PV1", "pv1-skill.json", serde_json::json!({"inline": {"named in the main request": true}}).to_string()),
        (
            "PV2",
            "pv2-cases.json",
            serde_json::json!({"base": {"request reached the mock": true},
                "v1-project": {"request reached the mock": true}, "v1-user": {"request reached the mock": true},
                "native-project": {"request reached the mock": true}, "native-user": {"request reached the mock": true}})
            .to_string(),
        ),
        (
            "PV3",
            "pv3-tools.json",
            serde_json::json!({"tools": [{"name": "edit", "keys": ["filePath", "newString"]}, {"name": "write", "keys": ["filePath"]}],
                "tool.execute.before of the edit run": hooks})
            .to_string(),
        ),
        ("PV4", "pv4-order.txt", "child  session.prompt\nchild  tool.execute.before shell   <- the first tool call of the child\n".to_string()),
        (
            "PV5",
            "pv5-events.txt",
            "case interrupted: session.execution.started session.execution.interrupted\n\
             case failed: session.execution.started session.execution.failed\n"
                .to_string(),
        ),
        (
            "PV6",
            "pv6-acp.txt",
            "server is the acp process or below it: yes\nmark in the server environment: yes\n\
             --service in a command line: no\nprocesses left after the end of acp: 0\n"
                .to_string(),
        ),
        (
            // A strings line that starts like a summary line ("linux: ") must not count: only the lines after the marker do.
            "PV7",
            "pv7-paths.txt",
            "strings of the executable (lines that hold ...):\nlinux: [\"/z/opencode.json\"]\n\
             count of lines with opencode.json: 1\ncount of lines with opencode.jsonc: 0\n\
             documentation: not read (the run makes no call to an outside host)\n\
             linux: [\"/a/opencode.json\"]\nmacos: [\"/b/opencode.json\"]\nwindows: [\"c\\\\opencode.json\"]\n"
                .to_string(),
        ),
        ("PV8", "pv8-setup.txt", "setup.start before the first prompt: yes\n".to_string()),
        (
            "probe-config-dir",
            "probe-config-dir.json",
            serde_json::json!({"run A (OPENCODE_CONFIG_DIR set to an empty folder)": run_a, "run B (no OPENCODE_CONFIG_DIR)": run_b}).to_string(),
        ),
        (
            "probe-server-socket",
            "probe-server-socket.txt",
            "listen 127.0.0.1:PORT\nOPENCODE_PASSWORD in the server environment: yes\nGET /api/config without the password: 401\n\
             GET /api/provider without the password: 401\nGET /api/session without the password: 401\n"
                .to_string(),
        ),
        (
            "probe-inline-paths",
            "probe-inline-paths.json",
            serde_json::json!({"inline plugin ran": true, "user plugin ran": true, "skill folder in debug config": true,
                "skill.updated event after a new file in the skill folder": "not seen"})
            .to_string(),
        ),
    ];
    let store: BTreeMap<String, String> = files.iter().map(|(_, name, text)| (format!("{dir}{name}"), text.clone())).collect();
    let own: BTreeMap<&str, String> = files.iter().map(|(id, name, _)| (*id, format!("{dir}{name}"))).collect();
    let read = |p: &str| store.get(p).cloned();
    let mut holds = defaults.clone();
    for (id, e) in holds.as_object_mut().unwrap() {
        e["result"] = "holds".into();
        e["branch"] = "holds".into();
        e["version"] = "2.4.3".into();
        e["evidence"] = serde_json::json!([own[id.as_str()]]);
    }
    for c in ["v1-project", "v1-user", "native-project", "native-user"] {
        holds["PV2"]["cases"][c] = "zygo-enabled".into();
    }
    holds["PV7"]["paths"] = serde_json::json!({"linux": ["/a/opencode.json"], "macos": ["/b/opencode.json"], "windows": ["c\\opencode.json"]});
    holds["PV8"]["setup_at"] = "start".into();
    // Note keys of the record (OC-1 review round 1, M2 and M5) are accepted.
    holds["probe-inline-paths"]["unconfirmed"] = serde_json::json!(["skill.updated not seen after a new file in the skill folder"]);
    holds["PV7"]["notes"] = serde_json::json!(["the managed config is not measured"]);
    assert_eq!(oc2_check(&defaults, &read), Vec::<String>::new());
    assert_eq!(oc2_check(&holds, &read), Vec::<String>::new());

    let refused_with = |base: &Value, read: &dyn Fn(&str) -> Option<String>, change: &dyn Fn(&mut Value), what: &str| {
        let mut r = base.clone();
        change(&mut r);
        assert!(!oc2_check(&r, read).is_empty(), "not refused: {what}");
    };
    let refused = |base: &Value, change: &dyn Fn(&mut Value), what: &str| refused_with(base, &read, change, what);

    // The record of the run: PV3 fails with the key `path`, and its evidence says so. The same evidence with PV3 changed
    // to holds and the keys `filePath` is false to the evidence.
    let path_tools =
        serde_json::json!([{"name": "edit", "keys": ["newString", "oldString", "path"]}, {"name": "write", "keys": ["content", "path"]}]);
    let mut store3 = store.clone();
    store3.insert(format!("{dir}pv3-tools.json"), serde_json::json!({"tools": path_tools}).to_string());
    let read3 = |p: &str| store3.get(p).cloned();
    let mut fails3 = holds.clone();
    fails3["PV3"]["result"] = "fails".into();
    fails3["PV3"]["branch"] = "fails".into();
    fails3["PV3"]["tools"] = path_tools.clone();
    assert_eq!(oc2_check(&fails3, &read3), Vec::<String>::new());
    refused_with(
        &fails3,
        &read3,
        &|r| {
            r["PV3"]["result"] = "holds".into();
            r["PV3"]["branch"] = "holds".into();
            r["PV3"]["tools"] = serde_json::json!([{"name": "edit", "keys": ["filePath", "newString"]}, {"name": "write", "keys": ["filePath"]}]);
        },
        "PV3 holds with filePath keys against evidence with path keys",
    );
    // Each value against its evidence file, and each entry names its own file.
    refused(&holds, &|r| r["PV1"]["evidence"] = serde_json::json!([format!("{dir}pv2-cases.json")]), "PV1 names the file of PV2");
    refused(
        &holds,
        &|r| {
            r["PV2"]["result"] = "fails".into();
            r["PV2"]["branch"] = "fails".into();
            r["PV2"]["cases"]["v1-user"] = "zygo-disabled".into();
        },
        "PV2 cases against pv2-cases.json",
    );
    refused(
        &holds,
        &|r| {
            r["PV5"]["result"] = "fails".into();
            r["PV5"]["branch"] = "fails".into();
            r["PV5"]["events"]["failed"] = Value::Null;
        },
        "PV5 events against pv5-events.txt",
    );
    refused(&holds, &|r| r["PV7"]["paths"]["linux"] = serde_json::json!(["/z/opencode.json"]), "PV7 paths against pv7-paths.txt");
    refused(
        &holds,
        &|r| {
            r["PV8"]["result"] = "fails".into();
            r["PV8"]["branch"] = "fails".into();
            r["PV8"]["setup_at"] = "first-prompt".into();
        },
        "PV8 setup_at against pv8-setup.txt",
    );
    // Review round 2 (R2-M1): the result of each entry is the rule of v2_probe.py applied to its evidence.
    let to_fails = |r: &mut Value, id: &str| {
        r[id]["result"] = "fails".into();
        r[id]["branch"] = "fails".into();
    };
    refused(&holds, &|r| to_fails(r, "PV1"), "PV1 fails with the evidence: named in the main request true");
    for id in ["PV4", "PV6", "probe-config-dir", "probe-server-socket", "probe-inline-paths"] {
        refused(&holds, &|r| to_fails(r, id), &format!("{id} fails with evidence that gives holds"));
    }
    refused(&holds, &|r| to_fails(r, "PV3"), "PV3 fails with filePath tools in the record and in the evidence");
    let mut store_t = store.clone();
    let mut run_t = run_a.clone();
    run_t["run status"] = "timeout".into();
    store_t.insert(
        format!("{dir}probe-config-dir.json"),
        serde_json::json!({"run A (OPENCODE_CONFIG_DIR set to an empty folder)": run_t, "run B (no OPENCODE_CONFIG_DIR)": run_b}).to_string(),
    );
    let read_t = |p: &str| store_t.get(p).cloned();
    refused_with(&holds, &read_t, &|r| to_fails(r, "probe-config-dir"), "probe-config-dir fails after a timeout (the rule gives not run)");
    // Review round 2 (R2-L1): the note keys are required, an unknown key is refused, the evidence is the own file only.
    refused(&holds, &|r| drop(r["PV7"].as_object_mut().unwrap().remove("notes")), "PV7 without notes");
    refused(&holds, &|r| drop(r["probe-inline-paths"].as_object_mut().unwrap().remove("unconfirmed")), "probe-inline-paths without unconfirmed");
    refused(&holds, &|r| r["PV1"]["extra"] = "x".into(), "PV1 with an unknown key");
    refused(
        &holds,
        &|r| r["PV1"]["evidence"] = serde_json::json!([format!("{dir}pv1-skill.json"), format!("{dir}pv2-cases.json")]),
        "PV1 evidence with one more file",
    );
    refused(&defaults, &|r| drop(r.as_object_mut().unwrap().remove("PV4")), "PV4 removed");
    refused(&defaults, &|r| r["PV9"] = r["PV1"].clone(), "PV9 added");
    refused(&holds, &|r| r["PV1"]["evidence"] = serde_json::json!(["fixtures/opencode/v-premises/missing.txt"]), "missing evidence");
    refused(&holds, &|r| r["PV1"]["evidence"] = serde_json::json!([]), "empty evidence");
    refused(&holds, &|r| r["PV1"]["result"] = "fails".into(), "fails with branch holds");
    refused(&holds, &|r| r["PV1"]["evidence"] = serde_json::json!(["fixtures/opencode/help/opencode.txt"]), "evidence outside v-premises");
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

/// N34, D43 (D-g): each key that the OpenCode preflight reads (V§6.2.3) is a property name of the pinned schema; the V1
/// top-level ones and the native top-level ones are in the schema record of OpenCode 2.
#[test]
fn oc2_preflight_keys_are_in_the_pinned_schema() {
    let schema: Value = serde_json::from_str::<Value>(&fx("opencode/config-schema.json")).unwrap()["schema"].clone();
    let mut names = BTreeSet::new();
    prop_names(&schema, &mut names);
    let v1 = ["provider", "model", "small_model", "agent", "disabled_providers", "enabled_providers"];
    let native = ["providers", "agents", "policies"];
    let nested = ["permission", "permissions", "action", "effect", "resource"];
    for k in v1.iter().chain(&native).chain(&nested) {
        assert!(names.contains(*k), "the preflight key {k} is not in the pinned schema");
    }
    let q7: Value = serde_json::from_str(&fx("opencode/q7-schema.json")).unwrap();
    for k in v1 {
        assert_eq!(q7["top-level keys zygo writes today (V1 names) in the schema"][k], true, "V1 {k}");
    }
    for k in native {
        assert_eq!(q7["V2 names in the schema"][k], true, "native {k}");
    }
}

/// OC-5, acceptance item 16 (V§11 PV3, PV4): the two entries are present and decide the plugin. PV3 `fails`: the
/// plugin's file-edit list is the tool names of `PV3.tools`, and `normalize` maps each key of each tool to the Claude
/// Code key that `role-guard` reads. PV4 `holds`: K1 to K3 as written, with the 10 s window `KIND_MS`.
#[test]
fn oc2_plugin_pv3_and_pv4_entries_decide_the_plugin() {
    let result: Value = serde_json::from_str(&fx("opencode/result.json")).unwrap();
    let (pv3, pv4) = (&result["v_premises"]["PV3"], &result["v_premises"]["PV4"]);
    assert!(pv3.is_object() && pv4.is_object(), "the PV3 and PV4 entries (OC-1)");
    let plugin = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/client/opencode/opencode-plugin.js")).unwrap();
    let tools = pv3["tools"].as_array().expect("PV3.tools");
    let names: Vec<String> = tools.iter().map(|t| format!("\"{}\"", t["name"].as_str().unwrap())).collect();
    match pv3["branch"].as_str() {
        Some("fails") => {
            assert!(plugin.contains(&format!("const FILE_EDIT = [{}];", names.join(", "))), "{names:?}");
            let oc = "opencode".parse::<zygo_core::Agent>().unwrap();
            let claude = |k: &str| match k {
                "path" | "filePath" => "file_path",
                "oldString" => "old_string",
                "newString" => "new_string",
                "replaceAll" => "replace_all",
                "content" => "content",
                other => panic!("PV3 key {other} has no key that role-guard reads"),
            };
            for t in tools {
                let name = t["name"].as_str().unwrap();
                let keys: Vec<&str> = t["keys"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
                let args: serde_json::Map<String, Value> = keys.iter().map(|k| (k.to_string(), Value::from("v"))).collect();
                let n = (oc.spec().hook_input)(serde_json::json!({"input": {"tool": name}, "output": {"args": args}}));
                assert!(matches!(n["tool_name"].as_str(), Some("Edit" | "Write")), "{name}: {}", n["tool_name"]);
                let got: BTreeSet<&str> = n["tool_input"].as_object().unwrap().keys().map(String::as_str).collect();
                assert_eq!(got, keys.iter().map(|k| claude(k)).collect::<BTreeSet<_>>(), "{name}");
            }
        }
        Some("holds") => assert!(plugin.contains("const FILE_EDIT = [\"edit\", \"write\"];")),
        other => panic!("PV3 branch {other:?}"),
    }
    assert_eq!(pv4["branch"], "holds", "the plugin has no PV4 `fails` branch");
    assert!(plugin.contains("const KIND_MS = 10000;"));
}

/// OC-6, acceptance item 16 (V§11 PV5, PV8): the two entries are present and decide the plugin. PV5 `holds`: the
/// plugin ends a turn on each event name of `PV5.events`. PV8 `holds`: "Load" as written, `setup` sends
/// `--event session` with `{}`.
#[test]
fn oc2_member_pv5_and_pv8_entries_decide_the_plugin() {
    let result: Value = serde_json::from_str(&fx("opencode/result.json")).unwrap();
    let (pv5, pv8) = (&result["v_premises"]["PV5"], &result["v_premises"]["PV8"]);
    assert!(pv5.is_object() && pv8.is_object(), "the PV5 and PV8 entries (OC-1)");
    let plugin = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/client/opencode/opencode-plugin.js")).unwrap();
    match pv5["branch"].as_str() {
        Some("holds") => {
            let events = pv5["events"].as_object().expect("PV5.events");
            assert_eq!(events.len(), 2, "{events:?}");
            // In code: the `TURN_END` list, which the event loop reads; not a comment.
            let list = plugin.lines().find(|l| l.starts_with("const TURN_END = [")).expect("the TURN_END list");
            assert!(plugin.contains("TURN_END.includes(type)"));
            for name in events.values() {
                let name = name.as_str().expect("a PV5 event name");
                assert!(list.contains(&format!("\"{name}\"")), "{name}: {list}");
            }
        }
        Some("fails") => panic!("the plugin has no PV5/PV8 `fails` branch"),
        other => panic!("PV5 branch {other:?}"),
    }
    match pv8["branch"].as_str() {
        Some("holds") => {
            // One load call in `setup`, with no wait (D51 b).
            let setup = plugin.find("async setup(ctx)").expect("setup");
            assert_eq!(plugin.matches("ws(\"session\", {})").count(), 1);
            let load = plugin.find("    if (MEMBER) ws(\"session\", {});\n").expect("the load call, not awaited");
            assert!(setup < load);
        }
        Some("fails") => panic!("the plugin has no PV5/PV8 `fails` branch"),
        other => panic!("PV8 branch {other:?}"),
    }
}

#[test]
fn oc2_path_pv6_and_probe_entries_are_in_the_record() {
    // OpenCode 2 design acceptance item 8: the PV6 entry and the three probe entries of V§11
    let result: Value = serde_json::from_str(&fx("opencode/result.json")).unwrap();
    let v = &result["v_premises"];
    for id in ["PV6", "probe-config-dir", "probe-server-socket", "probe-inline-paths"] {
        let e = &v[id];
        assert!(e.is_object(), "{id}: no entry in v_premises");
        let r = e["result"].as_str().unwrap_or_default();
        assert!(["holds", "fails", "not-run"].contains(&r), "{id}: result {r:?}");
        if id.starts_with("probe-") {
            assert_ne!(r, "fails", "{id} fails: record it in §8.7 of the base spec");
        }
    }
    let branch = v["PV6"]["branch"].as_str().unwrap_or_default();
    assert!(["holds", "fails"].contains(&branch), "PV6 branch {branch:?}");
}

/// OC-11 (V§13 item 21): the six steps of the live run record `fixtures/opencode/live/run-2x.json`, in order.
const OC2_LIVE_STEPS: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

/// OC-11: the folder of the evidence files of the live run record.
const OC2_LIVE_DIR: &str = "fixtures/opencode/live/";

/// OC-11: the faults of the live run record; an empty list for a good record. `exists(path)` is true when the evidence
/// file at `path` (from the repository root) exists and is not empty. A good record: each step `pass` with its mark and
/// evidence files in `OC2_LIVE_DIR`, with no `..` part (step `e` also with its `tui` text) and an OpenCode version at or above 2.4.3; or
/// each step `not-run` with its reason as the mark; or steps a to e `pass` and step f `not-run` with a reason that names
/// tmux. A step `fail` is a fault. Reads no file itself.
fn oc2_live_check(record: &Value, exists: &dyn Fn(&str) -> bool) -> Vec<String> {
    let Some(steps) = record["steps"].as_object() else {
        return vec!["steps is not an object".into()];
    };
    let mut f = Vec::new();
    if steps.keys().map(String::as_str).ne(OC2_LIVE_STEPS) {
        f.push(format!("the steps are {:?}, not a to f", steps.keys().collect::<Vec<_>>()));
    }
    let result = |id: &str| record["steps"][id]["result"].as_str().unwrap_or_default();
    for id in OC2_LIVE_STEPS {
        let step = &record["steps"][id];
        let mark = step["mark"].as_str().unwrap_or_default();
        match result(id) {
            "pass" => {
                if mark.is_empty() {
                    f.push(format!("{id}: pass with no mark"));
                }
                let evidence: Vec<&str> = step["evidence"].as_array().into_iter().flatten().map(|p| p.as_str().unwrap_or_default()).collect();
                if evidence.is_empty() {
                    f.push(format!("{id}: pass with no evidence"));
                }
                for p in evidence {
                    if !p.starts_with(OC2_LIVE_DIR) || p.split('/').any(|c| c == "..") || !exists(p) {
                        f.push(format!("{id}: evidence {p:?} is not a file of {OC2_LIVE_DIR} that exists"));
                    }
                }
            }
            "not-run" if mark.is_empty() => f.push(format!("{id}: not-run with no reason")),
            "not-run" => {}
            "fail" => f.push(format!("{id}: fail: {mark}")),
            other => f.push(format!("{id}: the result {other:?} is not pass, fail or not-run")),
        }
    }
    if result("e") == "pass" && record["steps"]["e"]["tui"].as_str().unwrap_or_default().is_empty() {
        f.push("e: pass with no tui text".into());
    }
    let all = |r: &str| OC2_LIVE_STEPS.into_iter().all(|id| result(id) == r);
    let no_tmux = OC2_LIVE_STEPS[..5].iter().all(|&id| result(id) == "pass")
        && result("f") == "not-run"
        && record["steps"]["f"]["mark"].as_str().unwrap_or_default().contains("tmux");
    if !all("pass") && !all("not-run") && !no_tmux {
        f.push("the results are not all pass, not all not-run, and not a to e pass with f not-run for tmux".into());
    }
    let at_least = |v: &str| v.split('.').map(|n| n.parse::<u64>().unwrap_or(0)).cmp([2, 4, 3]).is_ge();
    match record["opencode"].as_str() {
        None => f.push("opencode is not a string".into()),
        Some(v) if OC2_LIVE_STEPS.into_iter().any(|id| result(id) == "pass") && !at_least(v) => {
            f.push(format!("opencode {v:?} is not 2.4.3 or later"));
        }
        Some(_) => {}
    }
    f
}

#[test]
fn oc2_live_run_record_has_the_six_steps_and_its_evidence() {
    let record: Value = serde_json::from_str(&fx("opencode/live/run-2x.json")).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let exists = |p: &str| std::fs::metadata(root.join(p)).is_ok_and(|m| m.is_file() && m.len() > 0);
    let faults = oc2_live_check(&record, &exists);
    assert!(faults.is_empty(), "faults of fixtures/opencode/live/run-2x.json: {faults:#?}");
}

#[test]
fn oc2_live_run_check_refuses_a_bad_record() {
    let pass = serde_json::json!({"result": "pass", "mark": "m", "evidence": ["fixtures/opencode/live/x.txt"]});
    let mut good = serde_json::json!({"opencode": "2.4.3", "steps": {}});
    for id in OC2_LIVE_STEPS {
        good["steps"][id] = pass.clone();
    }
    good["steps"]["e"]["tui"] = "t".into();
    let exists = |p: &str| p.ends_with("/x.txt");
    assert_eq!(oc2_live_check(&good, &exists), Vec::<String>::new());
    let mut none = good.clone();
    for id in OC2_LIVE_STEPS {
        none["steps"][id] = serde_json::json!({"result": "not-run", "mark": "no OpenCode 2.x binary", "evidence": []});
    }
    none["opencode"] = "".into();
    assert_eq!(oc2_live_check(&none, &exists), Vec::<String>::new());
    let mut no_reason = none.clone();
    no_reason["steps"]["c"]["mark"] = "".into();
    assert!(!oc2_live_check(&no_reason, &exists).is_empty(), "not refused: a not-run step with no reason");
    let mut no_tmux = good.clone();
    no_tmux["steps"]["f"] = serde_json::json!({"result": "not-run", "mark": "tmux is absent", "evidence": []});
    assert_eq!(oc2_live_check(&no_tmux, &exists), Vec::<String>::new());
    let refused = |change: &dyn Fn(&mut Value), why: &str| {
        let mut r = good.clone();
        change(&mut r);
        assert!(!oc2_live_check(&r, &exists).is_empty(), "not refused: {why}");
    };
    refused(&|r| r["steps"]["c"]["result"] = "fail".into(), "a step with fail");
    refused(&|r| r["steps"]["d"]["result"] = "not-run".into(), "one step not-run among pass");
    refused(&|r| r["steps"]["a"]["mark"] = "".into(), "a pass with no mark");
    refused(&|r| r["steps"]["b"]["evidence"] = serde_json::json!([]), "a pass with no evidence");
    refused(&|r| r["steps"]["b"]["evidence"] = serde_json::json!(["fixtures/opencode/live/missing.txt"]), "missing evidence");
    refused(&|r| r["steps"]["b"]["evidence"] = serde_json::json!(["fixtures/opencode/help/opencode.txt"]), "evidence outside live/");
    refused(&|r| r["steps"]["b"]["evidence"] = serde_json::json!(["fixtures/opencode/live/../live/x.txt"]), "evidence with ..");
    refused(&|r| r["steps"]["e"]["tui"] = "".into(), "step e with no tui text");
    refused(&|r| r["opencode"] = "2.4.2".into(), "a version below 2.4.3");
    refused(
        &|r| {
            r["steps"].as_object_mut().unwrap().remove("f");
        },
        "five steps",
    );
    refused(
        &|r| r["steps"]["f"] = serde_json::json!({"result": "not-run", "mark": "no network", "evidence": []}),
        "f not-run for a reason that is not tmux",
    );
}
