//! VG§6.5: what `zygo workspace approve` shows of a new verification policy against the policy in force: the known
//! changes that make the gate weaker, from the parsed TOML, and the line difference. The policy format belongs to the
//! runtime (VG§6.1), so a shape that is not understood is named, never skipped.

use std::collections::{BTreeMap, BTreeSet};

use toml::{Table, Value};

use super::super::workspace::line;

pub(super) const INCOMPLETE: &str = "this list can be incomplete; read the difference";
/// The largest table of the line difference (old lines x new lines) after the equal head and tail are cut.
const LCS_CELLS: usize = 4_000_000;

/// The entries of a list of runners or checks, by `id`; an entry with no `id` is its own key.
type Entries<'a> = BTreeMap<String, Vec<&'a Value>>;

/// `None`: a shape that is not understood.
fn entries(v: Option<&Value>) -> Option<Entries<'_>> {
    let mut out = Entries::new();
    match v {
        None => {}
        Some(Value::Array(items)) => {
            for item in items {
                let key = item.get("id").and_then(Value::as_str).map_or_else(|| item.to_string(), str::to_string);
                out.entry(key).or_default().push(item);
            }
        }
        Some(Value::Table(t)) if t.values().all(Value::is_table) => out.extend(t.iter().map(|(k, v)| (k.clone(), vec![v]))),
        Some(_) => return None,
    }
    Some(out)
}

fn cannot_compare(what: &str) -> String {
    format!("{} changed in a form that zygo cannot compare", line(what))
}

/// One or more TOML values, or `none`.
fn show(values: &[&Value]) -> String {
    if values.is_empty() {
        return "none".into();
    }
    line(&values.iter().map(|v| v.to_string()).collect::<Vec<_>>().join(", "))
}

fn is_command(key: &str) -> bool {
    matches!(key, "cmd" | "command" | "argv") || ["_cmd", "_command", "_argv"].iter().any(|s| key.ends_with(s))
}

/// One line for each command key of `what` whose values differ.
fn commands(what: &str, old: &[&Value], new: &[&Value], out: &mut Vec<String>) {
    let keys: BTreeSet<&String> = old.iter().chain(new).filter_map(|v| v.as_table()).flat_map(Table::keys).filter(|k| is_command(k)).collect();
    for key in keys {
        let of = |items: &[&'_ Value]| items.iter().filter_map(|v| v.get(key.as_str())).cloned().collect::<Vec<_>>();
        let (a, b) = (of(old), of(new));
        if a != b {
            let (a, b): (Vec<&Value>, Vec<&Value>) = (a.iter().collect(), b.iter().collect());
            out.push(format!("changed test command of {what} ({}): {} -> {}", line(key), show(&a), show(&b)));
        }
    }
}

/// The folders of the `roots` arrays of `items`; `None` when one entry has no array of strings.
fn folders<'a>(items: &[&'a Value]) -> Option<Vec<&'a str>> {
    let mut out = Vec::new();
    for item in items {
        for root in item.get("roots")?.as_array()? {
            let r = root.as_str()?;
            let r = r.strip_prefix("./").unwrap_or(r).trim_end_matches('/');
            out.push(if r == "." { "" } else { r });
        }
    }
    Some(out)
}

fn covered(root: &str, by: &str) -> bool {
    let inside = || !root.split('/').any(|p| p == "..") && root.strip_prefix(by).is_some_and(|r| r.starts_with('/'));
    root == by || by.is_empty() || inside()
}

