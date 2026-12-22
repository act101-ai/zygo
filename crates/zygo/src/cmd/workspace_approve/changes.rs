//! VG§6.5: what `zygo workspace approve` shows of a new verification policy against the policy in force: the known
//! changes that can make the gate weaker, from the parsed TOML, and the line difference. The policy format belongs to
//! the runtime (VG§6.1), so a shape that is not understood is named, never skipped.

use std::collections::{BTreeMap, BTreeSet};

use toml::{Table, Value};

use super::super::workspace::line;

pub(super) const INCOMPLETE: &str = "this list can be incomplete; read the difference";
/// The largest table of the line difference (old lines x new lines) after the equal head and tail are cut.
const LCS_CELLS: usize = 4_000_000;

/// The entries of an array of tables, by `id`; an entry with no `id` is its own key.
type Entries<'a> = BTreeMap<String, &'a Table>;

/// `None`: a shape that is not understood, also two entries with one `id`.
fn entries(v: Option<&Value>) -> Option<Entries<'_>> {
    let mut out = Entries::new();
    let Some(v) = v else { return Some(out) };
    for item in v.as_array()? {
        let table = item.as_table()?;
        let key = table.get("id").and_then(Value::as_str).map_or_else(|| item.to_string(), str::to_string);
        if out.insert(key, table).is_some() {
            return None;
        }
    }
    Some(out)
}

/// The strings of an array, none when there is no array; `None`: a shape that is not understood.
fn strings(v: Option<&Value>) -> Option<Vec<&str>> {
    let Some(v) = v else { return Some(Vec::new()) };
    v.as_array()?.iter().map(Value::as_str).collect()
}

/// The table `v`, empty when there is none; `None`: a shape that is not understood.
fn table(v: Option<&Value>) -> Option<Table> {
    v.map_or_else(|| Some(Table::new()), |v| v.as_table().cloned())
}

fn cannot_compare(what: &str) -> String {
    format!("{} changed in a form that zygo cannot compare", line(what))
}

/// A TOML value, or `none`.
fn show(value: Option<&Value>) -> String {
    value.map_or_else(|| "none".into(), |v| line(&v.to_string()))
}

/// The line `<what>: <old> -> <new>` when the values differ.
fn differs(what: &str, old: Option<&Value>, new: Option<&Value>, out: &mut Vec<String>) {
    if old != new {
        out.push(format!("{what}: {} -> {}", show(old), show(new)));
    }
}

/// The strings of `old` that `new` does not have; a shape that is not understood is named `what`.
fn gone<'a>(what: &str, old: Option<&'a Value>, new: Option<&Value>, out: &mut Vec<String>) -> Vec<&'a str> {
    match (strings(old), strings(new)) {
        (Some(x), Some(y)) => x.into_iter().filter(|e| !y.contains(e)).collect(),
        _ => {
            if old != new {
                out.push(cannot_compare(what));
            }
            Vec::new()
        }
    }
}

/// The entries of the section `key` on both sides; `None` when one has a shape that is not understood.
fn section<'a>(old: &'a Table, new: &'a Table, key: &str, out: &mut Vec<String>) -> Option<(Entries<'a>, Entries<'a>)> {
    let (a, b) = (old.get(key), new.get(key));
    let both = entries(a).zip(entries(b));
    if both.is_none() && a != b {
        out.push(cannot_compare(key));
    }
    both
}

fn meta(old: &Table, new: &Table, out: &mut Vec<String>) {
    let (a, b) = (old.get("meta"), new.get("meta"));
    let Some((x, y)) = table(a).zip(table(b)) else {
        if a != b {
            out.push(cannot_compare("meta"));
        }
        return;
    };
    for key in ["provider", "downgrade", "mode"] {
        differs(&format!("changed meta.{key}"), x.get(key), y.get(key), out);
    }
}

