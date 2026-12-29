# Seated-agent guidance closeout review

Reviewed develop at `b92e5a9` against the original 15
[guide-seated-agents tasks](../../openspec/changes/archive/2026-12-29-guide-seated-agents/tasks.md).
Keep the change open for representative provider acceptance. Stage 1 ships
the help and display surfaces together. This review adds the guidance that
a recipient still needs when given only the delivered Task.

| Original task | Assessment at review | Evidence and disposition |
| --- | --- | --- |
| 1.1 | Already met | The executable uses `task write TASK`, `task list`, `team show`, and `member show`. These are the Stage 1 forms. [CLI conventions](../conventions/cli.md#command-surface) |
| 2.1 | Still needed, implemented here | The three-line header identified the recipient and commands. The new localized lines explain scope-first work, receipt handling, actual stdin results, blockers, and unavailable reporting. The complete guarded heredoc lives in the Member skill and getting-started guide. [Delivery renderer](../../apps/worker/src/delivery.rs) |
| 2.2 | Still needed, implemented here | The bilingual rendering fixture checks the six-line header, quoted observable IDs, exact request bytes and trailing frame with a marker-like body. Existing queue payload-size bounds still apply. [Worker fixtures](../../apps/worker/src/delivery.rs) |
| 2.3 | Still needed, implemented here | Existing guides explain reporting and optional skills. A new short entry documents what to do from a delivered Task and links to the existing stdin example. [Agent integration](../architecture/agent-and-shell-integration.md#start-from-a-delivered-task) |
| 2.4 | Still needed | Run a fresh delivery-only set with success, a blocker and unavailable reporting. The shell and provider fixtures are automated evidence. |
| 3.1 | Already met | Localized short and long root help end with a five-line agent footer. Detailed help covers scope and reporting. [Help renderer](../../apps/cli/src/help.rs) |
| 3.2 | No longer needed as a separate stage | The same executable exposes help and role display. The help comparisons measured discoverability. Use the shared release sets for live workflow evidence. [Help discovery record](../experiments/cli/startup/help-discovery-trial.md) |
| 4.1 | Already met | `skills show` loads bundled role bodies before any setup. The existing executable test verifies single-role display with an empty home. This review extends it to both canonical bodies and the Japanese introduction. [Skills executable tests](../../apps/azami/tests/skills.rs) |
| 4.2 | Already met | The two role bodies have language guidance. The asset tests check the 350–550 word and 90-line limits and parse examples with the current clap definitions. [Skill tests](../../apps/cli/src/skills/tests.rs), [Bundled roles](../architecture/agent-and-shell-integration.md#bundled-role-skills) |
| 4.3 | No longer needed as a separate stage | The footer points to the same CLI's built-in role display. A binary supporting only the footer was a proposed rollout step. [Help renderer](../../apps/cli/src/help.rs), [Skills display](../../apps/cli/src/skills.rs) |
| 4.4 | Still needed | Run display-only with no installed Azami skills, explicitly reading the displayed role. Check actual results, blocker progress, and reporting failure. |
| 5.0 | Still needed | Run the representative release exercise once per provider, splitting English and Japanese. Record ordinary Receipt evidence and live use of the shipped help for both providers. Keep the help check separate from the delivery-only condition. |
| 5.01 | Still needed | Record delivery-only, display-only and installed-mode results separately, including fresh IDs for a second Task and compaction. Reuse the existing install-agent-skills acceptance plan. [Skills acceptance](../../openspec/changes/archive/2026-12-29-install-agent-skills/tasks.md) |
| 5.1 | Still needed, addressed in this review | Review the guidance diff and run the focused and workspace checks. Actual checks appear below. |
| 5.2 | Still needed at closeout | Run strict OpenSpec and diff checks on the candidate and reconcile the recorded provider evidence before archiving. |

The old guide worktree contains one untracked OpenSpec directory with five
files. Its metadata matches the tracked copy. The other four files describe
an older plan using `azami --skill`, `inbox`, `report`, and `member current`.
The tracked copy already carries the substantive intent with the newer
role-display entry point. There is no implementation or observed provider
result to carry forward from the untracked copy.

## Verification

The rendering tests check the six-line header and verify the original
Message body separately. The Codex queue limit applies to the complete
rendered payload, including the guidance and Delivery frame. The
additional guidance leaves fewer bytes available for the request body
at the same limit. A request that is already near the limit may now be
deferred as too large. [Codex queue size check](../../apps/worker/src/delivery.rs#L979)

The initial shared-slot macOS run passed 48 Delivery tests, 14 skills unit tests,
and three executable skills tests. `mise run check` exited 0. Nextest
passed 869 tests and skipped 39. Strict OpenSpec validation passed all
54 items after shortening the requirement flagged by the first focused
validation. `git diff --check` passed. The known Linux SHA failure was
outside this macOS run. Fresh-provider and compaction trials remain
unexecuted.

The review follow-up passed the bilingual rendering test and the seated
SQLite CLI smoke test in the shared slot. The corresponding PostgreSQL
smoke test was ignored. Strict validation of this OpenSpec change passed.

## Acceptance record review

At `df1dc50a5`, the macOS and Linux workspace suites passed
`isolated_cli_lifecycle_and_offline_display` and the bundled-command
parsing tests. These run the executable against an isolated home, check
both languages and leave the home empty during offline display. The
recorded SQLite CLI smoke also used fixtures. The fresh delivery-only
and display-only sets, the release checks with each real provider and
the second-Task and post-compaction checks remain open. Keep planned or
blocked attempts in the separate provider records when those sets run.
