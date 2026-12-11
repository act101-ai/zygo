//! `zygo completions <shell>`: generate shell completion scripts for bash, zsh, fish, or powershell.

use clap::ValueEnum;
use clap_complete::{generate, Shell};

#[derive(clap::Args, Clone, Debug)]
pub struct CompletionsArgs {
    /// Target shell
    #[arg(value_enum)]
    pub shell: ShellArg,
}

#[derive(ValueEnum, Clone, Copy, Debug)]
pub enum ShellArg {
    Bash,
    Zsh,
    Fish,
    Powershell,
}

impl From<ShellArg> for Shell {
    fn from(s: ShellArg) -> Self {
        match s {
            ShellArg::Bash => Shell::Bash,
            ShellArg::Zsh => Shell::Zsh,
            ShellArg::Fish => Shell::Fish,
            ShellArg::Powershell => Shell::PowerShell,
        }
    }
}

pub fn run(args: &CompletionsArgs) -> i32 {
    let mut cmd = super::cli_command();
    let name = cmd.get_name().to_string();
    let mut buf = Vec::new();
    generate(Shell::from(args.shell), &mut cmd, name, &mut buf);
    match String::from_utf8(buf) {
        Ok(text) => {
            super::print_out(&text);
            0
        }
        Err(e) => {
            super::print_err(&format!("zygo completions: {e}\n"));
            1
        }
    }
}