/// The folders of a `roots` array; `None` when it is not an array of strings.
fn folders(v: Option<&Value>) -> Option<Vec<&str>> {
    v?.as_array()?
        .iter()
        .map(|r| {
            let r = r.as_str()?;
            let r = r.strip_prefix("./").unwrap_or(r).trim_end_matches('/');
            Some(if r == "." { "" } else { r })
        })
        .collect()
}

fn covered(root: &str, by: &str) -> bool {
    let inside = || !root.split('/').any(|p| p == "..") && root.strip_prefix(by).is_some_and(|r| r.starts_with('/'));
    root == by || by.is_empty() || inside()
}

fn roots(id: &str, old: Option<&Value>, new: Option<&Value>, out: &mut Vec<String>) {
    if old == new {
        return;
    }
    let change = format!("(roots {} -> {})", show(old), show(new));
    match (folders(old), folders(new)) {
        (Some(x), Some(y)) => {
            let within = |a: &[&str], b: &[&str]| a.iter().all(|r| b.iter().any(|by| covered(r, by)));
            if !within(&x, &y) {
                out.push(format!("runner covers less: {} {change}", line(id)));
            }
            // A path with no runner gets the full commands of all runners, so more cover can remove tests.
            if !within(&y, &x) {
                out.push(format!("runner covers more: {} {change}", line(id)));
            }
        }
        _ => out.push(format!("the roots of runner {} changed {change}", line(id))),
    }
}

fn test_mapping(id: &str, old: Option<&Value>, new: Option<&Value>, out: &mut Vec<String>) {
    let what = format!("test_mapping of runner {}", line(id));
    let Some((x, y)) = table(old).zip(table(new)) else {
        if old != new {
            out.push(format!("{what} changed in a form that zygo cannot compare"));
        }
        return;
    };
    for (source, tests) in &x {
        let now = y.get(source);
        let source = line(source);
        match now {
            None => out.push(format!("{what}: removed {source}")),
            Some(now) => {
                let entry = format!("{what}, {source},");
                for test in gone(&entry, Some(tests), Some(now), out) {
                    out.push(format!("{what}: {source} covers less: {} removed", show(Some(&test.into()))));
                }
                // A shape that is not understood is already named above.
                for test in gone(&entry, Some(now), Some(tests), &mut Vec::new()) {
                    out.push(format!("{what}: {source} covers more: {} added", show(Some(&test.into()))));
                }
            }
        }
    }
    // A changed file with no entry gets the full command, so a new entry can remove tests.
    for source in y.keys().filter(|s| !x.contains_key(s.as_str())) {
        out.push(format!("{what}: new entry {}", line(source)));
    }
}

fn runners(old: &Table, new: &Table, out: &mut Vec<String>) {
    let Some((x, y)) = section(old, new, "runners", out) else { return };
    for (id, before) in &x {
        let Some(after) = y.get(id) else {
            out.push(format!("runner removed: {}", line(id)));
            continue;
        };
        roots(id, before.get("roots"), after.get("roots"), out);
        for key in ["targeted", "full"] {
            differs(&format!("changed test command of runner {} ({key})", line(id)), before.get(key), after.get(key), out);
        }
        // With these a command that ran no test can count as a pass.
        differs(&format!("changed count_format of runner {}", line(id)), before.get("count_format"), after.get("count_format"), out);
        if let Some(now) = after.get("nonempty_tests") {
            differs(&format!("changed nonempty_tests of runner {}", line(id)), before.get("nonempty_tests"), Some(now), out);
        }
        test_mapping(id, before.get("test_mapping"), after.get("test_mapping"), out);
    }
    for (id, after) in y.iter().filter(|(id, _)| !x.contains_key(*id)) {
        out.push(format!("new runner: {} (targeted {}, full {})", line(id), show(after.get("targeted")), show(after.get("full"))));
    }
}

fn targets(old: &Table, new: &Table, out: &mut Vec<String>) {
    let Some((x, y)) = section(old, new, "targets", out) else { return };
    for (id, before) in &x {
        match y.get(id) {
            None => out.push(format!("target removed: {}", line(id))),
            Some(after) => {
                differs(&format!("changed command of target {} (argv)", line(id)), before.get("argv"), after.get("argv"), out);
                let keys: BTreeSet<&String> = before.keys().chain(after.keys()).filter(|k| !matches!(k.as_str(), "id" | "argv")).collect();
                for key in keys {
                    differs(&format!("changed {} of target {}", line(key), line(id)), before.get(key), after.get(key), out);
                }
            }
        }
    }
}

