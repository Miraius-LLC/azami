# Design

## Context

`packages/config` exposes Unix file descriptors and owner checks to credential and trust storage. Its native Keyring dependency is selected for Linux and macOS. The application also has Unix-only hooks, seat discovery, and Worker supervision. The workspace check currently starts an extensionless sh script to run the pinned OpenSpec validator.

## Goals / Non-Goals

Build and start the CLI on native Windows MSVC. Run the same workspace check entry point, including portable CLI, RPC, and Ledger contracts with SQLite and disposable PostgreSQL 19. Keep existing supported OS coverage for protected local state and native agent integration.

The Windows verification seat receives a local Git checkout of the same candidate SHA with its history. A Git bundle is sufficient. The command-surface check needs the Git file inventory and full-history skill revision verification reads asset trees from Git history. Editing, pushing, and repository credentials stay on the authoring side. Use the existing transfer route and an ordinary local checkout.

The Windows seat can later become a fallback authoring environment as well as a Windows verification seat. Resolve the user, checkout, tools, and temporary roots through their existing environment or platform APIs. Keep the protected-state refusal behind its platform boundary and give shared tests portable fixtures so that Windows support can grow without replacing their contracts.

Linux and macOS remain the release targets. Windows installation, a Windows credential backend, Windows Worker operation, Windows-specific hooks or tool resolvers, and a new Windows CI runner are outside this change. The release test fixture migration runs as a separate change and is required before the end-to-end Windows check can pass.

## What native Windows verification adds

Reuse the existing real CLI, subprocess, and SQLite fixtures. One representative case per boundary is sufficient, and one case can cover several rows. WSL2 runs the Linux suite. The checks below need the native Windows host and target.

| Boundary | Test and expected result |
| --- | --- |
| Paths | Use an absolute temporary path with a drive prefix, spaces, and non-ASCII characters. Create a file-backed SQLite Ledger there, close it, and reopen it to read back a record. |
| Child processes | Pass the absolute deployment config path from the same directory as one `--config` argument value to the built `azami.exe`. Start the Server as a child process with the SQLite path in that config, issue a pairing, and restart the child against the same Ledger. Redeem the original pairing by RPC and check stderr and the exit status of a rejected CLI invocation. |
| Files | Run the real CLI refusal cases against both a fresh profile and a profile seeded with credential, pending, origin, and private CA files. Check that the fresh profile gains no files or directories, existing contents remain byte-for-byte intact, and the fixture records no enrollment mutation. |
| MSVC linking | Build the workspace with `cargo build --locked --workspace`, then start the resulting `azami.exe` and exercise its loopback RPC and SQLite path. Record the actual `rustc -vV` host and the effective build target, both matching `*-pc-windows-msvc`, and the result of starting that artifact on native Windows. |

Record the command or test name and result for each row alongside the workspace check results. The Linux and macOS runs continue to supply coverage for their native storage and agent boundaries.

## Decisions

### Keep the existing protected-state contract behind a platform boundary

Move Unix-only handles and operations behind the config crate's protected storage boundary. Select the current Unix implementation and its dependencies for the supported targets. Expose a typed unsupported result on Windows from the operations that require protected local state. Consumers use that result directly, including when configuring a Worker or loading trust through the CLI. Keep `File` and other portable values where already useful and confine handle, UID, mode, relative open, and removal details to the existing storage boundary.

After Clap accepts the syntax, a command that requires protected state on Windows returns the typed refusal before checking the terminal, reading input, taking a lock, or sending any RPC. This includes the initial handshake and read-only lookup RPCs. Apply the same type inside config before touching a protected backend. In `CredentialStore::resolve`, stored Operator lookup reaches the protected file after a Keyring read returns `None` or `Unavailable`, and Worker reads go directly to that file. In `CredentialStore::save`, Keyring write `Unavailable` triggers the file fallback. Guard these paths before backend access, and propagate the refusal as a distinct error rather than converting it to `None` or `Unavailable`. Keep supported platforms' precedence, atomicity, locking, and read-back rules.

| Invocation | Boundary on Windows |
| --- | --- |
| `operator save` / `operator forget` | Reject before prompting for a secret, taking a store lock, or changing either storage backend. |
| `login`, including combined login, and `worker join` in both modes | Reject before creating config, lock, pending or origin files and before sending Start, Resume, Complete, or redeeming a pairing input. Apply the check at the shared registration entry and at the legacy join dispatch before normal local preparation. |
| `worker recover` and operations requiring an enrolled Worker credential | Reject before acquiring the enrollment lock, updating the selected origin, or connecting as a saved Worker. The same rule applies to a resumed registration. |
| Setup | Keep the existing Windows routing in `apps/azami/src/setup.rs`. The non-`--yes` terminal UI is unavailable and `--yes` does not register. Apply the new refusal to reachable protected operations only. |
| `worker trust-import` and exact-origin CA lookup | Reject import before reading the bundle. For exact-origin CA selection, use public roots only after confirming the matching slot is absent. A present slot, broken reference, or unreadable slot returns the typed refusal before connecting. Use read-only metadata when needed and distinguish a missing entry from a lookup failure through a broken reference. |
| Operator credential resolution | Keep stdin, then environment precedence where accepted. When neither was selected, a noninteractive invocation still gives the existing missing-credential diagnostic. An interactive invocation that needs the saved credential returns the typed refusal before accessing Keyring or files. |

