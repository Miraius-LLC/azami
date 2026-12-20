+++
date = "2026-12-20"
topic = "check"
trial_kind = "size"
title = "Compare line-table debug information in workspace test builds"
status = "On hold"
reason = "The earlier debug information decision measured compiler work. Test build sizes and panic backtraces for line tables are pending."
revisit_when = "Compare one cold nextest workspace build per setting and verify source locations in a panic backtrace."
+++

# Compare line-table debug information in workspace test builds

## Preregistration

The [earlier decision](../decisions/limit-development-debug-information.md)
compared full debug information with `debug = 1` for build cost. This
trial compares the current `Cargo.toml:92` setting with
`debug = "line-tables-only"` for disk use and basic panic diagnostics.
The earlier build-cost result remains evidence for limiting debug info.
Type and variable inspection can have less detail with line tables.

Pin both builds to `7969851f60de3303ba724e5c89dbdb04a3132e6f`.
Run one build per setting in that order, using
`cargo nextest run --workspace --locked --offline --profile ci --no-run`.
Use one x86-64 Linux development host and one shared queue slot. Use
the same locked toolchain, checkout path, cached dependency downloads,
eight build jobs, disabled incremental compilation as in CI, and no
compiler wrapper or custom Rust flags. Use fresh targets on the same
ext4 device. Set only `CARGO_PROFILE_DEV_DEBUG` between builds. Record
the actual compiler flags, lockfile digest, host and load conditions.
No warm-up builds are planned. Keep elapsed times out of the judgment.

Measure the entire target's apparent and allocated bytes with GNU
`du`, then repeat the size read on the unchanged tree. This repeated
read checks the measurement procedure. One cold build per setting
leaves build-to-build variation unmeasured. Compare the Nextest
test binary identities. Use the existing ignored
`worker_connection::postgres_coordinator_retries_role_additions`
test in `azami::cli_smoke` as an intentional panic fixture.
Run the built test binary with `RUST_BACKTRACE=1` and an empty
environment apart from that flag and the locale. The missing
disposable database configuration triggers its existing assertion
before any connection. Verify a numbered frame for the test with
the same source file and line on both sides. Retain the panic
output and exit status. Inspect ELF section names to verify that the
candidate actually omits non-line DWARF sections in the probe binary.

Adopt for disk use if both builds succeed, target sizes decrease
by at least 10% in both measures, the binary identities match, and
both backtraces retain the expected file and line. The size floor
requires a material benefit for the loss of debug detail. Keep release
profiles and test coverage unchanged. Stop on build, fixture, or disk
space failure and retain logs. Use a limit of 25 minutes per build,
excluding the queue. Save verification artifacts before cleanup.
