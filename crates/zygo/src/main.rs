#[cfg(all(target_os = "linux", target_env = "musl"))]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    zygo::install_panic_hook();
    #[cfg(feature = "test-hooks")]
    zygo::test_panic();
    std::process::exit(zygo::cmd::run());
}
