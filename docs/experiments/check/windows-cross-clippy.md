+++
date = "2026-12-28"
topic = "check"
trial_kind = "ci-time"
title = "Catch Windows Rust regressions during Unix workspace checks"
status = "Adopted"
reason = "Caught the Windows-only type error from macOS and passed the MSVC check from Linux."
+++

# Catch Windows Rust regressions during Unix workspace checks

## Preregistration

Add strict all-target Clippy for the MSVC Rust target to `cargo xtask check`.
Measure the extra stage directly, with one empty-cache run and one repeat in
the same target directory. The baseline adds no stage, so its incremental cost
is zero. This is a cost observation, with no repeated A/A or performance claim.
Require an error for a deliberately ill-typed Windows-only test and success
for the same checkout with the error removed. Native Windows CI remains the
link and execution check.

## Conditions

The baseline is `b3d43fa7c`. The fixture is the checkout's entire workspace.
The internal Windows stage invokes Cargo with
`clippy --locked --workspace --all-targets --target x86_64-pc-windows-msvc -- -D warnings`.
The C compiler and archiver only produce placeholders in an isolated Cargo
target directory. Time includes the target check and Cargo invocation.

The measured implementation was `57b1f2aa2`; `3e61209d4` also prints the
active toolchain when the target is missing. The entry point is
`xtask/src/main.rs:131`, and the timed command is in
`xtask/src/windows_check.rs:9`. The baseline already stopped in the command
surface check on an English locale entry. For the probes, only the local copy
of that sentence was adjusted before invoking the normal check. A Cargo probe
measured the Windows stage and stopped before native Clippy, so the timings
exclude the other stages. The locale adjustment and the probe are outside the
candidate commits.

macOS arm64 ran on an Apple M5 Pro with 18 logical CPUs and Rust 1.101.0.
Both hosts used two Cargo build jobs and the shared build queue. The Mac
one-minute load was about 22 around the cold run, with other builds active.
The Linux host had an AMD Ryzen 9 9955HX with 32 logical CPUs. These timings
depend on the toolchain, machine, concurrent work, and Cargo cache.

## Results

| Host and condition | Revision | Windows stage wall time | Outcome |
| --- | --- | ---: | --- |
| macOS, empty Windows target directory | `57b1f2aa2` | 74.26 s | Exit 0 |
| macOS, same revision and populated directory | `57b1f2aa2` | 0.22 s | Exit 0 |
| macOS, populated directory after the guidance change | `3e61209d4` | 2.35 s | Exit 0 |
| macOS, populated directory after restoring the local locale fixture | `3e61209d4` | 5.33 s | Exit 0 |
| macOS, Windows-only test contains a deliberate type error | `57b1f2aa2` | 1.66 s | E0308 in the Windows test build |
| macOS, same Windows-only type error on the final implementation | `3e61209d4` | 4.44 s | E0308 in the Windows test build |
| Linux, previously interrupted target directory, Rust 1.100.1 | `3e61209d4` | 127.80 s | Exit 0 |

The added stage has a zero-second baseline because it did not exist. Each
reported cache condition is one sample, not an estimate of typical duration.
The missing-target probe succeeded with an installation command naming the
selected toolchain. On Linux, the workspace-selected Rust 1.101.0 skipped the
stage. A mismatched Clippy invocation selecting Rust 1.101.0 over the
installed Rust 1.100.1 target failed before checking the workspace. The
successful-target comparison pins Cargo, rustc, and Clippy to the same
preinstalled toolchain.

### Original sample digests

| Sample | SHA-256 of original log |
| --- | --- |
| macOS, cold | `4c2f568af0354bec1f018f2760e7fc9b5e0f682222b2c3727f86f3ee0add319f` |
| macOS, warm | `40181eca3a0f643d8be180bee16aad7172351d25f173c6ab94e432defc5f67bd` |
| macOS, final warm | `78f814ece7b392818346796f4240c69589133c290b7facd755c3742c1d853cb9` |
| macOS, final negative control | `c983c4ea1ad103d03850496ccfaa0c28bdb8dc1c754548b97f76ae86db339a94` |
| Linux, final | `b4b795e4f21a5c5262caed5277792a2d9b5e03f31c52a63c1e6d253a97ae0e13` |

## Decision

Adopt the Windows Rust check as an optional stage on Unix. It caught a
Windows-only test regression during the standard check. With the target
installed, the new cache has a one-time build cost, and unchanged repeat
checks reuse its output. Cross-target Clippy gives no evidence about
native linking or runtime behavior.

## Revisit conditions

If the warm stage becomes a material share of check time, compare repeated
runs on the same checkout and toolchain with and without the stage, keeping
the Windows-only negative control.
