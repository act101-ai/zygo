//! The pin tool of the marketplace scripts.
//!
//! - `scripts/pin-builtin-marketplace.sh` (the act101 marketplace, until MK-2 removes it): `render <root> <ref>
//!   <commit> <plugin>...` prints the approved data file, `fixture <clone> <tree> <plugin>...` writes the trimmed,
//!   neutralized fixture tree.
//! - `scripts/vendor-act-lite.sh` (MK-1): `fixture <src> <dest>` writes the act-lite copy; `<src>` is a checkout of
//!   `act101-ai/act-lite` and `<dest>` becomes a marketplace tree with the plugin `act-lite` in `plugin/`.
//! - The zygo marketplace pin (MK§6.5): `render <tree> <ref> <commit>` prints the pin file text of the tree: `ref`,
//!   `commit`, and one `[[approval]]` block of marketplace `zygo` for each `default_on` plugin of
//!   `crates/zygo-config/data/marketplace.toml` that has code.

use std::path::Path;
use std::process::ExitCode;

use anyhow::{anyhow, bail, Context};
use zygo_plugins::builtin::{render_approved, write_fixture};

/// The plugin that `fixture <src> <dest>` copies.
const ACT_LITE: &str = "act-lite";
/// The marketplace name of the pin file (D15).
const MARKETPLACE: &str = "zygo";

fn names(plugins: &[&str]) -> Vec<String> {
    plugins.iter().map(|s| s.to_string()).collect()
}

/// The `default_on` names of the built-in marketplace data file of the zygo repository.
fn default_on() -> anyhow::Result<Vec<String>> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../zygo-config/data/marketplace.toml");
    let text = std::fs::read_to_string(&file).with_context(|| file.display().to_string())?;
    let v: toml::Value = toml::from_str(&text).with_context(|| format!("{}: not TOML", file.display()))?;
    let list = v
        .get("marketplace")
        .and_then(toml::Value::as_array)
        .and_then(|m| m.first())
        .and_then(|m| m.get("default_on"))
        .and_then(toml::Value::as_array)
        .ok_or_else(|| anyhow!("{}: no default_on", file.display()))?;
    let out: Vec<String> = list.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
    if out.len() != list.len() || out.is_empty() {
        bail!("{}: default_on is not a list of names", file.display());
    }
    Ok(out)
}

/// The pin file text of the marketplace tree at `tree`.
fn render_pin(tree: &Path, git_ref: &str, commit: &str) -> anyhow::Result<String> {
    let text = render_approved(tree, git_ref, commit, &default_on()?)?;
    let (_, rest) = text.split_once('\n').ok_or_else(|| anyhow!("no header in the approved text"))?;
    let rest = rest.replace("marketplace = \"act101\"\n", &format!("marketplace = \"{MARKETPLACE}\"\n"));
    Ok(format!("# Written by scripts/build-marketplace.sh. Do not edit.\n{rest}"))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let run = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["render", tree, r, c] => render_pin(Path::new(tree), r, c).map(|t| print!("{t}")),
        ["render", root, r, c, plugins @ ..] => render_approved(Path::new(root), r, c, &names(plugins)).map(|t| print!("{t}")),
        ["fixture", src, dest] => write_fixture(Path::new(src), Path::new(dest), &names(&[ACT_LITE])),
        ["fixture", clone, tree, plugins @ ..] => write_fixture(Path::new(clone), Path::new(tree), &names(plugins)),
        _ => {
            eprintln!(
                "usage: pin_digests render <tree> <ref> <commit>\n       pin_digests fixture <src> <dest>\n       pin_digests (render <root> <ref> <commit> | fixture <clone> <tree>) <plugin>..."
            );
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