fn roots(id: &str, old: &[&Value], new: &[&Value], out: &mut Vec<String>) {
    let raw = |items: &[&'_ Value]| items.iter().filter_map(|v| v.get("roots")).map(Value::to_string).collect::<Vec<_>>();
    let (a, b) = (raw(old), raw(new));
    if a == b {
        return;
    }
    let shown = |v: &[String]| if v.is_empty() { "none".to_string() } else { line(&v.join(", ")) };
    let change = format!("(roots {} -> {})", shown(&a), shown(&b));
    match (folders(old), folders(new)) {
        (Some(x), Some(y)) if x.iter().all(|r| y.iter().any(|by| covered(r, by))) => {}
        (Some(_), Some(_)) => out.push(format!("runner covers less: {} {change}", line(id))),
        _ => out.push(format!("the roots of runner {} changed {change}", line(id))),
    }
}

fn runners(old: &Table, new: &Table, out: &mut Vec<String>) {
    let (a, b) = (old.get("runners"), new.get("runners"));
    let (Some(x), Some(y)) = (entries(a), entries(b)) else {
        if a != b {
            out.push(cannot_compare("runners"));
        }
        return;
    };
    for (id, before) in &x {
        match y.get(id) {
            None => out.push(format!("runner removed: {}", line(id))),
            Some(after) => {
                roots(id, before, after, out);
                commands(&format!("runner {}", line(id)), before, after, out);
            }
        }
    }
}

/// The checks of each tier. A tier whose shape is not understood has no checks here and, when it changed, a line.
fn tiers<'a>(t: &'a Table, other: &Table, out: &mut Vec<String>) -> BTreeMap<&'a str, Entries<'a>> {
    let mut all = BTreeMap::new();
    let Some(tiers) = t.get("tiers") else { return all };
    let Some(tiers) = tiers.as_table() else {
        if t.get("tiers") != other.get("tiers") {
            out.push(cannot_compare("tiers"));
        }
        return all;
    };
    for (name, tier) in tiers {
        match tier.as_table().and_then(|t| entries(t.get("checks"))) {
            Some(checks) => {
                all.insert(name.as_str(), checks);
            }
            None if other.get("tiers").and_then(|t| t.get(name)) != Some(tier) => out.push(cannot_compare(&format!("tiers.{name}"))),
            None => {}
        }
    }
    all
}

/// The tiers that run before a change is merged.
fn gates(tier: &str) -> bool {
    matches!(tier, "local" | "integration")
}

fn checks(old: &Table, new: &Table, out: &mut Vec<String>) {
    let mut shape = Vec::new();
    let (x, y) = (tiers(old, new, &mut shape), tiers(new, old, &mut shape));
    shape.sort();
    shape.dedup();
    out.append(&mut shape);
    for (&tier, list) in &x {
        for (id, before) in list {
            let at = |t: &str| y.get(t).and_then(|l| l.get(id));
            let name = line(id);
            let after = if let Some(after) = at(tier) {
                after
            } else {
                // Where the check is now: a tier that runs before the merge, else any tier.
                let found = y.keys().find(|t| gates(t) && at(t).is_some()).or_else(|| y.keys().find(|t| at(t).is_some()));
                let Some((&to, after)) = found.and_then(|t| at(t).map(|a| (t, a))) else {
                    out.push(format!("check removed: {name} (tiers.{})", line(tier)));
                    continue;
                };
                if gates(tier) && !gates(to) {
                    out.push(format!("check moved from tiers.{tier} to tiers.{}: {name}", line(to)));
                } else if gates(tier) && x.get(to).is_some_and(|l| l.contains_key(id)) {
                    out.push(format!("check removed from tiers.{tier}: {name}"));
                }
                after
            };
            commands(&format!("check {name} in tiers.{}", line(tier)), before, after, out);
        }
    }
}

