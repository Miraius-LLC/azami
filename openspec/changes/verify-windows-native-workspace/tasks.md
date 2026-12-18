# Tasks

## 1. Isolate Unix protected storage and refuse unsupported operations

- [ ] 1.1 Confine Unix handles, dependencies, and file operations to the existing storage boundary. Return a typed unsupported state from the Windows paths without calling the Keyring fallback or creating a second store.
- [ ] 1.2 Wire the refusal before side effects through operator save/forget, login and resume, both join routes, Worker recovery and saved credentials, setup registration, and private CA import/lookup. Keep explicit invocation credentials and public-root TLS usable on stateless paths. Add one CLI classification and localized guidance.
- [ ] 1.3 Complete this stage when the workspace builds with MSVC and the CLI starts. Exercise the Windows refusal with isolated clean and seeded profiles and a recording Server stub. Check the exit/status JSON and terminal messages, unchanged files and directories, and absence of enrollment mutations. Retain Linux/macOS storage and enrollment assertions.

Expected changes span about 8–12 implementation and test files around `packages/config`, `apps/cli/src/{formation,failure*}`, and `apps/azami/src/{main,code_enrollment,setup,worker_trust}`.

## 2. Keep shared tests in the Windows inventory

- [ ] 2.1 Separate native fixtures from portable assertions in the CLI, shared-entry, Worker/receipt, and protected-storage tests. Reuse the RPC proxy, Server, and `WorkerHost` fakes. Use system temporary roots and portable child fixtures where the contract has no Unix dependency.
- [ ] 2.2 Exercise CLI argument, diagnostic and stateless RPC paths and shared Ledger cases on native Windows. Run the existing file-backed SQLite case under the Windows path described in the design and check it after reopening. Keep real Unix socket, PTY, signal, UID/mode, socket-length, and service-manager assertions on supported platforms.
- [ ] 2.3 Complete this stage when each shared scenario from a factored test remains present in the native inventory, SQLite and PostgreSQL exercise shared Ledger behavior, and the supported-OS tests retain their original native assertions. Verify that renamed or moved PostgreSQL tests still match the existing selector and that dedicated cases retain isolated database targets.

Expected changes span about 8–14 files, mostly existing test modules and fixture helpers under `apps/azami/tests`, `packages/config/tests`, and the relevant Worker/client/storage tests. Some files overlap stage 1.

## 3. Run the existing workspace check with Bun

- [ ] 3.1 Point the Rust OpenSpec check at Bun with explicit arguments. Maintain one portable validator entry and keep the existing sh command as a forwarding entry. Test invalid pin, pinned fallback, exact-version reuse, strict arguments, output channels, and failure propagation using the existing check harness, including a launch path with spaces.
- [ ] 3.2 Complete this stage when both entry points read the same pin and return equivalent results. Keep the existing PostgreSQL preflight and test-selection comparison and the Unix hooks, resolver, and CI paths.

Expected changes span about 3–5 files under `xtask` and `.config`. The separate release fixture migration must be available for stage 4 and has its own implementation and review.

## 4. Record native Windows and supported-OS verification

- [ ] 4.1 Use the same candidate on native Windows with the MSVC and PostgreSQL 19 prerequisites in the design. Record workspace build, CLI startup, `mise exec -- cargo xtask check`, and `mise exec -- cargo xtask check --postgres`. Take the PostgreSQL connection inputs from the existing preflight and development guide.
- [ ] 4.2 Run the relevant Linux/macOS checks and record the candidate, target, exit status, skips and their platform reasons, and the checks that preserve each shared or native contract. Record evidence in this change and describe the Windows verification scope in the development guide while keeping the current release platforms.
- [ ] 4.3 Complete this stage when the native check and PostgreSQL runs pass with the separate release fixture migration present, the supported OS checks pass, and evidence names the passing command or test for each Windows boundary in the design. Use public-safe evidence with no machine names, credentials, URLs containing secrets, or private paths.

Expected changes span about 1–2 documentation and evidence files. No Windows release job or runner configuration is required for this stage.