fn equivalence_groups(old: &Table, new: &Table, out: &mut Vec<String>) {
    let Some((x, y)) = section(old, new, "equivalence_groups", out) else { return };
    for (id, after) in &y {
        let Some(before) = x.get(id) else {
            out.push(format!("new equivalence group: {}", line(id)));
            continue;
        };
        for key in ["targets", "scope"] {
            let what = format!("equivalence_groups.{id}.{key}");
            for added in gone(&what, after.get(key), before.get(key), out) {
                out.push(format!("equivalence group {} has more {key}: {}", line(id), show(Some(&added.into()))));
            }
        }
    }
}

/// VG§6.5: a changed setting of a tier, and each check or runner that a tier does not list any more.
fn tiers(old: &Table, new: &Table, out: &mut Vec<String>) {
    let (a, b) = (old.get("tiers"), new.get("tiers"));
    let Some((x, y)) = table(a).zip(table(b)) else {
        if a != b {
            out.push(cannot_compare("tiers"));
        }
        return;
    };
    // Whether the tier `name` of the new policy lists the check `id`.
    let has = |name: &str, id: &str| strings(y.get(name).and_then(|t| t.get("checks"))).is_some_and(|l| l.contains(&id));
    for (name, before) in &x {
        let (a, b) = (Some(before), y.get(name));
        let Some((before, after)) = table(a).zip(table(b)) else {
            if a != b {
                out.push(cannot_compare(&format!("tiers.{name}")));
            }
            continue;
        };
        let name = line(name);
        for key in ["execution", "provider", "kind"] {
            differs(&format!("changed tiers.{name}.{key}"), before.get(key), after.get(key), out);
        }
        for id in gone(&format!("tiers.{name}.checks"), before.get("checks"), after.get("checks"), out) {
            // The tiers `local` and `integration` run before a change is merged.
            let gate = |t: &str| matches!(t, "local" | "integration");
            if gate(&name) && has("async", id) && !has("local", id) && !has("integration", id) {
                out.push(format!("check moved from tiers.{name} to tiers.async: {}", line(id)));
            } else {
                out.push(format!("check removed from tiers.{name}: {}", line(id)));
            }
        }
        for id in gone(&format!("tiers.{name}.runners"), before.get("runners"), after.get("runners"), out) {
            out.push(format!("runner removed from tiers.{name}: {}", line(id)));
        }
    }
}

fn fallbacks(old: &Table, new: &Table, out: &mut Vec<String>) {
    let (a, b) = (old.get("fallbacks"), new.get("fallbacks"));
    let Some((x, y)) = table(a).zip(table(b)) else {
        if a != b {
            out.push(cannot_compare("fallbacks"));
        }
        return;
    };
    for (key, before) in &x {
        differs(&format!("changed fallbacks.{}", line(key)), Some(before), y.get(key), out);
    }
}

/// Each `short_circuit_verdicts` entry under `v`, with the path of its table.
fn verdicts(v: &Value, path: &str, out: &mut BTreeSet<(String, String)>) {
    match v {
        Value::Table(t) => {
            for (key, v) in t {
                if key == "short_circuit_verdicts" {
                    let list = v.as_array().map_or_else(|| vec![v], |a| a.iter().collect());
                    let shown = if path.is_empty() { "the top table" } else { path };
                    out.extend(list.into_iter().map(|e| (shown.to_string(), e.to_string())));
                } else if path.is_empty() {
                    verdicts(v, key, out);
                } else {
                    verdicts(v, &format!("{path}.{key}"), out);
                }
            }
        }
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                let id = item.get("id").and_then(Value::as_str).map_or_else(|| i.to_string(), str::to_string);
                verdicts(item, &format!("{path}[{id}]"), out);
            }
        }
        _ => {}
    }
}

