//! The terminal that `zygo restore` opens for each tmux session (zygo-restore design §4.4, D3, D11).
//!
//! Tabs where a known form needs no running instance; otherwise one window for each attach command:
//! - `konsole`: tabs. The first call opens the window; each later call adds `--new-tab` to that instance.
//! - `gnome-terminal`: tabs. `--tab` adds a tab to the last window, or opens one when none exists.
//! - `kitty`: windows. A tab needs `kitty @ launch`, which needs remote control and a running instance.
//! - `wezterm`: windows. `wezterm cli spawn` needs a running mux; `wezterm start` always opens a window.
//! - `iterm2`: tabs, in one AppleScript call through `osascript`.
//! - `none`: no terminal; the caller prints the attach commands.

use zygo_plugins::check::esc;

/// A value of `[restore] terminal` and of `zygo restore --terminal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Terminal {
    Konsole,
    GnomeTerminal,
    Kitty,
    Wezterm,
    Iterm2,
    None,
}

impl Terminal {
    /// The terminal that `name` spells, one of `zygo_config::schema::TERMINALS`; any other text gives `None`.
    pub fn parse(name: &str) -> Option<Terminal> {
        Some(match name {
            "konsole" => Terminal::Konsole,
            "gnome-terminal" => Terminal::GnomeTerminal,
            "kitty" => Terminal::Kitty,
            "wezterm" => Terminal::Wezterm,
            "iterm2" => Terminal::Iterm2,
            "none" => Terminal::None,
            _ => return Option::None,
        })
    }
}

/// The terminal of a restore, highest layer first: the `--terminal` flag, then `layers` in the order given (the caller
/// passes repository, user, team). A value that is not a terminal is skipped for the next lower one and gives one line
/// in the second result. No valid value: no terminal (`None`), and the caller prints the attach commands.
pub fn resolve_terminal(flag: Option<&str>, layers: &[(&str, Option<&str>)]) -> (Option<Terminal>, Vec<String>) {
    let mut dropped = Vec::new();
    let flag = flag.map(|v| ("--terminal", v));
    let layers = layers.iter().filter_map(|(k, v)| v.map(|v| (*k, v)));
    for (key, v) in flag.into_iter().chain(layers) {
        match Terminal::parse(v) {
            Some(t) => return (Some(t), dropped),
            Option::None => {
                dropped.push(format!("zygo: {} ignored: bad value `{}`: use {}", esc(key), esc(v), zygo_config::schema::TERMINALS.join(", ")))
            }
        }
    }
    (Option::None, dropped)
}

/// One argument list for each process to start, in order. No attach command, or `Terminal::None`: no process.
pub fn open_commands(t: Terminal, attach: &[Vec<String>]) -> Vec<Vec<String>> {
    if attach.is_empty() {
        return Vec::new();
    }
    let with = |head: &[&str], a: &Vec<String>| -> Vec<String> { head.iter().map(|s| s.to_string()).chain(a.iter().cloned()).collect() };
    match t {
        Terminal::None => Vec::new(),
        Terminal::Konsole => attach
            .iter()
            .enumerate()
            .map(|(i, a)| if i == 0 { with(&["konsole", "-e"], a) } else { with(&["konsole", "--new-tab", "-e"], a) })
            .collect(),
        Terminal::GnomeTerminal => attach.iter().map(|a| with(&["gnome-terminal", "--tab", "--"], a)).collect(),
        Terminal::Kitty => attach.iter().map(|a| with(&["kitty"], a)).collect(),
        Terminal::Wezterm => attach.iter().map(|a| with(&["wezterm", "start", "--"], a)).collect(),
        Terminal::Iterm2 => vec![iterm2_script(attach)],
    }
}

/// The `osascript` call for iTerm2: the first command in a new window, each later one in a new tab of that window.
fn iterm2_script(attach: &[Vec<String>]) -> Vec<String> {
    let mut out: Vec<String> = vec!["osascript".into()];
    let mut line = |s: String| {
        out.push("-e".into());
        out.push(s);
    };
    line("tell application \"iTerm2\"".into());
    for (i, a) in attach.iter().enumerate() {
        let cmd = applescript_quote(&a.iter().map(|w| shell_word(w)).collect::<Vec<_>>().join(" "));
        line(if i == 0 {
            format!("set w to (create window with default profile command {cmd})")
        } else {
            format!("tell w to create tab with default profile command {cmd}")
        });
    }
    line("end tell".into());
    out
}

/// A shell word: bare when it holds only safe characters, else single-quoted.
fn shell_word(w: &str) -> String {
    if !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,".contains(c)) {
        w.to_string()
    } else {
        format!("'{}'", w.replace('\'', "'\\''"))
    }
}

