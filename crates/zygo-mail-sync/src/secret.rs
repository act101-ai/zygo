//! The secret pass on one message before it leaves the machine (S§8.6, S-G4): moved to `zygo_redact::secret_pass`
//! (D48), where the plugin host serves it as `secrets.check`.
pub use zygo_redact::secret_pass::*;
