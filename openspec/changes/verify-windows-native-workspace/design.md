# Design

## Context

`packages/config` exposes Unix file descriptors and owner checks to credential and trust storage. Its native Keyring dependency is selected for Linux and macOS. The application also has Unix-only hooks, seat discovery, and Worker supervision. The workspace check currently starts an extensionless sh script to run the pinned OpenSpec validator.

## Goals / Non-Goals

Build and start the CLI on native Windows MSVC. Run the same workspace check entry point, including portable CLI, RPC, and Ledger contracts with SQLite and disposable PostgreSQL 19. Keep existing supported OS coverage for protected local state and native agent integration.

The candidate source is prepared and transferred from the authoring checkout. The Windows seat runs verification. Editing, pushing, and repository credentials stay on the authoring side. Linux and macOS remain the release targets. Windows installation, a Windows credential backend, Windows Worker operation, and Windows-specific hooks or tool resolvers are outside this change. The release test fixture migration runs as a separate change and is required before the end-to-end Windows check can pass.

## What native Windows verification adds

Run these cases on native Windows with the MSVC target. Each case exercises an existing workspace entry point at the Windows boundary.

| Boundary | Test and expected result |
| --- | --- |
| Paths | Put the existing CLI/RPC fixture configuration and file-backed SQLite Ledger under an absolute Windows temporary path with a drive prefix, spaces, and non-ASCII characters. Pass the path through the normal entry points. Verify the intended configuration loads and a record written to that Ledger can be read after reopening it. |
| Child processes | Use the existing subprocess fixtures to start the built `azami.exe` and the pinned OpenSpec validator through the workspace check. Exercise an executable or script path with spaces, and verify argument boundaries, separate stdout and stderr, and exit status on success and failure. |
| Files | Run the real CLI refusal cases against both a fresh profile and a profile seeded with credential, pending, origin, and private CA files. Check that the fresh profile gains no files or directories, existing contents remain byte-for-byte intact, and the fixture records no enrollment mutation. |
| MSVC linking | Run `cargo build --locked --workspace` with the native MSVC toolchain, start the resulting `azami.exe`, and run the stateless loopback RPC and file-backed SQLite cases from the candidate. This exercises the linked executable and its bundled SQLite path. |

Record the command or test name and result for each row alongside the workspace check results. The Linux and macOS runs continue to supply coverage for their native storage and agent boundaries.

## Decisions

### Keep the existing protected-state contract behind a platform boundary

Move Unix-only handles and operations behind the config crate's protected storage boundary. Select the current Unix implementation and its dependencies for the supported targets. Expose a typed unsupported result on Windows from the operations that require protected local state. Consumers use that result directly, including when configuring a Worker or loading trust through the CLI. Keep `File` and other portable values where already useful and confine handle, UID, mode, relative open, and removal details to the existing storage boundary.

`KeyringError::Unavailable` permits the existing protected-file fallback. The Windows platform refusal is a distinct failure, before either backend can change state. It must not masquerade as a missing item, an empty successful store, a permission error, or a recoverable Keyring outage. Keep supported platforms' precedence, atomicity, locking, and read-back rules.

| Invocation | Boundary on Windows |
| --- | --- |
| `operator save` / `operator forget` | Reject before prompting for a secret, taking a store lock, or changing either storage backend. |
| `login`, including combined login, and `worker join` in both modes | Reject before creating config, lock, pending or origin files and before sending Start, Resume, Complete, or redeeming a pairing input. Apply the check at the shared registration entry and at the legacy join dispatch before normal local preparation. |
| `worker recover` and operations requiring an enrolled Worker credential | Reject before acquiring the enrollment lock, updating the selected origin, or connecting as a saved Worker. The same rule applies to a resumed registration. |
| Setup | A detection-only step can report registration as unavailable. If a request would apply or resume protected registration, preflight before applying selected writes or starting enrollment. Unrelated detection stays available. |
| `worker trust-import` and exact-origin CA lookup | Reject import before writing. Where an existing exact-origin CA is selected, report the typed refusal before creating the connection. For ordinary HTTPS with no configured private CA, use existing public roots. Distinguish an absent slot from a present or unreadable slot using read-only metadata when required. Avoid new trust search paths or silently ignoring a matching entry. |
| Operator paths using supported explicit invocation credentials | Keep the existing stdin/environment precedence where accepted. Do not consult or create the saved credential store when an invocation credential has been selected. A path that requires a saved credential fails before contacting the Server. |

