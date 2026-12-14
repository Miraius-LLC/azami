# Tasks

## 1. Prerequisites

- [ ] 1.1 Confirm `rename-assignment-to-task` and `organize-cli-by-noun` are integrated; verify the installed CLI exposes `task`, `run status`, and `report --task`. Check whether `member current` is available and omit references until it is.

## 2. Stage 1: Task delivery guidance

- [ ] 2.1 Update Worker delivery guidance and English/Japanese locales using the design's complete examples; verify scoped IDs, shell quoting, quoted stdin examples with a do-not-run-unchanged warning and a clearly marked replacement body, result/progress distinction, blocker assistance, and unavailable-report fallback in focused rendering tests.
- [ ] 2.2 Use automated tests to verify the prefix has at most 16 logical lines and review the prose targets in both languages; cover preserved original body/frame, token-like request text, control characters in IDs, and existing envelope size rejection without truncating requests.
- [ ] 2.3 Update agent integration documentation for the delivered workflow; verify it does not require help changes, `skills show`, manual receipts, or installation beyond existing seat setup.
- [ ] 2.4 Run one new representative agent set for this changed stage, covering success, blockers and unavailable reporting; verify actual findings rather than example-body submission, correct ledger results and unchanged receipt evidence. Retain failed/blocked attempts; test absence of stages 2/3 automatically.

## 3. Stage 2: Agent help footer

- [ ] 3.1 Add the localized final help section through the existing clap help rendering; verify its six-line bound, position, available-command references, and absence of `skills show` when stage 3 is absent.
- [ ] 3.2 Document the help entry point and verify examples against the binary; use one new representative agent set for this changed stage and record the three cases; verify stage 3 absence through automated rendering tests.

## 4. Stage 3: Display-only guide

- [ ] 4.1 Integrate the skills show action and canonical role assets owned by install-agent-skills in the same candidate; verify stdout, exit zero, localized headings, English body equality, offline operation and no installation/seat requirement. Do not duplicate display implementation here.
- [ ] 4.2 Verify the two role budgets and examples with the installed command definitions; document requested-language responses and distinguish display from installation and MCP setup.
- [ ] 4.3 Add the help pointer only alongside the available display action; verify direct `skills show` works without stage 2 and that help never advertises it in a binary lacking it.
- [ ] 4.4 Use one new display-only representative set with no installed Azami skills, explicitly reading skills show, and record success, blocker and unavailable-report behavior; reject unchanged example submissions. Verify length, display, quoting and optional help integration automatically.

## 5. Integration verification

- [ ] 5.0 Before release, run the shipping configuration with one new Codex set and one new Claude Code set, assigning Japanese to one and English to the other. In each set verify success with actual findings (no example body), blocker progress, unavailable-report escalation and ordinary receipt evidence; record the assignment and outcomes without expanding to every stage/language combination.

- [ ] 5.01 Keep delivery-only, display-only and installed-mode records separate. Verify second-Task scope/identity refresh and post-compaction behavior, with new delivery alone or explicit skills show rereading as appropriate. Record unavailable compaction as unexecuted; installed-mode success is not delivery-only evidence.

- [ ] 5.1 Review the final diff for preserved request bytes, delivery frame and receipt semantics, unchanged error contracts, and no premature command advertisement; run the relevant integration checks and required workspace check, recording actual failures and skips.
- [ ] 5.2 Run `mise exec -- .config/openspec-ci validate --all --strict` and `git diff --check`; verify the acceptance record distinguishes executed fresh-agent trials from planned or blocked trials before declaring this change complete.