/// An AppleScript string literal.
fn applescript_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn attach() -> Vec<Vec<String>> {
        vec![
            vec!["tmux".into(), "attach".into(), "-t".into(), "zygo-a".into()],
            vec!["tmux".into(), "-S".into(), "/run/x y.sock".into(), "attach".into(), "-t".into(), "zygo-b".into()],
        ]
    }

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn konsole_first_window_then_tab() {
        assert_eq!(
            open_commands(Terminal::Konsole, &attach()),
            vec![
                v(&["konsole", "-e", "tmux", "attach", "-t", "zygo-a"]),
                v(&["konsole", "--new-tab", "-e", "tmux", "-S", "/run/x y.sock", "attach", "-t", "zygo-b"]),
            ]
        );
    }

    #[test]
    fn gnome_terminal_one_tab_each() {
        assert_eq!(
            open_commands(Terminal::GnomeTerminal, &attach()),
            vec![
                v(&["gnome-terminal", "--tab", "--", "tmux", "attach", "-t", "zygo-a"]),
                v(&["gnome-terminal", "--tab", "--", "tmux", "-S", "/run/x y.sock", "attach", "-t", "zygo-b"]),
            ]
        );
    }

    #[test]
    fn kitty_one_window_each() {
        assert_eq!(
            open_commands(Terminal::Kitty, &attach()),
            vec![v(&["kitty", "tmux", "attach", "-t", "zygo-a"]), v(&["kitty", "tmux", "-S", "/run/x y.sock", "attach", "-t", "zygo-b"]),]
        );
    }

    #[test]
    fn wezterm_one_window_each() {
        assert_eq!(
            open_commands(Terminal::Wezterm, &attach()),
            vec![
                v(&["wezterm", "start", "--", "tmux", "attach", "-t", "zygo-a"]),
                v(&["wezterm", "start", "--", "tmux", "-S", "/run/x y.sock", "attach", "-t", "zygo-b"]),
            ]
        );
    }

    #[test]
    fn iterm2_one_osascript_with_tabs() {
        assert_eq!(
            open_commands(Terminal::Iterm2, &attach()),
            vec![v(&[
                "osascript",
                "-e",
                "tell application \"iTerm2\"",
                "-e",
                "set w to (create window with default profile command \"tmux attach -t zygo-a\")",
                "-e",
                "tell w to create tab with default profile command \"tmux -S '/run/x y.sock' attach -t zygo-b\"",
                "-e",
                "end tell",
            ])]
        );
    }

    #[test]
    fn iterm2_escapes_applescript_quotes() {
        let a = vec![v(&["sh", "-c", "echo \"a\\b\""])];
        let out = open_commands(Terminal::Iterm2, &a);
        assert!(out[0][4].contains(r#"command "sh -c 'echo \"a\\b\"'")"#), "{:?}", out[0][4]);
    }

    #[test]
    fn none_and_empty_give_no_command() {
        assert!(open_commands(Terminal::None, &attach()).is_empty());
        for t in [Terminal::Konsole, Terminal::GnomeTerminal, Terminal::Kitty, Terminal::Wezterm, Terminal::Iterm2] {
            assert!(open_commands(t, &[]).is_empty(), "{t:?}");
        }
    }

    #[test]
    fn parse_matches_the_config_values() {
        for name in zygo_config::schema::TERMINALS {
            assert!(Terminal::parse(name).is_some(), "{name}");
        }
        assert_eq!(Terminal::parse("xterm"), None);
        assert_eq!(Terminal::parse("Konsole"), None);
    }

    #[test]
    fn flag_over_repository_over_user_over_team() {
        let layers = [("repository", Some("kitty")), ("user", Some("wezterm")), ("team", Some("konsole"))];
        assert_eq!(resolve_terminal(Some("iterm2"), &layers), (Some(Terminal::Iterm2), vec![]));
        assert_eq!(resolve_terminal(None, &layers), (Some(Terminal::Kitty), vec![]));
        assert_eq!(resolve_terminal(None, &layers[1..]), (Some(Terminal::Wezterm), vec![]));
        assert_eq!(resolve_terminal(None, &layers[2..]), (Some(Terminal::Konsole), vec![]));
        assert_eq!(resolve_terminal(None, &[("user", None)]), (None, vec![]));
        assert_eq!(resolve_terminal(None, &[]), (None, vec![]));
    }

    #[test]
    fn bad_layer_skipped_with_one_warning() {
        let layers = [("repository", Some("xterm")), ("user", Some("kitty"))];
        let (t, w) = resolve_terminal(None, &layers);
        assert_eq!(t, Some(Terminal::Kitty));
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("repository") && w[0].contains("xterm"), "{w:?}");
    }

    #[test]
    fn bad_flag_skipped_to_layers_with_one_warning() {
        let (t, w) = resolve_terminal(Some("xterm"), &[("user", Some("wezterm"))]);
        assert_eq!(t, Some(Terminal::Wezterm));
        assert_eq!(w.len(), 1);
        assert!(w[0].contains("--terminal"), "{w:?}");
    }

    #[test]
    fn every_layer_bad_gives_no_terminal_and_one_warning_each() {
        let (t, w) = resolve_terminal(Some("a"), &[("repository", Some("b")), ("user", Some("c\u{1b}[31m"))]);
        assert_eq!(t, None);
        assert_eq!(w.len(), 3);
        assert!(w.iter().all(|l| !l.contains('\u{1b}')), "{w:?}");
    }
}
