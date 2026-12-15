# Tasks

## 1. Prerequisites

- [x] 1.1 Verify the Stage 1 forms `task list`, `task write --task`, `team show`, and `member show`.

## 2. Stage 1: Task delivery guidance

- [x] 2.1 Update the delivered English/Japanese guidance for stdin results, blocker progress, uncertain writes, and reporting unavailable. Preserve the concrete commands and keep the guarded heredoc example in the Member skill and getting-started guide.
- [x] 2.2 Verify both six-line prefixes, shell quoting of control characters and quoted IDs, preserved request bytes and frame, and the complete delivery payload-size limit.
- [x] 2.3 Document the delivered workflow starting from a verified seat.
- [ ] 2.4 Run one fresh delivery-only set covering success, blockers, and unavailable reporting. Check actual findings, correct ledger results and ordinary receipt evidence. Retain failed and blocked attempts.

## 3. Stage 2: Agent help footer

- [x] 3.1 Use the existing localized five-line agent footer and detailed Task help in the Stage 1 CLI.
- [x] 3.2 Document the current help entry point and cover command availability in the Stage 1 executable tests. Include live help use in the shared release acceptance.

## 4. Stage 3: Display-only guide

- [x] 4.1 Use the installed CLI's offline `skills show` action and the canonical English bodies from install-agent-skills. Check the localized introduction and both bodies with no seat or installation.
- [x] 4.2 Check role budgets and required example syntax through the existing parser and asset tests. Document requested-language responses and separate display from installation and MCP setup.
- [x] 4.3 Verify the Stage 1 CLI exposes the footer and the display action together. Direct display requires only the role argument when a single role is wanted.
- [ ] 4.4 Run a fresh display-only set without installed Azami skills. Explicitly read `skills show` and record success, blocker, and unavailable-report behavior with actual report content.

## 5. Integration verification

- [ ] 5.0 Before release, run the shipping configuration with one new Codex set and one new Claude Code set, assigning Japanese to one and English to the other. In each set verify success with actual findings, blocker progress, unavailable-report escalation, and ordinary Receipt evidence. Record how each provider uses the shipped `azami --help` to find scope discovery, reporting, and the local role guides. Run the help check outside the delivery-only condition and record its result separately.

- [ ] 5.01 Keep delivery-only, display-only and installed-mode records separate. Verify second-Task scope/identity refresh and post-compaction behavior, with new delivery alone or explicit skills show rereading as appropriate. Record unavailable compaction as unexecuted; installed-mode success is not delivery-only evidence.

- [x] 5.1 Review the delivery and help contracts and run the focused and workspace checks. Record results in the [closeout review](../../../docs/reviews/guide-seated-agents.md#verification).
- [ ] 5.2 Run `mise exec -- .config/openspec-ci validate --all --strict` and `git diff --check`; verify the acceptance record distinguishes executed fresh-agent trials from planned or blocked trials before declaring this change complete.
