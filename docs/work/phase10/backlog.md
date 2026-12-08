# Phase 10 backlog

Lines found during the phase-10 run (2026-12-08). Each names its evidence.

## Low

- Hook panic payload (K5 report): `guarded` passes the panic payload to `error_line`, which prints `zygo hook: <payload>` (`crates/zygo-core/src/hook.rs`), against C3 ("a location, never the payload").
- Local `/tmp` is a tmpfs mount (K8 report): in a temp folder that is not a repository, git prints the two-line mount-point message, which `outside()` (`crates/zygo-work/src/lead_edit.rs:313-317`) treats as a failure, so `outside_a_repository_is_its_own_result`, `target_with_a_parent_component_is_a_failure` and `lead_base_checkout_count_outside_and_failures` (`crates/zygo-work/tests/lead_edit.rs`) fail on such a machine; CI's `/tmp` is not a mount point.
