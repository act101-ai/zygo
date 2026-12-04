//! `zygo hook statusline` (§17, H§6, H§7): the status line HUD for the user, never sent to the model.
//!
//! `data` collects what one render shows (bounded stdin, cache v2, lease, workers, deadline); `render` is the pure
//! render (H§6); `width` holds the width sources. `phase` reads the workspace phase of a member session (H§7.6). `mail` counts the unread mail of a member session (M§9a). The
//! hook entry is in the `zygo` crate (`cmd/hook.rs`): it reads the real environment and calls `data::collect`, then
//! `render::render`. `plugins` is the HUD segment seam of the plugin host (PH§6.3). `preview` renders fixed sample data for the preview of `zygo doctor` (SL§6.5).

pub mod data;
pub mod mail;
pub mod phase;
pub mod plugins;
pub mod preview;
pub mod render;
pub mod width;

use std::path::Path;
use std::time::Duration;

use zygo_core::overrides::Overrides;
use zygo_core::session_view::SessionView;
use zygo_core::statusline::Settings;
use zygo_usage::{Filter, Store};

pub use plugins::{plugin_segments, PluginSegment, StatusPayload};

/// The whole run of the hook (H-C2, §17).
pub const BOUND: Duration = Duration::from_secs(3);

/// The status line settings of the hook (status line design SL§6.5): each key from `overrides.json`, then from
/// `view.json`, then the default. Each layer is read by `Settings::read`; a value that is not an object, or a key with
/// a bad value, is ignored alone and its fault is dropped (SL-D6 rule 4: the hook is silent). Pure: it loads no config
/// (SL-C4) and reads no file.
pub fn settings(overrides: &Overrides, view: Option<&SessionView>) -> Settings {
    let layer = |v: Option<&serde_json::Value>| v.map(|v| Settings::read(v).0).unwrap_or_default();
    let (top, below) = (layer(overrides.statusline.as_ref()), layer(view.and_then(|v| v.statusline.as_ref())));
    top.over(&below)
}

/// `999`, `412k` (floor), `1m`, `1.2m`, `1b`, `1.2b` (tenths, floor; H§6.6).
pub fn short(n: u64) -> String {
    let (unit, suffix) = match n {
        0..1000 => return n.to_string(),
        1000..1_000_000 => return format!("{}k", n / 1000),
        1_000_000..1_000_000_000 => (1_000_000, 'm'),
        _ => (1_000_000_000, 'b'),
    };
    if n.is_multiple_of(unit) {
        format!("{}{suffix}", n / unit)
    } else {
        format!("{}.{}{suffix}", n / unit, n % unit / (unit / 10))
    }
}

pub fn pct(share: Option<f64>) -> String {
    share.map_or_else(|| "-".into(), |s| format!("{}%", (s * 100.0).round()))
}

/// The session's trimmed bytes from the usage store opened read-only; `None` when it is missing, busy or unreadable.
pub fn trimmed(usage_db: &Path, session: &str) -> Option<u64> {
    let store = Store::open_read_only(usage_db).ok()?;
    store.summary(&Filter { session: Some(session.to_string()), since: None }).ok().map(|s| s.bytes_trimmed)
}

#[cfg(test)]
mod tests {
    use zygo_usage::{Store, TrimRow};

    use super::*;

    #[test]
    fn short_forms() {
        for (n, want) in [
            (0, "0"),
            (999, "999"),
            (1000, "1k"),
            (999_999, "999k"),
            (412_345, "412k"),
            (600_000, "600k"),
            (1_000_000, "1m"),
            (1_250_000, "1.2m"),
            (1_500_000, "1.5m"),
            (10_000_000, "10m"),
            (999_999_999, "999.9m"),
            (1_000_000_000, "1b"),
            (1_250_000_000, "1.2b"),
            (12_000_000_000, "12b"),
            (1_099_999_999, "1.0b"),
            (1_100_000_000, "1.1b"),
            (999_999_999_999, "999.9b"),
            (u64::MAX, "18446744073.7b"),
        ] {
            assert_eq!(short(n), want, "{n}");
        }
    }

    #[test]
    fn trimmed_from_the_usage_store() {
        let t = tempfile::tempdir().unwrap();
        let db = t.path().join("usage.db");
        {
            let st = Store::open(&db).unwrap();
            st.insert_trim(&TrimRow { session: "S1".into(), stored_bytes: 100_000, view_bytes: 7_840, ..Default::default() }).unwrap();
        }
        assert_eq!(trimmed(&db, "S1"), Some(92_160));
        assert_eq!(trimmed(&db, "other"), Some(0));
        let missing = t.path().join("sub/usage.db");
        assert_eq!(trimmed(&missing, "S1"), None);
        assert!(!t.path().join("sub").exists());
        let bad = t.path().join("bad.db");
        std::fs::write(&bad, "not a database").unwrap();
        assert_eq!(trimmed(&bad, "S1"), None);
    }
}
