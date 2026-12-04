//! Pins (auth providers design A§5.3, A-D22): each place that names a model for a role takes `<model>` or
//! `<model>@<provider>`; a pin makes the pinned route the only candidate.

/// A model name and its pinned provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelRef {
    /// The part before the last `@`, or the whole value when it has no `@`.
    pub model: String,
    /// The part after the last `@`; `None` when the value has no `@` (no pin). May be empty: `config check` refuses
    /// an empty part.
    pub provider: Option<String>,
}

/// Splits `s` at the last `@`. No `@` = no pin. The parts are not checked here.
pub fn parse(s: &str) -> ModelRef {
    match s.rsplit_once('@') {
        Some((model, provider)) => ModelRef { model: model.to_string(), provider: Some(provider.to_string()) },
        None => ModelRef { model: s.to_string(), provider: None },
    }
}

/// The message for an empty model part.
pub const EMPTY_MODEL: &str = "the model part of the pin must not be empty";
/// The message for an empty provider part.
pub const EMPTY_PROVIDER: &str = "the provider part of the pin must not be empty";
