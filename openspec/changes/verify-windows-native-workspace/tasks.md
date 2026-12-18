# Tasks

## 1. Isolate Unix protected storage and refuse unsupported operations

- [x] 1.1 Confine Unix handles, dependencies, and file operations to the existing storage boundary. At config entry points, return the typed refusal before protected backend access, including Keyring read/write fallback and direct Worker file access.
- [x] 1.2 Apply the refusal after Clap parsing and before terminal checks, input, locks, or any RPC on reachable protected operations. Preserve the type through Operator credential resolution and private CA lookup. Keep explicit credential precedence, the noninteractive missing diagnosis, and the existing setup routing. Route both output modes through one failure classification and add its row to the `docs/conventions/cli.md` failure table.
- [ ] 1.3 Complete this stage when the workspace builds with MSVC and the CLI starts. Use a recording Server stub and both clean and seeded profiles. Verify Clap still rejects malformed arguments first, a valid protected operation fails before reading stdin or opening a connection, and no local state changes. Cover absent, present, broken, and unreadable matching CA slots and both explicit and missing noninteractive credential paths. Retain Linux/macOS storage and enrollment assertions.

Expected changes span about 8–12 implementation and test files around `packages/config`, `apps/cli/src/{formation,failure*}`, and `apps/azami/src/{main,code_enrollment,setup,worker_trust}`.

## 2. Keep shared tests in the Windows inventory

- [ ] 2.1 Separate native fixtures from portable assertions in the CLI, shared-entry, Worker/receipt, and protected-storage tests. Reuse the RPC proxy, Server, and `WorkerHost` fakes. Use system temporary roots and portable child fixtures where the contract has no Unix dependency.
- [ ] 2.2 Exercise CLI argument, diagnostic and stateless RPC paths and shared Ledger cases on native Windows. Use the representative SQLite reopen and real `azami.exe` subprocess case in the design, including one path argument, the fixture RPC, stderr, and exit status. Keep real Unix socket, PTY, signal, UID/mode, socket-length, and service-manager assertions on supported platforms.
- [ ] 2.3 Complete this stage when each shared scenario from a factored test remains present in the native inventory, SQLite and PostgreSQL exercise shared Ledger behavior, and the supported-OS tests retain their original native assertions. Verify that renamed or moved PostgreSQL tests still match the existing selector and that dedicated cases retain isolated database targets.

Expected changes span about 8–14 files, mostly existing test modules and fixture helpers under `apps/azami/tests`, `packages/config/tests`, and the relevant Worker/client/storage tests. Some files overlap stage 1.

## 3. Run the existing workspace check with Bun

- [ ] 3.1 Point the Rust OpenSpec check at the single Bun TS entry and pass `validate --all --strict` from xtask. Use sh only to exec the shared entry. Verify caller cwd and exact argv passthrough, both CI pin overrides, exact-version reuse, invalid pin 2, missing tools 127, and stdout/stderr and exit propagation through the existing harness. Include an invocation other than `validate --all --strict` so the documented forwarder use stays covered.
- [ ] 3.2 Complete this stage when both entry points read the same pin and return equivalent results. Keep the existing PostgreSQL preflight and test-selection comparison and the Unix hooks, resolver, and CI paths.

Expected changes span about 3–5 files under `xtask` and `.config`. The separate release fixture migration must be available for stage 4 and has its own implementation and review.

## 4. Record native Windows and supported-OS verification

- [ ] 4.1 Use a local Git checkout of the same candidate SHA with its history on native Windows. Use the MSVC and PostgreSQL 19 prerequisites in the design. Record the MSVC host and effective target, native startup of the built artifact, and results of the regular and PostgreSQL workspace checks. Take the PostgreSQL connection inputs from the existing preflight and development guide.
- [ ] 4.2 Run the relevant Linux/macOS checks. Compare same-profile Nextest inventories by binary ID and test name for parent to candidate on Linux/macOS and candidate Unix to Windows. In the review task result, record old-to-new names for moved tests and the native-only justification for any omitted case. Record the candidate, check outcomes, and skips alongside the boundary evidence, and describe the scope in the development guide while keeping the current release platforms.
- [ ] 4.3 Complete this stage when the native check and PostgreSQL runs pass with the separate release fixture migration present, the supported OS checks pass, and evidence names the passing command or test for each Windows boundary in the design. Use public-safe evidence with no machine names, credentials, URLs containing secrets, or private paths.

Expected changes span about 1–2 documentation and evidence files. No Windows release job or runner configuration is required for this stage.
