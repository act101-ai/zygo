//! `program_value` accepts exactly what `zygo_core::statusline::check_program` accepts (the plugin holds a copy of the
//! core rule, as it cannot depend on `zygo-core`).

use zygo_work::plan_report::program_value;

#[test]
fn program_value_takes_a_name_or_a_docs_path_with_dot_parts_dropped() {
    for ok in ["foo", "docs/sdlc/foo", "docs/sdlc/foo/graph.md", "./foo", "./docs/sdlc/foo", "foo/", "docs/sdlc/foo/", "graph.md"] {
        assert!(program_value(ok), "{ok:?}");
    }
    for bad in ["docs/foo", "/abs", "..", "", "./graph.md", "docs/../foo", ".hidden", "a/b", "docs/sdlc/foo/other", "/docs/sdlc/foo"] {
        assert!(!program_value(bad), "{bad:?}");
    }
}
