# Tasks

## 1. Prerequisites

## 2. Stage 1: Task delivery guidance

- [ ] 2.4 Run one fresh delivery-only set covering success, blockers, and unavailable reporting. Check actual findings, correct ledger results and ordinary receipt evidence. Retain failed and blocked attempts.

## 3. Stage 2: Agent help footer

## 4. Stage 3: Display-only guide

- [ ] 4.4 Run a fresh display-only set without installed Azami skills. Explicitly read `skills read` and record success, blocker, and unavailable-report behavior with actual report content.

## 5. Integration verification

- [ ] 5.0 Before release, run the shipping configuration with one new Codex set and one new Claude Code set, assigning Japanese to one and English to the other. In each set verify success with actual findings, blocker progress, unavailable-report escalation, and ordinary Receipt evidence. Record how each provider uses the shipped `azami --help` to find scope discovery, reporting, and the local role guides. Run the help check outside the delivery-only condition and record its result separately.

- [ ] 5.01 Keep delivery-only, display-only and installed-mode records separate. Verify second-Task scope/identity refresh and post-compaction behavior, with new delivery alone or explicit skills read rereading as appropriate. Record unavailable compaction as unexecuted; installed-mode success is not delivery-only evidence.

- [ ] 5.2 Run `mise exec -- .config/openspec-ci validate --all --strict` and `git diff --check`; verify the acceptance record distinguishes executed fresh-agent trials from planned or blocked trials before declaring this change complete.
