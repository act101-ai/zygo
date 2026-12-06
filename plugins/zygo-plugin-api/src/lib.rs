//! The guest bindings of the host interface `zygo:host@1.0.0` (`crates/zygo-plugin-host/wit/deps/zygo-host-1.0.0/`,
//! the version of the plugins built before 1.1.0; plugin host design PH§6.4, D41).
//!
//! The imports of the interface are generated here, one time, for every plugin: `log`, `config`, `state`, `results`,
//! `session`, `clock`, `process`, `exec` and `git`. A plugin uses only the imports it needs; the component keeps only
//! the imports its code calls, so a plugin that does not call `exec` or `git` does not import them and needs no right.
//!
//! A plugin exports only the extension points it contributes (the check of PH§6.7 refuses any other export), so each
//! plugin generates its own exports with [`wit_bindgen::generate!`] and a world of its own:
//!
//! ```ignore
//! zygo_plugin_api::wit_bindgen::generate!({
//!     path: "../../crates/zygo-plugin-host/wit/deps/zygo-host-1.0.0",
//!     inline: "package zygo:example; world example { export zygo:host/tool@1.0.0; }",
//!     world: "zygo:example/example",
//!     runtime_path: "zygo_plugin_api::wit_bindgen::rt",
//! });
//! ```

pub use wit_bindgen;

wit_bindgen::generate!({
    path: "../../crates/zygo-plugin-host/wit/deps/zygo-host-1.0.0",
    inline: "
        package zygo:api;

        world imports {
            import zygo:host/log@1.0.0;
            import zygo:host/config@1.0.0;
            import zygo:host/state@1.0.0;
            import zygo:host/results@1.0.0;
            import zygo:host/session@1.0.0;
            import zygo:host/clock@1.0.0;
            import zygo:host/exec@1.0.0;
            import zygo:host/git@1.0.0;
        }
    ",
    world: "zygo:api/imports",
    generate_all,
});

pub use zygo::host::{clock, config, exec, git, log, process, results, session, state};
