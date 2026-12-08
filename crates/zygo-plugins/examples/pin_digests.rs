//! The pin tool of the marketplace scripts.
//!
//! - The zygo marketplace pin (MK§6.5): `render <tree> <ref> <commit>` prints the pin file text of the tree: `ref`,
//!   `commit`, and one `[[approval]]` block of marketplace `zygo` for each name of `zygo_config::marketplace_pin::pinned_names()`
//!   (the `default_on` plugins of `crates/zygo-config/data/marketplace.toml`, less `NO_CODE` and `EXTERNAL`).

use std::path::Path;
use std::process::ExitCode;

use anyhow::anyhow;
use zygo_plugins::builtin::{render_approved};

/// The marketplace name of the pin file (D15).
const MARKETPLACE: &str = "zygo";

/// The pin file text of the marketplace tree at `tree`.
fn render_pin(tree: &Path, git_ref: &str, commit: &str) -> anyhow::Result<String> {
    // The pin file holds a digest for each name of `pinned_names()`: not for `NO_CODE` (the client plugin `zygo`) and not
    // for `EXTERNAL` (act-lite, which the marketplace tree does not hold).
    let text = render_approved(tree, git_ref, commit, &zygo_config::marketplace_pin::pinned_names())?;
    let (_, rest) = text.split_once('\n').ok_or_else(|| anyhow!("no header in the approved text"))?;
    let rest = rest.replace("marketplace = \"act101\"\n", &format!("marketplace = \"{MARKETPLACE}\"\n"));
    Ok(format!("# Written by scripts/publish-marketplace.sh. Do not edit.\n{rest}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["render", tree, r, c] => render_pin(Path::new(tree), r, c).map(|t| print!("{t}")),
        _ => {
            eprintln!("usage: pin_digests render <tree> <ref> <commit>");
            return ExitCode::from(2);
        }
    };
    match run {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}
