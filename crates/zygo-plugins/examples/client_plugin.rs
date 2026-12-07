//! Writes the files of the client plugin `zygo` (MK§6.7) into a new folder: `client_plugin <dest>`.
//! `scripts/build-marketplace.sh` calls it to write `plugins/zygo/` of the marketplace tree. The folder must not
//! exist. A write that fails removes the folder again, so no half-written plugin stays.

use std::path::Path;
use std::process::ExitCode;

use anyhow::{bail, Context};

fn write(dest: &Path) -> anyhow::Result<()> {
    for (rel, bytes) in zygo_plugins::embedded::files() {
        let path = rel.split('/').fold(dest.to_path_buf(), |p, s| p.join(s));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
        }
        std::fs::write(&path, bytes).with_context(|| path.display().to_string())?;
    }
    Ok(())
}

fn run() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dest] = args.as_slice() else { bail!("usage: client_plugin <dest>") };
    let dest = Path::new(dest);
    if dest.exists() {
        bail!("{}: exists", dest.display());
    }
    write(dest).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(dest);
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("client_plugin: {e:#}");
            ExitCode::FAILURE
        }
    }
}
