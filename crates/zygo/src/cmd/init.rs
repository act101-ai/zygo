//! `zygo init [--non-interactive] [--yes]`: first-run environment detection and starter config generator.

use std::fmt::Write as _;
use std::io::BufRead;
use std::time::Duration;

use zygo_core::esc;
use zygo_core::paths::Paths;
use zygo_core::Agent;
use zygo_hooks::statusline::render::{icon_set, IconSet};

use super::doctor::{probe_version, Probe};

#[derive(clap::Args, Clone, Debug, Default)]
pub struct InitArgs {
    /// Do not prompt for input; only write config if it does not exist or --yes is given
    #[arg(long)]
    pub non_interactive: bool,
    /// Write starter config without prompting (never overwrites an existing file unless confirmed)
    #[arg(long, short = 'y')]
    pub yes: bool,
}

fn starter_config(icons: IconSet) -> String {
    let icons_str = match icons {
        IconSet::Nerd => "nerd",
        IconSet::Plain => "plain",
    };
    format!(
        r#"# zygo configuration — see `zygo help` and `zygo config show`
# Store API keys in your OS keychain with:
#   zygo auth <provider> add
# Or set environment variables (e.g. ANTHROPIC_API_KEY, OPENAI_API_KEY).

[user]
# default_profile = "work"

[statusline]
icons = "{icons_str}"

[features]
results = true
work_units = true

[workspace]
default_loadout = "solo"
"#
    )
}

pub fn run(args: &InitArgs) -> i32 {
    let paths = Paths::from_env();
    let search_path = std::env::var_os("PATH");
    let mut out = String::new();
    let _ = writeln!(out, "zygo init — environment check");

    let mut found_agents: Vec<&'static zygo_core::ClientSpec> = Vec::new();
    for agent in Agent::ALL {
        let spec = agent.spec();
        if !super::client::listed(spec) {
            continue;
        }
        let probe = probe_version(spec.program, search_path.as_deref(), Duration::from_secs(2));
        match probe {
            Probe::Output(v) => {
                found_agents.push(spec);
                let _ = writeln!(out, "  agent {:<12} found ({})", spec.id, esc(&v));
            }
            Probe::NotFound => {
                let _ = writeln!(out, "  agent {:<12} not found", spec.id);
            }
            Probe::Failed => {
                let _ = writeln!(out, "  agent {:<12} present (version probe failed)", spec.id);
            }
        }
    }

    match super::find_tmux() {
        Some(p) => {
            let _ = writeln!(out, "  tmux:              found ({})", esc(&p.display().to_string()));
        }
        None => {
            let _ = writeln!(out, "  tmux:              not found (needed for `zygo up` workspaces)");
        }
    }

    let icons = icon_set(&|k| std::env::var_os(k));
    let _ = writeln!(
        out,
        "  icons:             {}",
        match icons {
            IconSet::Nerd => "nerd (Nerd Font detected)",
            IconSet::Plain => "plain (set ZYGO_NERD_FONT=1 to enable Nerd Font icons)",
        }
    );

    let has_anthropic = std::env::var_os("ANTHROPIC_API_KEY").is_some_and(|v| !v.is_empty());
    let has_openai = std::env::var_os("OPENAI_API_KEY").is_some_and(|v| !v.is_empty());
    let _ = writeln!(
        out,
        "  credentials:       ANTHROPIC_API_KEY={}, OPENAI_API_KEY={}",
        if has_anthropic { "set" } else { "unset" },
        if has_openai { "set" } else { "unset" }
    );

    let cfg_path = &paths.config_file;
    if cfg_path.exists() {
        let _ = writeln!(out, "\nconfig file already exists: {}", esc(&cfg_path.display().to_string()));
        let _ = writeln!(out, "Run `zygo config check` or `zygo doctor` to verify your setup.");
        super::print_out(&out);
        return 0;
    }

    let interactive = !args.non_interactive && !args.yes && std::io::IsTerminal::is_terminal(&std::io::stdin());
    let should_write = if args.yes || args.non_interactive {
        true
    } else if interactive {
        super::print_out(&out);
        out.clear();
        super::print_out(&format!("\nWrite starter config to {}? [Y/n] ", esc(&cfg_path.display().to_string())));
        let mut line = String::new();
        match std::io::stdin().lock().read_line(&mut line) {
            Ok(_) => {
                let ans = line.trim().to_ascii_lowercase();
                ans.is_empty() || ans == "y" || ans == "yes"
            }
            Err(_) => false,
        }
    } else {
        true
    };

    if should_write {
        if let Some(parent) = cfg_path.parent()
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            super::print_err(&format!("zygo init: cannot create {}: {}\n", esc(&parent.display().to_string()), esc(&e.to_string())));
            return 1;
        }
        if let Err(e) = std::fs::write(cfg_path, starter_config(icons)) {
            super::print_err(&format!("zygo init: cannot write {}: {}\n", esc(&cfg_path.display().to_string()), esc(&e.to_string())));
            return 1;
        }
        let _ = writeln!(out, "\nwrote starter config: {}", esc(&cfg_path.display().to_string()));
    } else {
        let _ = writeln!(out, "\nskipped writing config file.");
    }

    let _ = writeln!(out, "\nNext steps:");
    let _ = writeln!(out, "  1. Run `zygo doctor` to verify agents, credentials, and plugins");
    if let Some(first) = found_agents.first() {
        let _ = writeln!(out, "  2. Launch {} with `zygo {}`", first.name, first.verb);
    } else {
        let verbs: Vec<String> =
            Agent::ALL.iter().map(|a| a.spec()).filter(|s| super::client::listed(s)).map(|s| format!("`zygo {}`", s.verb)).collect();
        let _ = writeln!(out, "  2. Install a supported coding agent, then launch with {}", verbs.join(" or "));
    }
    let _ = writeln!(out, "  3. Enable shell completions with `zygo completions <bash|zsh|fish|powershell>`");
    super::print_out(&out);
    0
}
