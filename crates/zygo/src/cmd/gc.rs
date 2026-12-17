//! `zygo gc [--dry-run] [--json]`: reclaim stale `.cwasm` plugin caches, orphaned session/call caches, and compact `usage.db`.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use zygo_core::paths::Paths;
use zygo_plugin_host::cache::Cache;
use zygo_plugin_host::session::cache_dir as cwasm_cache_dir;
use zygo_plugins::store;

#[derive(clap::Args, Clone, Debug, Default)]
pub struct GcArgs {
    /// Report what would be reclaimed without deleting or vacuuming
    #[arg(long)]
    pub dry_run: bool,
    /// Output as JSON
    #[arg(long)]
    pub json: bool,
}

fn dir_size(path: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(path) else { return 0 };
    let mut total = 0u64;
    for entry in rd.flatten() {
        let p = entry.path();
        if let Ok(meta) = std::fs::symlink_metadata(&p) {
            if meta.is_dir() {
                total = total.saturating_add(dir_size(&p));
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn format_bytes(b: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    if b >= MIB {
        format!("{:.2} MiB", b as f64 / MIB as f64)
    } else if b >= KIB {
        format!("{:.1} KiB", b as f64 / KIB as f64)
    } else {
        format!("{b} B")
    }
}

pub fn run(args: &GcArgs) -> i32 {
    let paths = Paths::from_env();
    let keep: HashSet<String> = store::state(&paths.plugin_store).plugins.into_iter().filter_map(|p| p.entry.digest).collect();
    let cwasm_dir = cwasm_cache_dir(&paths);

    // 1. Stale .cwasm files
    let (cwasm_count, cwasm_bytes) = if args.dry_run {
        let mut count = 0usize;
        let mut bytes = 0u64;
        if let Ok(rd) = std::fs::read_dir(&cwasm_dir) {
            for e in rd.flatten() {
                let p = e.path();
                let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else { continue };
                let Some(ext) = p.extension().and_then(|s| s.to_str()) else { continue };
                if ext != "cwasm" && ext != "meta" {
                    continue;
                }
                let digest = stem.split_once('-').map_or(stem, |(d, _)| d);
                if !keep.contains(digest) {
                    count += 1;
                    bytes = bytes.saturating_add(e.metadata().map_or(0, |m| m.len()));
                }
            }
        }
        (count, bytes)
    } else {
        Cache::new(&cwasm_dir).prune(&keep)
    };

    // 2. Stale plugin-calls scratch directories (> 1h old)
    let calls_dir = paths.cache_dir.join("plugin-calls");
    let mut calls_count = 0usize;
    let mut calls_bytes = 0u64;
    let cutoff = SystemTime::now().checked_sub(Duration::from_secs(3600)).unwrap_or(SystemTime::UNIX_EPOCH);
    if let Ok(rd) = std::fs::read_dir(&calls_dir) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let modified = e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::now());
            if modified < cutoff {
                let sz = dir_size(&p);
                if args.dry_run || std::fs::remove_dir_all(&p).is_ok() {
                    calls_count += 1;
                    calls_bytes = calls_bytes.saturating_add(sz);
                }
            }
        }
    }

    // 3. Sweep expired results (unless dry-run)
    let results_before = dir_size(&paths.cache_dir.join("results"));
    if !args.dry_run {
        zygo_results::sweep(&paths.cache_dir, &paths.workspace_cache_dir(), SystemTime::now());
    }
    let results_reclaimed = if args.dry_run { 0 } else { results_before.saturating_sub(dir_size(&paths.cache_dir.join("results"))) };

    // 4. Compact usage.db via VACUUM
    let db_before = std::fs::metadata(&paths.usage_db).map_or(0, |m| m.len());
    let mut db_vacuumed = false;
    let mut db_after = db_before;
    if !args.dry_run && paths.usage_db.is_file() {
        if zygo_usage::Store::vacuum(&paths.usage_db).is_ok() {
            db_vacuumed = true;
            db_after = std::fs::metadata(&paths.usage_db).map_or(db_before, |m| m.len());
        }
    }
    let db_reclaimed = db_before.saturating_sub(db_after);

    // 5. Prune stale learn/*.jsonl and sessions/*/learn-state/ (> 24h old on non-live sessions)
    let learn_stats = super::learn::prune_learn_and_state(&paths, SystemTime::now(), zygo_results::sweep::KEEP, args.dry_run);

    let total_reclaimed = cwasm_bytes
        .saturating_add(calls_bytes)
        .saturating_add(results_reclaimed)
        .saturating_add(db_reclaimed)
        .saturating_add(learn_stats.learn_bytes)
        .saturating_add(learn_stats.state_bytes);

    if args.json {
        let body = serde_json::json!({
            "dry_run": args.dry_run,
            "cwasm": { "files": cwasm_count, "bytes": cwasm_bytes },
            "plugin_calls": { "dirs": calls_count, "bytes": calls_bytes },
            "results_reclaimed_bytes": results_reclaimed,
            "learn": { "files": learn_stats.learn_files, "bytes": learn_stats.learn_bytes },
            "learn_state": { "dirs": learn_stats.state_dirs, "bytes": learn_stats.state_bytes },
            "usage_db": {
                "before_bytes": db_before,
                "after_bytes": db_after,
                "reclaimed_bytes": db_reclaimed,
                "vacuumed": db_vacuumed,
            },
            "total_reclaimed_bytes": total_reclaimed,
        });
        super::print_out(&(serde_json::to_string_pretty(&body).unwrap_or_else(|_| "{}".into()) + "\n"));
        return 0;
    }

    let verb = if args.dry_run { "would reclaim" } else { "reclaimed" };
    let mut out = String::new();
    let _ = writeln!(out, "cwasm cache: {cwasm_count} stale file(s), {} {verb}", format_bytes(cwasm_bytes));
    let _ = writeln!(out, "plugin-calls scratch: {calls_count} stale dir(s), {} {verb}", format_bytes(calls_bytes));
    if !args.dry_run {
        let _ = writeln!(out, "results sweep: {} reclaimed", format_bytes(results_reclaimed));
    }
    let _ = writeln!(out, "learn cache: {} stale file(s), {} {verb}", learn_stats.learn_files, format_bytes(learn_stats.learn_bytes));
    let _ = writeln!(out, "learn state: {} stale dir(s), {} {verb}", learn_stats.state_dirs, format_bytes(learn_stats.state_bytes));
    let _ = writeln!(
        out,
        "usage.db: {} ({})",
        format_bytes(db_after),
        if args.dry_run {
            "dry-run, not vacuumed".to_string()
        } else if db_vacuumed {
            format!("vacuumed, {} reclaimed", format_bytes(db_reclaimed))
        } else if db_before == 0 {
            "not present".to_string()
        } else {
            "skipped".to_string()
        }
    );
    let _ = writeln!(out, "total {verb}: {}", format_bytes(total_reclaimed));
    super::print_out(&out);
    0
}
