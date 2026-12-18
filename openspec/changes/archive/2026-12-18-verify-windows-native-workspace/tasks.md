# Tasks

## 1. Isolate Unix protected storage and refuse unsupported operations

- [x] 1.1 Confine Unix handles, dependencies, and file operations to the existing storage boundary. At config entry points, return the typed refusal before protected backend access, including Keyring read/write fallback and direct Worker file access.
- [x] 1.2 Apply the refusal after Clap parsing and before terminal checks, input, locks, or any RPC on reachable protected operations. Preserve the type through Operator credential resolution and private CA lookup. Keep explicit credential precedence, the noninteractive missing diagnosis, and the existing setup routing. Route both output modes through one failure classification and add its row to the `docs/conventions/cli.md` failure table.
- [x] 1.3 Complete this stage when the workspace builds with MSVC and the CLI starts. Use a recording Server stub and both clean and seeded profiles. Verify Clap still rejects malformed arguments first, a valid protected operation fails before reading stdin or opening a connection, and no local state changes. Cover absent, present, broken, and unreadable matching CA slots and both explicit and missing noninteractive credential paths. Retain Linux/macOS storage and enrollment assertions.

Expected changes span about 8–12 implementation and test files around `packages/config`, `apps/cli/src/{formation,failure*}`, and `apps/azami/src/{main,code_enrollment,setup,worker_trust}`.

## 2. Keep shared tests in the Windows inventory

- [x] 2.1 Separate native fixtures from portable assertions in the CLI, shared-entry, Worker/receipt, and protected-storage tests. Reuse the RPC proxy, Server, and `WorkerHost` fakes. Use system temporary roots and portable child fixtures where the contract has no Unix dependency.
- [x] 2.2 Exercise CLI argument, diagnostic and stateless RPC paths and shared Ledger cases on native Windows. Use the representative SQLite reopen and real `azami.exe` subprocess case in the design, including one path argument, the fixture RPC, stderr, and exit status. Keep real Unix socket, PTY, signal, UID/mode, socket-length, and service-manager assertions on supported platforms.
- [x] 2.3 Complete this stage when each shared scenario from a factored test remains present in the native inventory, SQLite exercises shared Ledger behavior, and the supported-OS tests retain their original native assertions. Keep PostgreSQL 19 verification on Linux and macOS. Verify that renamed or moved PostgreSQL tests still match the existing selector and that dedicated cases retain isolated database targets.

Expected changes span about 8–14 files, mostly existing test modules and fixture helpers under `apps/azami/tests`, `packages/config/tests`, and the relevant Worker/client/storage tests. Some files overlap stage 1.

## 3. Run the existing workspace check with Bun

- [x] 3.1 Point the Rust OpenSpec check at the single Bun TS entry and pass `validate --all --strict` from xtask. Use sh only to exec the shared entry. Verify caller cwd and exact argv passthrough, both CI pin overrides, exact-version reuse, invalid pin 2, missing tools 127, and stdout/stderr and exit propagation through the existing harness. Include an invocation other than `validate --all --strict` so the documented forwarder use stays covered.
- [x] 3.2 Complete this stage when both entry points read the same pin and return equivalent results. Keep the existing PostgreSQL preflight and test-selection comparison and the Unix hooks, resolver, and CI paths.

Expected changes span about 3–5 files under `xtask` and `.config`. The separate release fixture migration must be available for stage 4 and has its own implementation and review.

## 4. Record native Windows and supported-OS verification

- [x] 4.1 Use a local Git checkout of the same candidate SHA with its history on native Windows. Use the MSVC prerequisites in the design. Record the MSVC host and effective target, native startup of the built artifact, and results of the regular workspace check.
- [x] 4.2 Run the relevant Linux/macOS checks. Compare same-profile Nextest inventories by binary ID and test name for parent to candidate on Linux/macOS and candidate Unix to Windows. In the review task result, record old-to-new names for moved tests and the native-only justification for any omitted case. Record the candidate, check outcomes, and skips alongside the boundary evidence, and describe the scope in the development guide while keeping the current release platforms.
- [x] 4.3 Complete this stage when the native check passes with the separate release fixture migration present, the Linux and macOS checks cover their supported boundaries, and evidence names the passing command or test for each Windows boundary in the design. Use public-safe evidence with no machine names, credentials, URLs containing secrets, or private paths.

