//! Mail sync between machines over a side branch of the repository's remote (mail sync design S§1), moved from the
//! crate `zygo-mail-sync` into the plugin (plugin host design PH§6.1 row `zygo-mail`, PH-22). It runs git through the
//! host import `git-ext` (D46) and every other OS call through [`sys`].
pub mod address;
pub mod branch;
pub mod cli;
pub mod core;
pub mod env;
pub mod git;
pub mod identity;
pub mod import;
pub mod ops;
pub mod outbox;
pub mod prune;
pub mod public;
pub mod registry;
pub mod secret;
pub mod spawn;
pub mod state;
#[allow(clippy::module_inception)]
pub mod sync;
pub mod sys;
pub mod ulid;
