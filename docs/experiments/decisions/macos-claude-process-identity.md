+++
date = "2026-12-11"
area = "Dependencies"
title = "Read macOS Claude process start times with proc_pidinfo"
status = "Adopted"
experiment = "Compare proc_pidinfo 0.1.4, libproc 0.15.0, and the existing standard library and nix APIs for reading process identity on macOS."
result = "The workspace dependency audit passed. The isolated aarch64-apple-darwin graph added one lock entry for proc_pidinfo and eight for libproc. Performance was not measured."
reason = "Use the published BSD process start time through a typed API that checks the full kernel response. Limit the dependency to macOS."

[[trials]]
date = "2026-12-11"
topic = "herdr"
trial_kind = "latency"
title = "Check the macOS code-signature verification budget"
status = "On hold"
reason = "A single successful 12.603 ms check establishes a local reference against the one-second timeout."
anchor = "signature-verification-timing"
revisit_when = "Repeat the same codesign command and child fixture before comparing elapsed times or attributing any effect on Delivery."
+++

The Worker checks the socket peer's effective UID and PID using the existing
`nix` dependency. The standard library and `nix` 0.29.0 do not expose an
external process's start time. The existing `libc` binding would require
unsafe code in Azami. Darwin's process unique identifier is a private API.

[`proc_pidinfo` 0.1.4](https://docs.rs/crate/proc_pidinfo/0.1.4) exposes
`PROC_PIDTBSDINFO` through a typed wrapper that rejects short responses.
Its BSD process data includes the PID, effective UID, and start time down
to microseconds. It uses the existing `libc` dependency and has no build
dependencies. The release and latest repository activity were in June
2025. No project CI workflow was found. Its MIT or Apache-2.0 license is
allowed by the workspace policy.

[`libproc` 0.15.0](https://docs.rs/crate/libproc/latest) was released in
November 2026 and has [macOS CI](https://github.com/andrewdavidmackenzie/libproc-rs/actions).
It uses the existing `errno` and `libc` dependencies at runtime and adds
`bindgen` at build time. Its own license is MIT. The isolated audit rejected
the ISC license on the transitive build dependency `libloading` 0.8.9.
The published `pidinfo` implementation also accepts positive short
responses and does not restrict its generic type to kernel layouts that
can safely be zero-initialized.

The isolated runs used the repository's cargo-deny policy and the
aarch64-apple-darwin target. `proc_pidinfo` passed, and `libproc` failed
the license check. The updated workspace passed all four checks with
`cargo deny --locked --config .config/deny.toml check`.

## Executable path

The auxiliary-process signature check described below was superseded by
[selection of the sole eligible private socket](../../architecture/agent-and-shell-integration.md#claude-code-native-input-on-macos). MCP and language server processes can share the same foreground group. The
Worker still verifies the selected process generation, session and socket peer.
The original check and timing remain recorded below.

The Linux route checks the foreground process name and finds its open
socket before the Worker verifies the peer. The macOS route verifies the
Herdr Claude session binding and the selected foreground process's
kernel-reported name, effective UID, PID, and start time. It uses the
PID-derived socket in a private directory owned by the Worker user.
The Worker verifies the connected socket peer's effective UID and PID
before writing input.

With two foreground processes, exactly one must resolve to an eligible
Claude socket. The other must be a direct child of that process, share
its effective UID, and have a start time at or after its parent's.
The Worker uses `/usr/bin/codesign` to verify the live child's Apple
signature and its signing identifier `com.apple.caffeinate`. The
signature check has a one-second limit and runs only on the two-process
path. This path uses Apple's system signing tool at runtime and enables
Tokio's `process` feature for the Herdr plugin on macOS. Tokio cancels the
verifier when the observation deadline expires. The Worker rechecks the
child's identity after verification and compares the two foreground
observations, including the child's process generation. An unverified
auxiliary or ambiguous foreground leaves the Delivery deferred.

The route trusts Herdr and the local user account that owns the Worker
and Claude. A Claude installation can use any executable path that
satisfies the runtime checks. The Apple signing requirement establishes
the role of the additional process. Claude still needs the existing
session, process, and connected-peer checks. The socket layout
was observed on Claude Code 2.1.341 and 2.1.345. Route availability uses
the live session, observed process identity, and verified socket peer.

### Signature verification timing

On Apple Silicon (arm64, macOS 27.2.1), one verification of a separate
`/usr/bin/caffeinate -i -t 4` child exited with status 0 in 12.603 ms.
The measurement used the Worker's `/usr/bin/codesign` arguments, live
PID, Apple code requirement, empty environment, `/` working directory,
discarded standard streams, and a one-second timeout. A monotonic clock
measured wall time from process invocation through completion. This
single sample checks the per-call budget. Delivery latency and timing
variation remain unmeasured.

The reused-pane verification covered PID registration and seat checks
with synthetic fixtures on macOS and Linux, including a group-writable
registration file under a private sessions directory. That run did not
start Claude Code. A follow-up can exercise the Linux provider adapter
through the same boundary as the Worker and verify what operators see
when the sessions directory is a symlink. See the
[native input requirements](../../architecture/agent-and-shell-integration.md#claude-code-native-input-on-macos).

### Trial record

- **On hold — single signature-verification budget observation.** Target: `plugins/herdr/src/worker.rs:307` at implementation commit `ac1009a9756fbd11a1313bca3309ef9374b1dc6e`; `6954f0d82cf951365c2fce65859ce11c0c57b7f2` records the sample. A baseline and the exact measurement checkout were not recorded. Conditions: Apple silicon macOS 27.2.1, live `caffeinate` child and the Worker verifier arguments; VM, CPU affinity, co-running work and load were not recorded. Result: 12.603 ms wall time, exit 0, zero pairs; A/A, A/B and whole Delivery latency: Not measured. Reason: the single invocation fit within the one-second verifier limit. Machine dependence: timing variation and transferability are undetermined. Original timing log SHA-256: not recorded. Resume with repeated invocations using the same live child and verifier arguments and report monotonic wall time from spawn through completion against the one-second limit.