Preserve the typed condition through `apps/cli/src/formation.rs`. Operator resolution currently folds config errors into `Failure::InvalidConfiguration`, and `provisioned_ca` folds CA storage errors into `TrustFailure::Load`. For the Windows preflight, determine the intended credential source without consuming its value. Keep the immediate missing-credential result for the noninteractive path that skips storage. On paths proceeding to a connection, check whether protected trust is required before consuming explicit stdin or reaching the transport. On supported platforms, keep the original mappings for existing storage errors.

Derive `local_protected_state_unsupported`, exit 69, and `retry_safe: false` from one CLI classification for JSON and localized terminal output. Point to the nearest command's help and a supported Linux or macOS environment. Document the classification in the failure table of `docs/conventions/cli.md` when implementing it. Clap syntax errors retain their ordinary classification.

**ADR decision.** This change supplies a build boundary and a typed refusal. The trust model and protection guarantees on supported hosts stay as described by [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md). The refusal belongs in this OpenSpec change. A new ADR is warranted when adopting a Windows storage or identity mechanism that changes the durable protection or responsibility boundary.

When Windows gains protected storage, define how exact-origin private CA lookup locates its slot when `HOME` is unset.

### Keep shared contracts in the test inventory

Separate tests at the operation that uses a native boundary. Use existing RPC proxy, in-process Server, or `WorkerHost` fakes for shared contracts. When a subprocess depends on saved credentials or native seats, keep its supported-OS end-to-end scenario and reuse the shared assertions below that dependency for native Windows. Exercise the real Windows CLI for parser behavior, JSON/terminal classification, process exit, a stateless loopback RPC, and refusals with both an empty profile and pre-existing sentinel state. Verify that refusal leaves no directories, lock files, pending state, changed credentials, or trust records and sends no enrollment mutation. Use temporary roots through the platform APIs. Retain short-path and POSIX permission assertions alongside their Unix fixtures.

Keep real seat IPC, socket path limits, UID/mode/umask, Unix PTY and signals, Keyring checks for supported systems, and service manager behavior on their owning platforms. Use the same Nextest profile to compare the parent and candidate on Linux and on macOS, then the candidate Unix and native Windows inventories. Diff by binary ID plus test name. In the review task result, map moved cases from old name to new name and give the native-only reason for each case absent on Windows or removed from a supported OS inventory. Use the generated inventory as evidence and keep the check free of permanent allowlists or fixed test counts.

Keep the existing PostgreSQL preflight, disposable target rules, and Nextest inventory comparison in `xtask/src/main.rs`. Use the existing target configuration from the [development guide](../../../docs/development.md#continuous-integration). Preserve separate databases for cases that need isolation. A Windows runner can reach disposable PostgreSQL 19 on the runner or a reachable test service under the existing TLS policy. The Linux CI service container and its checks remain in place.

### Use one check and one OpenSpec pin

Put the validator policy in one Bun TS entry beside `.config/openspec-ci.json`. The sh entry uses `exec` to delegate and forwards the caller's argument vector and cwd. xtask invokes the same TS entry with the workspace root as cwd and supplies `validate --all --strict`. The TS entry locates the pin relative to its own file and forwards arbitrary arguments unchanged, including the documented `new change` and individual `validate` commands in `CONTRIBUTING.md`.

Force the pinned package when `OPENSPEC_CI=1` or `GITHUB_ACTIONS=true`. Otherwise, allow an exact-version local executable and use the pinned package when it is absent or its version differs. Keep telemetry disabled. An invalid pin exits 2. Missing Bun at launch or missing bunx when needed reports the missing tool with status 127 at the validator boundary. Keep stdout, stderr, and the invoked validator's exit distinct. xtask continues to forward the two streams and fail the workspace check on a validator launch failure or nonzero status.

The Windows acceptance entry is `mise exec -- cargo xtask check`, with `--postgres` for the PostgreSQL run. Keep the existing Unix mise task, hooks, resolver, and release workflows. Use the workspace's pinned Rust MSVC toolchain with rustfmt and Clippy, VS Build Tools with the C++ workload and Windows SDK, mise with the project's Bun and other check tools, Git for Windows for Git operations, and disposable PostgreSQL 19 with owned, isolated test databases. No repository identity or production database credentials are required on the verification seat.

The release fixture needs `sh`, `jq`, and `sha256sum` on `PATH`. Prepend the Git for Windows installation's `usr\bin` directory to `PATH` for the verification session and make `jq` available on the same `PATH`. Keep user-wide and system-wide settings untouched.

## Risks / Trade-offs

- A compile-only store would let the executable start while hiding data-loss or trust errors. The Windows refusal is observable at the CLI and tested against both existing and absent local state.
- An OS condition placed on an entire test binary can silently remove shared coverage. Keep portable tests discoverable and list the native assertions with their owning jobs in the verification evidence.
- Successful builds on macOS or Linux do not establish Windows compatibility. Acceptance requires native evidence from the same candidate after the separate release fixture change is available.
