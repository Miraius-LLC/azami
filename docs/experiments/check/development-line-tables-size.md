+++
date = "2026-12-20"
topic = "check"
trial_kind = "size"
title = "Compare line-table debug information in workspace test builds"
status = "Adopted"
reason = "The cold workspace test target used 30.82% fewer allocated bytes and retained a source-located panic backtrace."
revisit_when = "Recheck if source locations regress or contributors need richer debugger data by default."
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

## Results (2026-12-20)

The two builds ran in one queue slot on a Linux 7.3.6 x86-64 guest
with 32 visible logical CPUs, an AMD Ryzen 9 9955HX, and ext4 targets.
Both used Rust and Cargo 1.100.1, LLVM 23.1.5, and Nextest 0.9.154.
The lockfile SHA-256 was
`ffa5e76c106ef569c4ad156c7619d5ebe988962a5ecdc764eca9bb16c0738337`.
The one-minute load average at start and end was 21.82 and 18.92 for
A, and 18.05 and 30.64 for B. Captured Rust compiler arguments showed
`-C debuginfo=1` and `-C debuginfo=line-tables-only`, respectively.

| Measure | A: `debug = 1` | B: `debug = "line-tables-only"` | Reduction |
| --- | ---: | ---: | ---: |
| Target apparent bytes | 6,941,679,770 | 4,798,341,949 | 30.88% |
| Target allocated bytes | 6,954,430,464 | 4,810,964,992 | 30.82% |
| `azami::cli_smoke` ELF bytes | 277,800,192 | 173,057,672 | 37.70% |

Both size readings agreed exactly for each target. Both builds exited
with status 0 and listed the same 73 Nextest test binary IDs. This was
one cold build per setting with incremental compilation disabled.
Build-to-build variation, accumulated incremental targets, and elapsed
time are outside this comparison.

Both probe runs panicked as intended before trying a database connection
and exited with status 101. The panic header and numbered frame 4
pointed to `apps/azami/tests/cli_smoke.rs:5837:14` on both binaries.
Frame 26 retained the fully qualified test closure and its source
location at `apps/azami/tests/cli_smoke.rs:5835:59`. The symbol
label in frame 4 was shorter with line tables.

The linked probe retained some non-line DWARF. In the ELF section table,
`.debug_info` shrank from `0x12e6cb1` to `0xb3c454` bytes and
`.debug_str` shrank from `0x73a6ed1` to `0x1740589` bytes.
The inspection did not verify complete omission of non-line sections
from the linked binary. The probe ELF SHA-256 values were
`b24bfc294bc0a6640a71460228b8df590193a95d86c05239295c39741af43237`
for A and
`7bbb929777831aca86849fb731f0e26b73782fbb1443e826ebe86f4b5f1ffe3d`
for B.

## Decision

Use `debug = "line-tables-only"` in the development profile. Both
target measures cleared the 10% threshold and the source locations
survived in both panic backtraces. The evidence covers cold Linux
workspace test builds and source-located panic diagnostics. Revisit
the default if file and line diagnostics regress or routine debugging
requires richer debugger data.

## Evidence and cleanup

The command and panic fixture above can be run on the pinned revision.
The restricted originals include the measurement script, compiler
arguments, target size readings, Nextest inventories, panic logs, and
ELF section tables. Ask a project maintainer for access using the
evidence manifest SHA-256
`06f960a3654c6af225b81ede9921bfdf67d5cbc60829f5f9547069381da8ca26`.
The originals and their checksums were preserved before removing the
two disposable targets and the measurement checkout.
