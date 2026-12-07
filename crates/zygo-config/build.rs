//! Compiles in the pin file of the built-in marketplace (MK§6.5, D17): the file that `ZYGO_MARKETPLACE_PIN` names.
//! A bad file fails the build. With no file the build passes, unless `ZYGO_REQUIRE_PIN=1`.

#[allow(dead_code)]
#[path = "src/pin_parse.rs"]
mod pin_parse;

use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-env-changed=ZYGO_MARKETPLACE_PIN");
    println!("cargo:rerun-if-env-changed=ZYGO_REQUIRE_PIN");
    println!("cargo:rerun-if-changed=data/marketplace.toml");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR")).join("marketplace-pin.toml");
    let text = match std::env::var_os("ZYGO_MARKETPLACE_PIN").filter(|v| !v.is_empty()) {
        Some(path) => {
            println!("cargo:rerun-if-changed={}", PathBuf::from(&path).display());
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| fail(&format!("{}: {e}", PathBuf::from(&path).display())));
            let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
            if let Err(e) = pin_parse::parse(&text, &version) {
                fail(&format!("{}: {e}", PathBuf::from(&path).display()));
            }
            text
        }
        None => {
            if std::env::var("ZYGO_REQUIRE_PIN").is_ok_and(|v| v == "1") {
                fail("ZYGO_REQUIRE_PIN=1 and ZYGO_MARKETPLACE_PIN names no file");
            }
            String::new()
        }
    };
    std::fs::write(&out, text).unwrap_or_else(|e| fail(&format!("{}: {e}", out.display())));
}

fn fail(msg: &str) -> ! {
    eprintln!("error: zygo-config build: {msg}");
    std::process::exit(1)
}
