//! `mux::open`, the one construction site of the multiplexer (FM§6.11.5, FM-D14), and its doc-tests.

use std::path::{Path, PathBuf};
use zygo_workspace::mux::{self, Mux};

#[test] // `open` gives the tmux type with the program, the socket and no start wrapper
fn mux_open_keeps_the_program_and_the_socket() {
    let m: Mux = mux::open(PathBuf::from("/x/tmux"), Some(PathBuf::from("/x/s")));
    assert_eq!(format!("{m:?}"), r#"Tmux { program: "/x/tmux", socket: Some("/x/s"), start_wrapper: [], keep_detached: false }"#);
    assert_eq!(mux::open(PathBuf::from("/x/tmux"), None).socket(), None);
}

/// The twin and the two refused blocks on `open` (stable rustdoc does not check the error code, P16).
const TWIN: [&str; 4] =
    ["use std::path::PathBuf;", "use zygo_workspace::mux::{self, Mux};", "", "let _m: Mux = mux::open(PathBuf::from(\"tmux\"), None);"];
const REFUSED: [(&str, &str); 2] = [
    ("compile_fail,E0624", "let _m: Mux = Mux::new(PathBuf::from(\"tmux\"), None);"),
    ("compile_fail,E0603", "let _m: zygo_workspace::mux::tmux::Tmux = mux::open(PathBuf::from(\"tmux\"), None);"),
];

#[test] // the doc-tests on `open`: one twin that compiles, then two blocks that differ from it in the last line only
fn mux_open_doc_blocks_are_one_line_twins() {
    let src = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mux/mod.rs")).unwrap();
    let end = src.find("\npub fn open(").expect("pub fn open");
    let start = src[..end].rfind("\n\n").expect("the doc comment of open") + 2;
    let mut blocks: Vec<(String, Vec<String>)> = Vec::new();
    let mut open: Option<(String, Vec<String>)> = None;
    for line in src[start..end].lines() {
        let text = line.strip_prefix("///").expect("a doc line").strip_prefix(' ').unwrap_or("");
        match (open.take(), text.strip_prefix("```")) {
            (None, Some(info)) => open = Some((info.to_string(), Vec::new())),
            (Some(b), Some(_)) => blocks.push(b),
            (Some((info, mut body)), None) => {
                body.push(text.to_string());
                open = Some((info, body));
            }
            (None, None) => {}
        }
    }
    let twin: Vec<String> = TWIN.iter().map(|s| s.to_string()).collect();
    let mut want = vec![(String::new(), twin.clone())];
    for (info, last) in REFUSED {
        let mut body = twin.clone();
        body[3] = last.to_string();
        want.push((info.to_string(), body));
    }
    assert_eq!(blocks, want);
}