fn fallbacks(old: &Table, new: &Table, out: &mut Vec<String>) {
    let (a, b) = (old.get("fallbacks"), new.get("fallbacks"));
    let empty = Table::new();
    let table = |v: Option<&'_ Value>| v.map(|v| v.as_table().cloned());
    let (x, y) = (table(a).unwrap_or_else(|| Some(empty.clone())), table(b).unwrap_or_else(|| Some(empty.clone())));
    let (Some(x), Some(y)) = (x, y) else {
        if a != b {
            out.push(cannot_compare("fallbacks"));
        }
        return;
    };
    for (key, before) in &x {
        let after = y.get(key);
        match before.as_array() {
            Some(list) => {
                let now = after.and_then(Value::as_array);
                if after.is_some() && now.is_none() {
                    out.push(cannot_compare(&format!("fallbacks.{key}")));
                }
                for entry in list.iter().filter(|e| now.is_none_or(|n| !n.contains(e))) {
                    out.push(format!("fallback removed: fallbacks.{}: {}", line(key), show(&[entry])));
                }
            }
            // `adr_ref` names a part of the decision record.
            None if key != "adr_ref" && after != Some(before) => out.push(cannot_compare(&format!("fallbacks.{key}"))),
            None => {}
        }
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

/// The known changes from `old` to `new` that make the gate weaker.
fn weaker(old: &Table, new: &Table) -> Vec<String> {
    let mut out = Vec::new();
    checks(old, new, &mut out);
    runners(old, new, &mut out);
    fallbacks(old, new, &mut out);
    short_circuits(old, new, &mut out);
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

    const OLD: &str = r#"
[[runners]]
id = "rust"
roots = ["crates", "tools"]
targeted_cmd = ["cargo", "test", "{targets}"]
full_cmd = "cargo test"
[[runners]]
id = "web"
roots = ["web"]
full_cmd = "pnpm test"
[[tiers.local.checks]]
id = "unit"
cmd = "make unit"
[[tiers.local.checks]]
id = "lint"
[[tiers.integration.checks]]
id = "seam"
short_circuit_verdicts = ["MERGE"]
[tiers.async]
checks = []
[fallbacks]
adr_ref = "4"
force_integration = ["Cargo.lock", "infra/**"]
"#;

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
        assert_eq!(edit(r#"roots = ["crates", "tools"]"#, r#"roots = ["."]"#), Vec::<String>::new());
        assert_eq!(edit(r#""infra/**"]"#, r#""infra/**", "x"]"#), Vec::<String>::new());
    }

    #[test]
    fn a_removed_or_moved_check() {
        assert_eq!(edit("[[tiers.local.checks]]\nid = \"lint\"\n", ""), ["check removed: lint (tiers.local)"]);
        let moved =
            OLD.replace("[tiers.async]\nchecks = []\n", "").replace("[[tiers.local.checks]]\nid = \"lint\"", "[[tiers.async.checks]]\nid = \"lint\"");
        assert_eq!(changes(&moved), ["check moved from tiers.local to tiers.async: lint"]);
        // Between the two tiers that run before the merge: not in the list.
        assert_eq!(edit("[[tiers.local.checks]]\nid = \"lint\"", "[[tiers.integration.checks]]\nid = \"lint\""), Vec::<String>::new());
    }

    #[test]
    fn a_check_moved_to_async() {
        let new = OLD
            .replace("[tiers.async]\nchecks = []\n", "")
            .replace("[[tiers.integration.checks]]\nid = \"seam\"", "[[tiers.async.checks]]\nid = \"seam\"");
        assert_eq!(
            changes(&new),
            ["check moved from tiers.integration to tiers.async: seam", "new short_circuit_verdicts entry: tiers.async.checks[seam]: \"MERGE\""]
        );
    }

    #[test]
    fn runners_removed_or_covering_less() {
        assert_eq!(edit("[[runners]]\nid = \"web\"\nroots = [\"web\"]\nfull_cmd = \"pnpm test\"\n", ""), ["runner removed: web"]);
        assert_eq!(
            edit(r#"roots = ["crates", "tools"]"#, r#"roots = ["crates/a", "tools"]"#),
            [r#"runner covers less: rust (roots ["crates", "tools"] -> ["crates/a", "tools"])"#]
        );
    }

    #[test]
    fn a_changed_command_also_as_an_argv_array() {
        assert_eq!(
            edit(r#"["cargo", "test", "{targets}"]"#, r#"["true"]"#),
            [r#"changed test command of runner rust (targeted_cmd): ["cargo", "test", "{targets}"] -> ["true"]"#]
        );
        assert_eq!(
            edit(r#"cmd = "make unit""#, r#"cmd = "true""#),
            [r#"changed test command of check unit in tiers.local (cmd): "make unit" -> "true""#]
        );
        assert_eq!(edit(r#"full_cmd = "pnpm test""#, ""), [r#"changed test command of runner web (full_cmd): "pnpm test" -> none"#]);
    }

    #[test]
    fn a_removed_fallback_and_a_new_short_circuit() {
        assert_eq!(edit(r#", "infra/**""#, ""), [r#"fallback removed: fallbacks.force_integration: "infra/**""#]);
        assert_eq!(edit(r#"["MERGE"]"#, r#"["MERGE", "REVIEW"]"#), [r#"new short_circuit_verdicts entry: tiers.integration.checks[seam]: "REVIEW""#]);
        assert_eq!(
            edit("[tiers.async]\n", "[tiers.async]\nshort_circuit_verdicts = \"X\"\n"),
            [r#"new short_circuit_verdicts entry: tiers.async: "X""#]
        );
    }

    #[test]
    fn a_short_circuit_anywhere_and_a_table_with_no_id() {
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
            ("runners = 1", "runners changed in a form that zygo cannot compare"),
            ("tiers = []", "tiers changed in a form that zygo cannot compare"),
            ("fallbacks = []", "fallbacks changed in a form that zygo cannot compare"),
            ("[tiers]\nlocal = 1", "tiers.local changed in a form that zygo cannot compare"),
        ] {
            assert!(changes(new).iter().any(|c| c == line), "{new}: {:?}", changes(new));
        }
        // The same unknown shape on both sides is no change.
        let same: Table = "runners = 1\ntiers = 2\nfallbacks = 3".parse().unwrap();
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
