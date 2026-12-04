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
            Some("exec") if m.exec.is_empty() => errors.push(format!("imports {import} and declares no programs (exec = [...])")),
            Some("git") if !m.git => errors.push(format!("imports {import} and does not declare git = true")),
            _ => {}
        }
    }
    errors
}

/// The lines of the approval step: one for each right and each file root other than `data` and `session`, in the
/// form `right exec tmux`, `right git`, `right fs repo:read`.
pub fn approval_lines(m: &Manifest) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut push = |line: String| {
        if !lines.contains(&line) {
            lines.push(line);
        }
    };
    for program in &m.exec {
        push(format!("right exec {program}"));
    }
    if m.git {
        push("right git".to_string());
    }
    for root in m.fs.iter().filter(|r| !matches!(r, FsRoot::Data | FsRoot::Session)) {
        push(format!("right fs {}", root.as_str()));
    }
    lines
}
