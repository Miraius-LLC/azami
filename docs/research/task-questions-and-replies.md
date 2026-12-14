# Same-Task questions and answers: research only

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** This is the source investigation.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

Scope: read-only source inspection at `b132548`; no design or recommendation.
Observed local CLI: `0.0.3-dev`, commit `be4bf337a1d30f1bdb5103c5383885f5dc1cdda1`,
clean build inputs (`azami --version`). That binary is not the inspected checkout.
No fresh workflow, Herdr input, benchmark, build, or test was executed.

## Verified facts

- **What works today.** An assignee can submit a question/blocker as stdin to
  the historical Progress write for the selected Run, Member and Task, with `--kind progress`.
  Stdin is read once; empty input is rejected (`apps/cli/src/formation.rs:746`).
  The coordinator can wait with the wait command for the selected Run, coordinator and Task, with `--progress`, read the historical report reader with the same selectors, then
  resume waiting with `--progress --after` and the returned `next_cursor`.
  Wait returns on fresh progress or Result, not on a separate blocked state;
  the body must be read to distinguish a question from ordinary progress
  (`apps/cli/src/task_wait.rs:163`, `:199`, `:226`;
  `domain/formation/src/run.rs:31`). Existing Member guidance already says to
  report blockers and wait (`apps/cli/assets/skills/azami-member/SKILL.md:20`).
- **Where the round trip stops.** Installed `azami task --help` lists wait,
  create, close, cancel, reports, and help, but no reply/send operation;
  the source command tree agrees (`apps/cli/src/lib.rs:138`). A coordinator
  cannot report as the recipient: report authorization checks the assignee,
  and replay enforces it (`packages/application/src/authorization.rs:120`;
  `domain/formation/src/run.rs:1177`). The coordinator being the assignee of
  their own Task is not a reply route to another Member.
- **What is recorded/readable.** the historical report reader selects only that Task's
  `RecordReport` Events in ledger sequence order and loads their retained
  bodies (`packages/application/src/run_reads.rs:288`). Inbox projects Task
  issuance/handover/cancellation and Delivery notices, not a two-way report
  transcript (`:67`, `:245`, `:487`). Creating another Task sends its summary
  as a Message with a separate Delivery (`apps/server/src/run_commands.rs:440`,
  `:513`). The wire has Message ID/body, but this does not establish an exposed
  general-purpose send command (`packages/protocol/proto/azami/v1/formation.proto:406`).
- **Recreation costs.** Cancel plus create requires at least two mutation
  invocations, with the new create supplying recipient, summary, scope paths
  where needed, and acceptance (`apps/cli/src/formation.rs:630`). The new Task
  ID comes from its new command ID (`apps/server/src/run_commands.rs:455`).
  Earlier reports stay with the old Task; reading both histories requires
  separate Task reads, with pagination as needed. A cancelled Task cannot
  accept further reports (`domain/formation/src/run.rs:1177`, `:1205`).
- **Observed instance, not a frequency study.** During this investigation,
  progress reporting on the original proposal Task returned
  `task_already_closed`, exit 5; inbox showed it cancelled and replaced by this
  research Task. This replacement changed scope deliberately, so it is not
  evidence that a reply alone required cancellation. The coordinator described
  repeated answer-only recreations today, but supplied no count, denominator,
  elapsed times, or preserved sample set. Frequency and labor time are unmeasured;
  the two-invocation minimum above is code-derived, not timed.

## Inferences and alternatives for review (not tested)

- **Direct pane input.** Writing via Herdr or an existing conversation can convey
  an answer while keeping the Task open, but bypasses Azami's recorded body,
  command identity, Delivery admission/frame and Receipt correlation. It cannot
  itself establish Azami delivery evidence or appear in task reports/inbox.
  Runtime transcripts may retain it; this was not inspected. See the normal
  envelope path (`apps/worker/src/delivery.rs:990`) and reconciliation contract
  (`openspec/changes/add-message-delivery/specs/message-delivery/spec.md:201`).
- **Scope risk.** Task summary, allowed paths and acceptance are explicit fields
  (`domain/formation/src/lib.rs:37`). Additional prose could be mistaken for new
  authority even if those fields never change. A clarification of an existing
  criterion and “also edit another area” have different effects; text alone
  cannot reliably enforce the distinction. No rate of such mistakes was measured.
  Existing guidance requires reporting scope expansion instead of doing it
  (`apps/cli/assets/skills/azami-member/SKILL.md:16`).
- **Without a new feature.** Questions and Results remain durable under one Task;
  answers require an external conversation, separately created work, or a pause.
  A recipient could quote an externally received answer in progress to preserve
  context, but that is the recipient's report, not authenticated coordinator
  authorship or Delivery evidence. A small clarification Task avoids cancellation
  but still introduces another ID and acceptance lifecycle.
- **Lower-change options.** Documentation/help can teach blocker-first progress,
  wait/read/resume, and explicit escalation through the current conversation;
  clearer help or command-copy guidance can reduce typing. These do not add an
  authenticated same-Task return channel. Measuring answer-only cases separately
  from real scope changes, including command counts, delay and lost context,
  would distinguish that remaining gap from discoverability friction.
