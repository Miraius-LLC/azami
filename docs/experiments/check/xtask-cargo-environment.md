+++
date = "2027-01-02"
topic = "check"
trial_kind = "wall"
title = "Keep xtask's package variables out of its Cargo commands"
status = "Adopted"
reason = "Switching between xtask and plain Cargo no longer rebuilds 21 crates."
revisit_when = "A build script watches another variable that Cargo sets for xtask, or the crate count after a switch rises above zero."
+++

# Package variables in xtask's Cargo commands

## Cause

`cargo run` sets `CARGO_MANIFEST_DIR`, `CARGO_MANIFEST_PATH`, and the
`CARGO_PKG_*` variables for the program it starts. xtask passed them on to the
Cargo commands it runs. The build scripts of `ring` and `apps/cli` ask Cargo to
watch some of these variables, so each switch between `cargo xtask` and plain
Cargo in one target directory rebuilt both packages and everything that
depends on them.

`xtask/src/cargo_environment.rs` now creates every Cargo command in xtask and
removes those variables. Cargo and Nextest set their own values for the build
scripts and tests they run. In the workspace, only build scripts read the
variables at run time.

## Conditions

- Baseline is `ec2ce3ca11aa84d387ff63832b4e1c00edaeba8a`. The candidate is the
  revision containing this record. Each step ran once per revision, in order,
  in one target directory with four Cargo jobs at a lowered priority.
- Desktop macOS 27.3, ten CPU cores. Other worktrees were compiling. The
  one-minute load average was 49.85 before the baseline, 34.72 between the
  revisions, and 48.39 at the end. The crate counts do not depend on load. The
  times do.
- Plain Cargo is `cargo test --locked -p azami --test rendered_help --no-run`.
  xtask is `cargo xtask check-command-surface`, which builds and runs the same
  test target.

## Results

| Step | Baseline | Candidate |
| --- | --- | --- |
| Plain Cargo, repeated | 1 s, 0 crates | 2 s, 0 crates |
| xtask after plain Cargo | 34 s, 21 crates | 29 s, 0 crates |
| Plain Cargo after xtask | 19 s, 21 crates | 1 s, 0 crates |
| xtask after plain Cargo, repeated | 33 s, 21 crates | 27 s, 0 crates |

The xtask time includes scanning the repository and running six tests.
The first candidate build still compiled 21 crates, because the baseline's
last xtask command had left its own values in the target directory.

## Decision

Adopt. The change affects development commands only.