Derive one CLI classification `local_protected_state_unsupported`, exit 69, `retry_safe: false`, from the typed condition. Emit the same fields in JSON and localized terminal output. Point to the nearest command's help and tell the user to use a supported Linux or macOS environment for the operation. Use only stable command names in guidance. Argument syntax errors retain their ordinary parser classification. Existing unrelated terminal and seat limitations remain distinct.

**ADR decision.** This change supplies a build boundary and a typed refusal. The trust model and protection guarantees on supported hosts stay as described by [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md). The refusal belongs in this OpenSpec change. A new ADR is warranted when adopting a Windows storage or identity mechanism that changes the durable protection or responsibility boundary.

### Keep shared contracts in the test inventory

Separate tests at the operation that uses a native boundary. Use existing RPC proxy, in-process Server, or `WorkerHost` fakes for shared contracts. When a subprocess depends on saved credentials or native seats, keep its supported-OS end-to-end scenario and reuse the shared assertions below that dependency for native Windows. Exercise the real Windows CLI for parser behavior, JSON/terminal classification, process exit, a stateless loopback RPC, and refusals with both an empty profile and pre-existing sentinel state. Verify that refusal leaves no directories, lock files, pending state, changed credentials, or trust records and sends no enrollment mutation. Use temporary roots through the platform APIs. Retain short-path and POSIX permission assertions alongside their Unix fixtures.

Keep real seat IPC, socket path limits, UID/mode/umask, Unix PTY and signals, Keyring checks for supported systems, and service manager behavior on their owning platforms. Compare test inventory and assertions when factoring or moving tests. Report the intentionally OS-specific groups and what exercised the shared behavior. The pass count alone cannot show this preservation.

Keep the existing PostgreSQL preflight, disposable target rules, and Nextest inventory comparison in `xtask/src/main.rs`. Use the existing target configuration from the [development guide](../../../docs/development.md#continuous-integration). Preserve separate databases for cases that need isolation. A Windows runner can reach disposable PostgreSQL 19 on the runner or a reachable test service under the existing TLS policy. The Linux CI service container and its checks remain in place.

### Use one check and one OpenSpec pin

From the existing `validate_openspec` in xtask, invoke Bun with explicit arguments and an O/S-independent path to the validator. Move the current pin selection into one Bun TS entry near `.config/openspec-ci.json`. Keep `.config/openspec-ci` as a thin sh forwarder for existing callers. The two entry points share pin validation, exact-version local reuse outside CI, pinned package invocation, telemetry settings, and `validate --all --strict`. Preserve output forwarding, stdout/stderr separation, and the validator's success or failure as observed by xtask. The sh forwarder preserves the validator's exit status.

The Windows acceptance entry is `mise exec -- cargo xtask check`, with `--postgres` for the PostgreSQL run. Keep the existing Unix mise task, hooks, resolver, and release workflows. Use the workspace's pinned Rust MSVC toolchain with rustfmt and Clippy, VS Build Tools with the C++ workload and Windows SDK, mise with the project's Bun and other check tools, Git for Windows for Git operations, and disposable PostgreSQL 19 with owned, isolated test databases. No repository identity or production database credentials are required on the verification seat.

## Risks / Trade-offs

- A compile-only store would let the executable start while hiding data-loss or trust errors. The Windows refusal is observable at the CLI and tested against both existing and absent local state.
- An OS condition placed on an entire test binary can silently remove shared coverage. Keep portable tests discoverable and list the native assertions with their owning jobs in the verification evidence.
- Successful builds on macOS or Linux do not establish Windows compatibility. Acceptance requires native evidence from the same candidate after the separate release fixture change is available.
