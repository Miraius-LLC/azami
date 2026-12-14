# Tasks

Design only: every checkbox is future implementation work, not a completed test.

## 1. Installation identity and preserved configuration

- [ ] 1.1 Derive repeated installation plans from the locked owned manifest, retaining omitted settings and rejecting explicit conflicts; verify saved Herdr/PATH/configuration/working-directory fixtures and concurrent installer tests.
- [ ] 1.2 Add backward-readable startup content/process identity and versioned transition records; verify old records, unknown identity, same-version rebuilds, executable replacement races, and unsupported record versions.
- [ ] 1.3 Document selected versus invoking executable behavior and preserved configuration in the Worker service guide; verify examples against clap and unchanged-install tests.

## 2. Safe local activation

- [ ] 2.1 Add authenticated versioned local prepare/commit/cancel/status control alongside receipt handling; verify wrong UID/instance, old Worker, expired acknowledgements, and old receipt message compatibility.
- [ ] 2.2 Integrate atomic admission pause and bounded drain with existing delivery/input gates; verify active native input, queued offers, recovery checks, delayed outcomes, and busy cancellation without replay or Herdr fallback.
- [ ] 2.3 Provide durable receipt/correlation handoff across the socket gap; verify hooks during exit/start, interrupted spool writes, duplicate replay, invalid evidence, and preserved task/member association.
- [ ] 2.4 Implement installer reconciliation and single replacement startup for macOS and Linux service adapters; verify installer death before/after commit, lost commit response, concurrent installs, startup failure, and unchanged service settings.
- [ ] 2.5 Add deterministic commit-versus-expiry and admission-versus-prepare tests; verify exactly one state transition and no second Worker or interrupted input.
- [ ] 2.6 Expose typed failure classification and selected/running/transition status; verify JSON codes, retry safety, next commands, and human output for busy, unknown, unsupported, conflict, and startup failure. Document the bounded wait and deliberate older-baseline transition.

## 3. Hook convergence and skill preservation

- [ ] 3.1 Converge verified owned hook commands through stable executable entries while retaining omitted provider arguments; verify Homebrew-style symlink replacement, direct relocation, spaces in paths, edited entries, and unrelated settings.
- [ ] 3.2 Retain independent skill installation semantics; verify Worker/hook convergence does not write skills and explicit skill installation still preserves edits and detects revision conflicts.
- [ ] 3.3 Document the separate package replacement and install workflow, Homebrew ownership, and stable-entry limits; verify documented command availability without adding an update verb or formula side effects.

## 4. Compatibility acceptance and release evidence

- [ ] 4.1 Add isolated exact-artifact P/N fixtures for all eight server/Worker/CLI combinations and both supported Worker platforms/providers; verify the harness records versions/digests and treats absent baseline or required coverage as ineligible.
- [ ] 4.2 Execute emitted commands unchanged, using first-stage candidate vocabulary, installed old/new hooks, and reports; verify actual task/member/delivery outcomes and reject parser-only or protocol-only success.
- [ ] 4.3 Exercise idle and active P-to-N activation, late receipts, saved configuration, same-version rebuilds, edited skills/hooks, and failed startup with isolated services; record pass/fail/skips and verify unsupported old activation blocks eligibility.
- [ ] 4.4 Add the automatic-update eligibility gate and evidence requirements to release documentation/checks without enabling acquisition; verify a deliberately incompatible command fixture and a skipped matrix row both block eligibility.

## 5. Integration verification

- [ ] 5.1 Reconcile service-autostart's identical-install wording with executable identity and retained ownership rules; verify there are no conflicting normative scenarios before archive.
- [ ] 5.2 Run strict OpenSpec validation and the workspace check after implementation; record failures and unavailable services explicitly, and regenerate/verify bindings if shared protocol types change.
- [ ] 5.3 Review the final diff and acceptance evidence against both delta specs; verify no downloader, server updater, public update verb, or user-environment test mutation was introduced.
