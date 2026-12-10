//! The filters of the plugin `zygo-shaping` (`plugins/zygo-shaping/`; plugin host design PH§6.1, PH-20), built from
//! their source for the build machine with the core types `Runner`, `Shaper` and `Step` in the place of the plugin's
//! own: the same code as the component that a session loads, with no plugin host. A test binary uses it with
//! `mod common { pub mod shaping_plugin; }`.
//!
//! - [`filters`]: the filters as the pipeline gets them (`zygo_results::shape::Filter`), each of the plugin
//!   `zygo-shaping`.
//! - [`run`]: `shape::run_with` with them, as the trim hook runs the pipeline for a session with the default set.
#![allow(dead_code)]

pub use zygo_results::shape::command::Runner;
pub use zygo_results::shape::{Shaper, Step};

#[path = "../../../../plugins/zygo-shaping/src/dedup.rs"]
pub mod dedup;
#[path = "../../../../plugins/zygo-shaping/src/filters.rs"]
pub mod filters;
#[path = "../../../../plugins/zygo-shaping/src/note.rs"]
pub mod note;
#[path = "../../../../plugins/zygo-shaping/src/runner.rs"]
pub mod runner;

use zygo_results::shape::{self, Filter, Filtered, ShapeInput, Shaped, SHAPING_PLUGIN};

/// One filter of `zygo-shaping`, called in this process.
pub struct Native {
    pub name: &'static str,
    /// The calls of `shape`.
    pub calls: usize,
}

impl Filter for Native {
    fn name(&self) -> &str {
        self.name
    }

    fn plugin(&self) -> &str {
        SHAPING_PLUGIN
    }

    fn matches(&mut self, command: &str) -> bool {
        filters::matches(self.name, command)
    }

    fn shape(&mut self, _command: &str, output: &str) -> Option<String> {
        self.calls += 1;
        filters::shape(self.name, output)
    }
}

/// The filters of `zygo-shaping`, in the order of its manifest.
pub fn filters() -> Vec<Native> {
    filters::FILTERS.iter().map(|&(name, _)| Native { name, calls: 0 }).collect()
}

/// The pipeline with the filters of `zygo-shaping` on the output of `command`.
pub fn run_with(raw: &str, input: &ShapeInput, command: &str) -> (Shaped, Filtered) {
    let mut f = filters();
    let mut dyns: Vec<&mut dyn Filter> = f.iter_mut().map(|f| f as &mut dyn Filter).collect();
    shape::run_with(raw, input, command, &mut dyns)
}

/// [`run_with`] with no command text: the result of steps 1-4 (O§7.3), as `shape::run` gave it with the core filters.
pub fn run(raw: &str, input: &ShapeInput) -> Shaped {
    run_with(raw, input, "").0
}