fn short_circuits(old: &Table, new: &Table, out: &mut Vec<String>) {
    let of = |t: &Table| {
        let mut set = BTreeSet::new();
        verdicts(&Value::Table(t.clone()), "", &mut set);
        set
    };
    let before = of(old);
    for (path, entry) in of(new).difference(&before) {
        out.push(format!("new short_circuit_verdicts entry: {}: {}", line(path), line(entry)));
    }
}

/// The known changes from `old` to `new` that can make the gate weaker.
fn weaker(old: &Table, new: &Table) -> Vec<String> {
    let mut out = Vec::new();
    for part in [meta, tiers, runners, targets, equivalence_groups, fallbacks, short_circuits] {
        part(old, new, &mut out);
    }
    out
}

/// The list of VG§6.5 with its heading and its last line.
pub(super) fn weaker_list(old: &[u8], new: &[u8]) -> Vec<String> {
    let parse = |b: &[u8]| std::str::from_utf8(b).ok().and_then(|t| t.parse::<Table>().ok());
    let changes = match (parse(old), parse(new)) {
        (Some(a), Some(b)) => weaker(&a, &b),
        _ => vec![cannot_compare("the policy")],
    };
    let mut out = vec!["changes that make the gate weaker:".to_string()];
    out.extend(changes.into_iter().map(|c| format!("  {c}")));
    out.push(format!("  {INCOMPLETE}"));
    out
}

