use std::env;
use std::fs;
use std::path::Path;

const FILTER_FILES: &[&str] = &[
    "cargo-build",
    "js-install",
    "py-install",
    "tsc",
    "eslint",
    "biome",
    "ruff",
    "mypy",
    "golangci-lint",
    "docker-build",
    "terraform-plan",
    "gh-checks",
];

fn main() {
    println!("cargo:rerun-if-changed=filters");
    let mut combined = String::from("schema_version = 1\n\n");
    for name in FILTER_FILES {
        let rel = format!("filters/{name}.toml");
        println!("cargo:rerun-if-changed={rel}");
        let raw = fs::read_to_string(&rel).unwrap_or_else(|e| panic!("failed to read {rel}: {e}"));
        for line in raw.lines() {
            if line.trim() == "schema_version = 1" {
                continue;
            }
            combined.push_str(line);
            combined.push('\n');
        }
        combined.push('\n');
    }
    let out_dir = env::var_os("OUT_DIR").expect("OUT_DIR not set");
    fs::write(Path::new(&out_dir).join("builtin_filters.toml"), combined).expect("failed to write builtin_filters.toml");
}
