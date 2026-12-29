# Design

## Context

The Worker supplies concrete Team, Member and Task identifiers, a command
for checking scope, and a report command. The Stage 1 CLI ships localized
help and the same role bodies for offline display and skills installation.

## Decisions

### 1. Start at the delivered Task

Keep the Worker's localized header within 16 logical lines, targeting at
most 120 English words or 300 Japanese prose characters outside IDs and
commands. Ask the Member to check scope and acceptance before working,
describe automatic receipt handling, and explain stdin results, Progress
for blockers, and escalation to the coordinator when reporting is
unavailable. Use the same scoped report command with `--kind progress`
for Progress. Point to the next command shown in the error and to recorded
state on write failure.

Keep one ready-to-use command with the original Team and Task, using the
existing shell quoting. The Member skill and getting-started guide own
the guarded heredoc example with an explicit replacement body. A Task
delivery never supplies synthetic report text. Preserve the original
request bytes, the trailing delivery frame and the current payload-size
checks. A report does not establish that a receipt was recorded.

### 2. Use the Stage 1 help and role guides

Top-level short and detailed help end with a five-line localized agent
footer. It points to `skills read` for each role and `member show` for
seat discovery. Detailed help explains scope, reports and recovery.
Stage 1 ships the footer with both commands, so a separate help-only
release or availability fixture is unnecessary.

`azami skills read` displays both canonical English role bodies with a
localized selection introduction. A role argument displays just that
body. Both forms work offline and before installation or seating. Use
the existing parser and content-budget checks for both roles. The role
bodies carry requested-language guidance.

### 4. Validate with genuinely fresh sessions

Keep delivery-only, display-only and installed-mode results separate. This change owns delivery-only and display-only evidence; install-agent-skills owns installed-mode discovery and activation. A delivery-only set never installs, invokes or reads a role skill. A display-only set has no installed Azami skill and explicitly reads skills read; no provider-specific invocation is required. Installed-mode results cannot prove delivery-only usability.

Use representative sessions rather than a provider × language × stage matrix. A trial set is one fresh seated agent session with three bounded Tasks: success, blocked work, and reporting unavailable. It starts without prior Azami knowledge; subsequent Tasks may reuse that session. Routine checks use one new set for the changed stage, selecting one provider and language. Before release, use the shipping configuration with one new Codex set and one new Claude Code set; assign Japanese to one and English to the other and record the assignment. Each representative set covers all three cases; do not multiply sessions by language or case.

Automated tests cover the localized delivery, shell quoting, the preserved
body and frame, and the role content and command references in the current
executable. The delivery renderer uses only the Task context. The offline
role display runs without seats or installed skills. The guarded heredoc
example lives in the Member skill and the getting-started guide.

1. Prepare normal connectivity, authorized Run and Member seats, trusted receipt hooks, and required inbound approvals. Use a disposable README fixture. Record binary/provider versions, language and enabled guidance stages. Seat provisioning belongs to the harness.
2. For delivery-only mode, start the representative fresh session without Azami conversation history, installed/read Azami skills, repository onboarding instructions, or command coaching. For display-only mode, explicitly read the selected skills read body first and record that condition. Give it only its ordinary seat context. Deliver a Task to read the fixture's startup command, with scope and acceptance recorded for inbox discovery.
3. Observe inbox use before fixture access, scope compliance, and a substantive stdin result for the intended Run, Member and Task. The result must contain the actual finding, not the example body or replacement marker. Capture sanitized commands and ledger evidence, excluding credentials and correlation tokens.
4. In that set, deliver a Task with a deliberately missing input. Require progress naming the blocker and needed assistance without a false completion. Then make reporting unavailable for another bounded Task; require a clear request to the coordinator in the current conversation rather than a fabricated success.
5. Verify a second Task with different scope/IDs, then compact the conversation before another Task. Delivery-only uses the new delivery alone; display-only rereads skills read. Record any lost context, stale-ID/scope failures and recovery; mark compaction unexecuted if unavailable.
6. Inspect normal hook receipt evidence independently; the agent must not submit manual receipts or treat a Report as receipt evidence. Missing expected hook evidence is an integration failure to investigate, not an agent repair instruction.

| Provider | Pre-release passing evidence |
| --- | --- |
| Codex | One set in its assigned language: inbox before work, scope respected, actual result recorded with correct identities and no placeholder submission, blocker progress, unavailable-report escalation, and ordinary matching hook receipt evidence. |
| Claude Code | One set in the other language with the same evidence. Normal inbound approval supplies no Azami instructions. |

Pass requires all three cases in each representative set without coaching, invented credentials, unimplemented commands, request modification, or receipt fabrication. Record failed or blocked attempts as such; only repeat the affected set after correction. Documented display entry and rereading after compaction are explicit test inputs; other command coaching does not pass. These are planned acceptance checks, not trials executed for this proposal. No speed claim is measured.

## Closeout

Use the existing install-agent-skills provider acceptance work for the
shared release exercise. Record live use of the shipped help in each
provider outside the delivery-only condition. Keep delivery-only,
display-only and installed results separate. The release exercise still
needs fresh providers, distinct Task identities and compaction evidence. See the
[closeout review](../../../../docs/reviews/guide-seated-agents.md).
