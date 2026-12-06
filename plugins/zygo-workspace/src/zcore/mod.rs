//! The parts of `zygo-core` that the moved workspace code uses, ported for the component build (PH-23): the core
//! crate does not build for `wasm32-wasip2` (its file locks and folders), and a plugin does not link the binary's
//! crates (PH-C8). Each file is the core file of the same name; the changes are the file locks and the paths of a
//! component (`crate::zcore::sys`).

pub mod client;
pub mod file_lock;
pub mod hook;
pub mod ids;
pub mod paths;
pub mod session_dir;
pub mod text;

pub use client::{Agent, ClientSpec, Dialect};
pub use text::esc;