Expected changes span about 1–2 documentation and evidence files. No Windows release job or runner configuration is required for this stage.

## Verification

### Native Windows

Both workspace checks ran from local Git checkouts on native Windows with
Rust 1.100.1. The host and target were `x86_64-pc-windows-msvc`, and
`azami.exe --version` reported the matching commit and a clean build.

| Candidate | Command | Result |
| --- | --- | --- |
| `7d929c8a` | `mise exec -- cargo xtask check` | Exit 0. Nextest 896 passed, 44 skipped. OpenSpec strict 79 passed. |
| `4a57e906` | `mise exec -- cargo xtask check` | Exit 0. Nextest 899 passed, 44 skipped. OpenSpec strict 79 passed. |

- **MSVC linking** — `mise exec -- cargo build --locked --workspace` at
  `4a57e906` exited 0, and the resulting native executable reported
  `0.0.3-dev` with the matching commit.
- **Paths, child process, RPC, stderr, and exit** —
  `worker_connection::operator_cli_and_pairing_rpc_reopen_a_ledger_at_a_native_path`
  passed in both workspace checks.
- **Protected files and diagnostics** — A targeted run based on
  `4a57e906` with the CA acceptance test applied passed
  `protected_commands_refuse_before_reading_input_or_connecting`,
  `explicit_operator_preserves_matching_private_trust_and_missing_token_diagnostics`,
  `unusable_matching_private_ca_is_not_treated_as_absent`, and
  `worker_deployment::trust_absence_requires_a_missing_entry_under_a_directory`.
  A separate targeted run based on `4a57e906` with the Windows test
  changes from `d13ed084` applied passed
  `unusable_matching_private_ca_is_not_treated_as_absent` (exit 0).
  It checked `retry_safe: false` for both the broken reference and the
  unreadable file.
- **Shared shutdown ordering** —
  `connection::tests::lifecycle::stopping_precedes_successful_or_failed_receipt_drain`
  appeared in the Windows inventory and passed at `4a57e906`.

### Supported platforms

Workspace Nextest at `4a57e906` passed 1,344 tests on macOS (75 skipped)
and 1,306 on Linux (72 skipped). Comparing the `ci` profile from
`4cd23761` to `4a57e906` showed nine additions and one removed test name
on each platform. The old `a_delivery_local_begin_refusal_does_not_override_eof`
case is covered by `a_delivery_local_refusal_does_not_override_eof` and
`begin_delivery_input_returns_a_typed_destination_refusal`. The
same-candidate inventory contained 1,419 names on macOS, 1,378 on Linux,
and 943 on Windows. The targeted run separately collected the added
Windows-only CA test. The review evidence maps omissions for native seats,
permissions, storage, process handling, and service management.

The PostgreSQL name filter matched 59 tests on Linux and macOS.
`postgres_ledger_connection_refusal_is_retry_safe` passed in the regular
suite, and the 58 ignored cases passed in the PostgreSQL suite after xtask
verified the selection against Nextest's inventory. Both runs used
PostgreSQL 19.0 with 22 disposable databases each and SCRAM authentication.

| Platform | Revision | Command | Target preflight | Regular suite | PostgreSQL suite | Exit |
| --- | --- | --- | --- | --- | --- | --- |
| macOS | `d13ed084` | `mise exec -- cargo xtask check --postgres` | 1 passed | 1,344 passed, 75 skipped | 58 passed | 0 |
| Linux | `d13ed084` | `mise exec -- cargo xtask check --postgres` | 1 passed | 1,306 passed, 72 skipped | 58 passed | 0 |
