+++
date = "2026-12-11"
area = "Dependencies"
title = "Read macOS Claude process start times with proc_pidinfo"
status = "Adopted"
experiment = "Compare proc_pidinfo 0.1.4, libproc 0.15.0, and the existing standard library and nix APIs for reading process identity on macOS."
result = "The workspace dependency audit passed. The isolated aarch64-apple-darwin graph added one lock entry for proc_pidinfo and eight for libproc. Performance was not measured."
reason = "Use the published BSD process start time through a typed API that checks the full kernel response. Limit the dependency to macOS."
+++

The Worker checks the socket peer's effective UID and PID using the existing
`nix` dependency. The standard library and `nix` 0.29.0 do not expose an
external process's start time. The existing `libc` binding would require
unsafe code in azami. Darwin's process unique identifier is a private API.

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

The Linux route checks the foreground process name and finds its open
socket before the Worker verifies the peer. The macOS route verifies the
Herdr Claude session binding, the single foreground process, its
kernel-reported name and start time, and the UID and PID of the connected
socket. It only tries the observed PID-derived socket in a private
directory owned by the Worker user. The socket's filename is a discovery
hint and the connected peer is the authority on the remote endpoint.

These checks address misdelivery to a different user, process, or
session, including PID reuse. The route trusts Herdr and the local user
account that owns the Worker and Claude. Checking the executable's
installation path would restrict supported installations without
establishing a separate trust boundary for that account. The macOS route
does not read the executable path.

The socket layout was observed on Claude Code 2.1.341 and 2.1.345. These
versions are diagnostic facts. Availability depends on the live session,
matching process names from Herdr and the kernel, and the verified socket
peer.
