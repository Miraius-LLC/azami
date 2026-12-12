+++
date = "2026-12-12"
area = "Dependencies"
title = "Read the macOS Claude process environment with sysinfo"
status = "Adopted"
experiment = "Compare the normal and build dependency graphs with and without sysinfo, and time one clean plugin build per variant on Apple Silicon."
result = "The Linux binary graph gained zero packages. The macOS binary graph gained two. Clean macOS plugin builds took 2.563 s without sysinfo and 2.612 s with it."
reason = "Use a maintained safe API for the target PID, with default features disabled and only the macOS system feature enabled."
topic = "herdr"

[[trials]]
date = "2026-12-12"
topic = "herdr"
trial_kind = "wall"
title = "Measure the macOS plugin build cost of sysinfo"
status = "On hold"
reason = "The API was selected for correctness. A single build per variant gives no estimate of timing variation."
anchor = "dependency-and-build-cost"
revisit_when = "Repeat the two locked archive variants with matching target and registry state and measure wall time against a preregistered threshold."
+++

The Herdr provider needs the Claude process's own `CLAUDE_CONFIG_DIR`
or `HOME` to locate its PID registration. The registered session and
socket must agree with the seat and the foreground process before the
Worker attempts native input. The process's socket path alone cannot
identify the settings directory. Linux provides the settings environment
in `/proc/<pid>/environ` and adds no process-information dependency.

On macOS, `proc_pidinfo` provides the BSD process identity used in the
[existing socket check](macos-claude-process-identity.md), but its
supported API does not provide the process environment. The
`KERN_PROCARGS2` call through `libc` is technically possible. A
direct call in the plugin requires unsafe code, which the workspace
forbids. A dedicated unsafe crate could isolate the FFI, but would
make Azami responsible for the kernel response layout, bounds and
argument/environment parsing. The system `sysctl` command did not
expose the required per-PID query.

Use `sysinfo` 0.40.5 on macOS with `default-features = false` and
only `system`. Refresh one foreground PID and use only the two
configuration variables. Keep environment values out of diagnostics.
An unavailable environment or unverified registration defers input.
The workspace dependency audit passed for advisories, bans, licenses
and sources.

## Dependency and build cost

Compare two archives of commit `c324abbe44f2af6144a6407500e7db8cf1e90e0c`,
which includes the registration permission fix and its `rustix` dependency.
The baseline
removes the macOS `sysinfo` dependency and uses an unavailable-result
stub for the macOS configuration lookup. The candidate uses the
production lookup. The baseline is a build-cost control.

Count unique package versions in `cargo tree --edges normal,build`
for each package and target, including the root package.

| Package | Linux x86-64 without / with | macOS arm64 without / with |
| --- | ---: | ---: |
| `azami-plugin-herdr` | 30 / 30 | 30 / 33 |
| `azami` | 279 / 279 | 262 / 264 |

The standalone macOS plugin graph adds `objc2-core-foundation`,
`objc2-io-kit`, and `sysinfo`. The macOS binary already uses
`objc2-core-foundation`, leaving `objc2-io-kit` and `sysinfo` as additions. The
workspace lockfile gains 16 package versions, including 14 Windows
entries inactive on both targets.

Run `cargo build --offline --locked -p azami-plugin-herdr` once per
variant, baseline first, on the same Apple Silicon host running macOS
27.2.1 and Rust 1.100.1. Use separate empty target directories with
compiler wrappers and incremental compilation disabled. The local
Cargo registry is warm. Wall time includes Cargo invocation, excludes
dependency downloads, and is measured with a monotonic clock.

| Variant | Packages compiled | Elapsed | Exit |
| --- | ---: | ---: | ---: |
| Without `sysinfo` | 30 | 2.563 s | 0 |
| With `sysinfo` | 33 | 2.612 s | 0 |

The difference in this pair was 0.049 s. With one sample per variant,
timing variation and the full binary build cost remain unmeasured.

## Trial records

- **On hold — plugin build-cost baseline.** Target: `plugins/herdr/src/worker.rs:225` at `c324abbe44f2af6144a6407500e7db8cf1e90e0c`. Both archives came from that commit; the baseline used a local stub and removed `sysinfo`; there was no separate baseline commit. Conditions: Apple silicon macOS 27.2.1, Rust 1.100.1, empty targets, warm registry, compiler wrappers and incremental compilation disabled; VM, CPU affinity, co-running work and load were not recorded. Result: one A/B pair, 2.563 s without `sysinfo` and 2.612 s with it; A/A: Not measured. Package-version counts are separate from these wall times. Reason: the maintained API was selected for correctness; the single timed pair establishes no timing threshold. Machine dependence: timing variation and full binary build cost are undetermined. Original build log SHA-256: not recorded. Resume with the same two archive variants and repeated wall timings of `cargo build --offline --locked -p azami-plugin-herdr`, matching target and registry state. A timing adoption threshold was not recorded.
