//! The rights and file roots of a manifest (PH§6.6): the check of a component against its manifest (PH§6.7) and the
//! lines that the approval step shows (PH§6.11).

use crate::host::supported_major;
use crate::imports::{is_allowed_import, refusal};
use crate::inspect::Inspected;
use crate::manifest::{FsRoot, Manifest};
use crate::point::Point;

/// The interface and version of a `zygo:host` name: `zygo:host/<interface>@<version>`.
fn host_interface(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix("zygo:host/")?.split_once('@')
}

/// One error for each mismatch of a component and its manifest: an export that is not a declared extension point, a
/// declared extension point that is not exported, an import outside `zygo:host` and WASI, a WASI network import
/// (`wasi:sockets`, `wasi:http`), and `exec` or `git` imported with no declaration.
pub fn check(m: &Manifest, i: &Inspected) -> Vec<String> {
    let mut errors = Vec::new();
    for export in &i.exports {
        let point = host_interface(export)
            .filter(|(_, version)| supported_major(version))
            .and_then(|(interface, _)| Point::ALL.iter().find(|p| p.interface() == interface));
        match point {
            None => errors.push(format!("exports {export}, which is not an extension point of zygo:host")),
            Some(p) if m.contributes.names(*p).is_empty() => {
                errors.push(format!("exports {export} and the manifest declares no {} contributions", p.as_str()))
            }
            Some(_) => {}
        }
    }
    for p in Point::ALL {
        if m.contributes.names(*p).is_empty() {
            continue;
        }
        let exported =
            i.exports.iter().filter_map(|e| host_interface(e)).any(|(interface, version)| interface == p.interface() && supported_major(version));
        if !exported {
            errors.push(format!("declares {} contributions and does not export zygo:host/{}", p.as_str(), p.interface()));
        }
    }
    for import in &i.imports {
        if !is_allowed_import(import) {
            errors.push(format!("imports {import}, {}", refusal(import)));
            continue;
        }
        match host_interface(import).map(|(interface, _)| interface) {
            Some("exec" | "spawn") if m.exec.is_empty() => errors.push(format!("imports {import} and declares no programs (exec = [...])")),
            Some("git" | "git-ext") if !m.git => errors.push(format!("imports {import} and does not declare git = true")),
            Some("probe") if !m.probe => errors.push(format!("imports {import} and does not declare probe = true")),
            Some("sessions" | "approvals") if !m.fs.contains(&FsRoot::Workspace) => {
                errors.push(format!("imports {import} and does not declare fs = [\"workspace\"]"))
            }
            Some("work-units") if !m.work_units => errors.push(format!("imports {import} and does not declare work_units = true")),
            Some("core-config") if m.config.is_empty() => errors.push(format!("imports {import} and declares no config sections (config = [...])")),
            _ => {}
        }
    }
    if m.concurrent && m.contributes.names(Point::ProxyStage).is_empty() {
        errors.push("declares concurrent = true and no proxy-stage contribution".to_string());
    }
    errors.extend(m.refusals());
    errors
}

/// The lines of the approval step: one for each right and each file root other than `data` and `session`, in the
/// form `right exec tmux`, `right git (any folder)`, `right fs repo:read`; then the rights of 1.1.0 (D42 to D48):
/// `right exec <p> (full environment)`, `right exec zygo <verb>`, `right env <name>`, `right config <section>`,
/// `right probe`, `right work_units (...)` (D32), one line `ungated <point> <name> (...)` for each `ungated` entry (D56,
/// review R7), and one line `limit <point> <name> <ms> ms` for each `[limits]` entry (D43).
pub fn approval_lines(m: &Manifest) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut push = |line: String| {
        if !lines.contains(&line) {
            lines.push(line);
        }
    };
    for program in &m.exec {
        if m.inherit_env.contains(program) {
            push(format!("right exec {program} (full environment)"));
        } else {
            push(format!("right exec {program}"));
        }
    }
    if m.exec.iter().any(|p| p == "zygo") {
        for verb in &m.zygo_verbs {
            push(format!("right exec zygo {verb}"));
        }
    }
    if m.git {
        // D46: git runs in any absolute folder; git `-c core.sshCommand` can already run any program.
        push("right git (any folder)".to_string());
    }
    for root in m.fs.iter().filter(|r| !matches!(r, FsRoot::Data | FsRoot::Session)) {
        push(format!("right fs {}", root.as_str()));
    }
    for name in &m.env {
        push(format!("right env {name}"));
    }
    for section in &m.config {
        push(format!("right config {section}"));
    }
    if m.probe {
        push("right probe".to_string());
    }
    if m.work_units {
        // D32, PH-24: the session's work-unit rows, the work seam facts, and `read-tail` of any absolute path.
        // The host gives it to the first-party `zygo-work` only (review R4).
        push("right work_units (work unit rows of the session; reads any file by its absolute path; zygo:zygo-work only)".to_string());
    }
    // Review R7 (PH§6.11, D56): an ungated contribution stays on when the plugin's toggle is off.
    for key in &m.ungated {
        let (point, name) = key.split_once('.').unwrap_or((key.as_str(), ""));
        match &m.toggle {
            Some(t) => push(format!("ungated {point} {name} (on when the toggle {t} is off)")),
            None => push(format!("ungated {point} {name}")),
        }
    }
    for (key, ms) in &m.limits {
        let (point, name) = key.split_once('.').unwrap_or((key.as_str(), ""));
        push(format!("limit {point} {name} {ms} ms"));
    }
    lines
}