/// The removed and added lines from `old` to `new` (a longest common subsequence). Past [`LCS_CELLS`] each line of the
/// changed part is removed and added.
pub(super) fn difference(old: &[u8], new: &[u8]) -> Vec<String> {
    let split = |b: &'_ [u8]| String::from_utf8_lossy(b).split_inclusive('\n').map(str::to_string).collect::<Vec<_>>();
    let (a, b) = (split(old), split(new));
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..].iter().rev().zip(b[head..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let shown = |sign: char, l: &str| format!("    {sign} {}", line(l.strip_suffix('\n').unwrap_or(l)));
    let (n, m) = (a.len(), b.len());
    if n.saturating_mul(m) > LCS_CELLS {
        return a.iter().map(|l| shown('-', l)).chain(b.iter().map(|l| shown('+', l))).collect();
    }
    // `len[i][j]`: the common lines of `a[i..]` and `b[j..]`.
    let mut len = vec![0u32; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            len[at(i, j)] = if a[i] == b[j] { len[at(i + 1, j + 1)] + 1 } else { len[at(i + 1, j)].max(len[at(i, j + 1)]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            (i, j) = (i + 1, j + 1);
        } else if i < n && (j == m || len[at(i + 1, j)] >= len[at(i, j + 1)]) {
            out.push(shown('-', &a[i]));
            i += 1;
        } else {
            out.push(shown('+', &b[j]));
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = r##"
[meta]
schema = 1
adr = "docs/adr/0001.md"
provider = "act-lite"
downgrade = "fail-closed"
mode = "shadow"
[[runners]]
id = "rust"
roots = ["crates", "tools"]
targeted = ["cargo", "test", "{target}"]
full = ["cargo", "test"]
count_format = "rust"
test_mapping = { "crates" = ["checks/a.rs", "checks/b.rs"], "tools" = ["checks/t.rs"] }
[[runners]]
id = "web"
roots = ["web"]
full = ["pnpm", "test"]
[tiers.local]
execution = "automatic"
checks = ["unit", "lint"]
kind = "test"
runners = ["rust", "web"]
provider = "required"
[tiers.integration]
execution = "manual"
checks = ["seam"]
kind = "test"
runners = ["rust"]
provider = "optional"
[tiers.async]
execution = "manual"
checks = ["soak"]
kind = "test"
runners = ["web"]
provider = "none"
[fallbacks]
full_local = "#fallback"
integration = "#fallback"
[[targets]]
id = "linux"
configuration = "default"
argv = ["env"]
[[targets]]
id = "windows"
configuration = "default"
[[equivalence_groups]]
id = "portable"
targets = ["linux", "windows"]
configuration = "default"
scope = ["checks/a.rs"]
"##;

    fn changes(new: &str) -> Vec<String> {
        weaker(&OLD.parse().unwrap(), &new.parse().unwrap())
    }

    fn edit(from: &str, to: &str) -> Vec<String> {
        assert!(OLD.contains(from), "{from}");
        changes(&OLD.replacen(from, to, 1))
    }

    #[test]
    fn no_line_for_the_same_or_a_stronger_policy() {
        assert_eq!(changes(OLD), Vec::<String>::new());
        assert_eq!(edit(r#"roots = ["crates", "tools"]"#, r#"roots = ["tools", "crates"]"#), Vec::<String>::new());
        // A new target only adds checks.
        assert_eq!(changes(&format!("{OLD}[[targets]]\nid = \"mac\"\nconfiguration = \"default\"\n")), Vec::<String>::new());
        assert_eq!(edit(r#"checks = ["seam"]"#, r#"checks = ["seam", "more"]"#), Vec::<String>::new());
        assert_eq!(edit(r#"scope = ["checks/a.rs"]"#, "scope = []"), Vec::<String>::new());
    }

    #[test]
    fn a_removed_or_moved_check_or_runner_of_a_tier() {
        assert_eq!(edit(r#"checks = ["unit", "lint"]"#, r#"checks = ["unit"]"#), ["check removed from tiers.local: lint"]);
        let moved = OLD.replace(r#"checks = ["seam"]"#, "checks = []").replace(r#"checks = ["soak"]"#, r#"checks = ["soak", "seam"]"#);
        assert_eq!(changes(&moved), ["check moved from tiers.integration to tiers.async: seam"]);
        // Out of one tier and into another that runs before the merge: still removed from its tier.
        let moved = OLD.replace(r#"checks = ["unit", "lint"]"#, r#"checks = ["unit"]"#).replace(r#"["seam"]"#, r#"["seam", "lint"]"#);
        assert_eq!(changes(&moved), ["check removed from tiers.local: lint"]);
        assert_eq!(edit(r#"runners = ["rust", "web"]"#, r#"runners = ["rust"]"#), ["runner removed from tiers.local: web"]);
        assert_eq!(edit(r#"checks = ["soak"]"#, "checks = []"), ["check removed from tiers.async: soak"]);
    }

    #[test]
    fn a_changed_tier_or_meta_setting() {
        assert_eq!(edit(r#"execution = "automatic""#, r#"execution = "manual""#), [r#"changed tiers.local.execution: "automatic" -> "manual""#]);
        assert_eq!(edit(r#"provider = "required""#, r#"provider = "none""#), [r#"changed tiers.local.provider: "required" -> "none""#]);
        assert_eq!(edit("kind = \"test\"", "kind = \"smoke\""), [r#"changed tiers.local.kind: "test" -> "smoke""#]);
        for (from, to, line) in [
            (r#"provider = "act-lite""#, r#"provider = "none""#, r#"changed meta.provider: "act-lite" -> "none""#),
            (r#"downgrade = "fail-closed""#, r#"downgrade = "degrade""#, r#"changed meta.downgrade: "fail-closed" -> "degrade""#),
            (r#"mode = "shadow""#, "", r#"changed meta.mode: "shadow" -> none"#),
        ] {
            assert_eq!(edit(from, to), [line]);
        }
    }

    #[test]
    fn runners_removed_or_covering_less() {
        assert_eq!(edit("[[runners]]\nid = \"web\"\nroots = [\"web\"]\nfull = [\"pnpm\", \"test\"]\n", ""), ["runner removed: web"]);
        assert_eq!(
            edit(r#"roots = ["crates", "tools"]"#, r#"roots = ["crates/a", "tools"]"#),
            [r#"runner covers less: rust (roots ["crates", "tools"] -> ["crates/a", "tools"])"#]
        );
    }

    #[test]
    fn a_new_runner() {
        let new = format!("{OLD}[[runners]]\nid = \"go\"\nroots = [\"go\"]\nfull = [\"go\", \"test\"]\n");
        assert_eq!(changes(&new), [r#"new runner: go (targeted none, full ["go", "test"])"#]);
    }

    #[test]
    fn a_runner_that_covers_more() {
        assert_eq!(edit(r#"roots = ["web"]"#, r#"roots = ["web", "docs"]"#), [r#"runner covers more: web (roots ["web"] -> ["web", "docs"])"#]);
    }

    #[test]
    fn a_new_or_wider_test_mapping() {
        assert_eq!(edit(r#"["checks/t.rs"] }"#, r#"["checks/t.rs"], "docs" = ["checks/d.rs"] }"#), ["test_mapping of runner rust: new entry docs"]);
        assert_eq!(
            edit(r#""checks/b.rs"]"#, r#""checks/b.rs", "checks/c.rs"]"#),
            [r#"test_mapping of runner rust: crates covers more: "checks/c.rs" added"#]
        );
        let web = "full = [\"pnpm\", \"test\"]\n";
        assert_eq!(edit(web, &format!("{web}test_mapping = {{ \"web\" = [\"a.js\"] }}\n")), ["test_mapping of runner web: new entry web"]);
    }

    #[test]
    fn a_changed_field_of_a_target() {
        assert_eq!(
            edit("id = \"windows\"\nconfiguration = \"default\"", "id = \"windows\"\nconfiguration = \"msvc\""),
            [r#"changed configuration of target windows: "default" -> "msvc""#]
        );
        assert_eq!(edit("id = \"windows\"\n", "id = \"windows\"\nos = \"nt\"\n"), [r#"changed os of target windows: none -> "nt""#]);
    }

    #[test]
    fn a_changed_command_of_a_runner_or_target() {
        assert_eq!(
            edit(r#"["cargo", "test", "{target}"]"#, r#"["true"]"#),
            [r#"changed test command of runner rust (targeted): ["cargo", "test", "{target}"] -> ["true"]"#]
        );
        assert_eq!(edit(r#"full = ["pnpm", "test"]"#, ""), [r#"changed test command of runner web (full): ["pnpm", "test"] -> none"#]);
        assert_eq!(edit(r#"argv = ["env"]"#, r#"argv = ["true"]"#), [r#"changed command of target linux (argv): ["env"] -> ["true"]"#]);
        assert_eq!(
            edit("id = \"windows\"\n", "id = \"windows\"\nargv = [\"true\"]\n"),
            [r#"changed command of target windows (argv): none -> ["true"]"#]
        );
        assert_eq!(edit("[[targets]]\nid = \"windows\"\nconfiguration = \"default\"\n", ""), ["target removed: windows"]);
    }

    /// With these a command that ran no test can count as a pass.
    #[test]
    fn a_changed_count_of_the_tests() {
        assert_eq!(
            edit(r#"count_format = "rust""#, r#"count_format = "exit-code""#),
            [r#"changed count_format of runner rust: "rust" -> "exit-code""#]
        );
        assert_eq!(edit(r#"count_format = "rust""#, ""), [r#"changed count_format of runner rust: "rust" -> none"#]);
        let web = "id = \"web\"\n";
        assert_eq!(edit(web, "id = \"web\"\nnonempty_tests = true\n"), ["changed nonempty_tests of runner web: none -> true"]);
    }

    #[test]
    fn a_removed_or_reduced_test_mapping() {
        assert_eq!(edit(r#", "tools" = ["checks/t.rs"]"#, ""), ["test_mapping of runner rust: removed tools"]);
        assert_eq!(edit(r#", "checks/b.rs"]"#, "]"), [r#"test_mapping of runner rust: crates covers less: "checks/b.rs" removed"#]);
    }

    #[test]
    fn a_changed_fallback() {
        assert_eq!(edit(r##"full_local = "#fallback""##, r##"full_local = "#none""##), [r##"changed fallbacks.full_local: "#fallback" -> "#none""##]);
        assert_eq!(edit(r##"integration = "#fallback""##, ""), [r##"changed fallbacks.integration: "#fallback" -> none"##]);
    }

    #[test]
    fn a_new_or_wider_equivalence_group() {
        let new = format!("{OLD}[[equivalence_groups]]\nid = \"other\"\ntargets = [\"linux\", \"windows\"]\n");
        assert_eq!(changes(&new), ["new equivalence group: other"]);
        assert_eq!(
            edit(r#"targets = ["linux", "windows"]"#, r#"targets = ["linux", "windows", "mac"]"#),
            [r#"equivalence group portable has more targets: "mac""#]
        );
        assert_eq!(
            edit(r#"scope = ["checks/a.rs"]"#, r#"scope = ["checks/a.rs", "checks/b.rs"]"#),
            [r#"equivalence group portable has more scope: "checks/b.rs""#]
        );
    }

    #[test]
    fn a_short_circuit_anywhere_and_a_table_with_no_id() {
        assert_eq!(
            edit("[tiers.async]\n", "[tiers.async]\nshort_circuit_verdicts = \"X\"\n"),
            [r#"new short_circuit_verdicts entry: tiers.async: "X""#]
        );
        assert_eq!(
            edit("[tiers.async]\n", "[other.deep]\nshort_circuit_verdicts = [\"X\"]\n[tiers.async]\n"),
            [r#"new short_circuit_verdicts entry: other.deep: "X""#]
        );
        let top = format!("short_circuit_verdicts = [\"X\"]\n{OLD}");
        assert_eq!(changes(&top), [r#"new short_circuit_verdicts entry: the top table: "X""#]);
        let two = "[[gates]]\nshort_circuit_verdicts = [\"X\"]\n[[gates]]\n";
        let new: Table = format!("{two}short_circuit_verdicts = [\"X\"]\n").parse().unwrap();
        assert_eq!(weaker(&two.parse().unwrap(), &new), [r#"new short_circuit_verdicts entry: gates[1]: "X""#]);
    }

    #[test]
    fn unknown_shapes_are_named_and_do_not_panic() {
        for (new, line) in [
            ("meta = 1", "meta changed in a form that zygo cannot compare"),
            ("runners = 1", "runners changed in a form that zygo cannot compare"),
            ("targets = 1", "targets changed in a form that zygo cannot compare"),
            ("equivalence_groups = 1", "equivalence_groups changed in a form that zygo cannot compare"),
            ("tiers = []", "tiers changed in a form that zygo cannot compare"),
            ("fallbacks = []", "fallbacks changed in a form that zygo cannot compare"),
            ("[tiers]\nlocal = 1", "tiers.local changed in a form that zygo cannot compare"),
            ("[tiers.local]\nchecks = [{ id = \"unit\" }]", "tiers.local.checks changed in a form that zygo cannot compare"),
        ] {
            assert!(changes(new).iter().any(|c| c == line), "{new}: {:?}", changes(new));
        }
        assert_eq!(
            edit(r#"test_mapping = { "crates" = ["checks/a.rs", "checks/b.rs"], "tools" = ["checks/t.rs"] }"#, "test_mapping = 1"),
            ["test_mapping of runner rust changed in a form that zygo cannot compare"]
        );
        // The same unknown shape on both sides is no change.
        let same: Table = "meta = 1\nrunners = 1\ntiers = 2\nfallbacks = 3\ntargets = 4\nequivalence_groups = 5".parse().unwrap();
        assert_eq!(weaker(&same, &same), Vec::<String>::new());
    }

    #[test]
    fn the_line_difference() {
        assert_eq!(difference(b"a\nb\nc\n", b"a\nc\nd\n"), ["    - b", "    + d"]);
        assert_eq!(difference(b"a\n", b"a"), ["    - a", "    + a"]);
        let big = "x\n".repeat(3000);
        assert_eq!(difference(big.as_bytes(), "y\n".repeat(3000).as_bytes()).len(), 6000);
    }
}
