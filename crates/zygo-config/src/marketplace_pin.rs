//! The pin of the built-in marketplace `zygo` (MK§6.5, D17): the parse of the pin file (`pin_parse`, shared with
//! `build.rs`) and the pin compiled into this build.

pub use crate::pin_parse::*;

/// The pin compiled into this build; `None` for a build with no pin file.
pub fn builtin() -> Option<&'static Pin> {
    static PIN: std::sync::OnceLock<Option<Pin>> = std::sync::OnceLock::new();
    PIN.get_or_init(|| {
        let text = include_str!(concat!(env!("OUT_DIR"), "/marketplace-pin.toml"));
        (!text.trim().is_empty()).then(|| parse(text, env!("CARGO_PKG_VERSION")).expect("build.rs checked the pin file"))
    })
    .as_ref()
}
