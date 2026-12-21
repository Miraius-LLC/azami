# Notify the coordinator when work stops progressing

## Stage 1: Unreported turn ends and stalled Task delivery

### Verified turn ending without a Report

Limit notices to the first qualifying turn end
since the latest committed Progress or Result for the same Team and Task.
Before the first Report, allow at most one qualifying turn-end notice.

#### Context

| Signal at the inspected baseline | What it establishes |
| --- | --- |
| Hook registration and intake | Azami registers `UserPromptSubmit` and Claude's clear hooks. The parser rejects `Stop`. The prompt hook establishes input or a receipt; it supplies neither a completed turn nor a wait reason. [Installer](../../../apps/cli/src/hook_settings.rs#L337-L362), [parser](../../../apps/cli/src/lib.rs#L1451-L1518), [forwarding](../../../apps/azami/src/main.rs#L151-L192). |
| Live Worker observation | Herdr's optional `agent_status` flows through the Worker as activity. It has no turn identity, Report boundary, human response, or detached process state. Existing hook peer checks can bind input to a caller; a session ID alone cannot do that. [Adapter](../../../plugins/herdr/src/observation.rs#L934-L952), [projection](../../../apps/worker/src/host.rs#L330-L346), [hook peer](../../../apps/worker/src/delivery.rs#L6495-L6501). |
| Provider turn signals | Claude Code's `Stop` marks a main response reaching its stopping hooks. Documented payloads can describe running background tasks or scheduled wakeups. Codex's `Stop` carries a turn ID. Both can be followed by hook-driven continuation. Codex App Server's final turn status and pending input requests are separate signals. Azami's hook path currently consumes neither provider's `Stop` nor Codex App Server's turn-completed stream. [Claude hooks](https://code.claude.com/docs/en/hooks#stop), [Codex hooks](https://learn.chatgpt.com/docs/hooks#stop), [Codex turn events](https://learn.chatgpt.com/docs/app-server). |
| Committed work and Reports | The Ledger owns open Task, assignee and Report facts. It does not record which provider turn produced a Report. [Task projection](../../../domain/formation/src/run.rs#L683-L699), [Report write](../../../packages/storage/src/ledger/member_entry.rs#L487-L515). |

A structured open approval or input request can establish waiting where
the same attachment exposes that signal. Silence, `idle`, or a final
question in ordinary text cannot distinguish a wait for a person from a
normal turn ending. Runtime-reported background work is useful positive
evidence. A build launched outside that runtime may be invisible.

#### Decisions

1. Extend the existing local hook ingress with start and end evidence only.
   Forward identifiers and structured flags, omitting prompt, transcript,
   tool arguments and assistant text. Reuse same-user peer and native
   attachment checks at both edges. Support Codex by attachment and
   `turn_id`. For Claude, correlate a synchronous, verified prompt and
   end on the same attachment with one in-flight start. Enable that path
   only for versions whose hook ordering can be demonstrated. Reject
   ambiguous, late, interrupted or continued turns where the available
   signals identify them. Never replay a Claude end against a later start.
2. On the start edge, capture a Server Ledger watermark before the hook
   releases the turn. Keep one bounded, in-memory candidate per eligible
   attachment with a single open Task, anchored to the Member's placement,
   Task assignment and Worker generation. Missing, overlapping or late
   start evidence yields no notice. Clear the candidate on turn completion,
   replacement, or connection loss. The hook has a bounded best-effort
   budget and always lets the agent proceed. There is no idle timer.
3. At the end edge, suppress the notice when a current structured wait,
   background job, or scheduled continuation is known. Under the existing
   Ledger writer, recheck eligibility, the same assignment and placement,
   the active Team and its current coordinator. Check committed Progress
   and Result Events for this Member and Task after the start watermark
   through the write decision. A Report committed before the decision
   suppresses the notice, including a Report from a parallel process on
   the same seat. An earlier turn's Report does not suppress it.
4. Record an ordinary one-line Message with a Server-derived Command ID
   keyed by the Team, Task and latest committed Report, or the absence of
   a Report. Verify the original turn evidence and current placement.
   Bind the source to the verified Member, clearly label the text as
   automatic, and allow only the Server-generated line and same-Team
   coordinator destination. Reuse the Message commit, retention and
   direct dispatch. Duplicate evidence or a lost acknowledgement reuses
   the original record. A notice-triggered turn cannot generate another
   such notice. Recognize it from the recorded delivery identity.
   Existing direct handoff evidence governs retries. [Message writer](../../../packages/storage/src/ledger/messages.rs#L1034-L1074), [queue schema](../../../packages/storage/migrations/sqlite/0020_direct_delivery.sql#L60-L72), [direct dispatch](../../../apps/server/src/workers/direct_delivery.rs#L164-L205).

Example line: “Azami · member-6 · task:build · 14:03 UTC — turn end
observed, with no new Report. The reason is unknown.” A delayed delivery
still describes the observed time. This gives the coordinator a fact
they can act on while allowing for a detached build, a question in chat,
or another provider hook continuing the turn.

#### Alternatives considered

- Derive a stop from `working` → `idle` or from a disappeared window.
  These signals cannot tie a Report to a turn or distinguish reader
  loss, active background work and pending input.
- Inspect transcripts, process trees, or idle windows periodically.
  That expands data access and cost without reliably discovering why a
  turn ended, especially for detached or remote work.

#### Compatibility

Use the existing direct Message route once a provider can prove the native
attachment and deliver to the coordinator without Herdr. The inspected
baseline still constructs its terminal host through Herdr
([Worker setup](../../../apps/azami/src/main.rs#L2745-L2756)). Enable the
notice only on configurations that pass the native acceptance cases.
An unsupported peer continues normal hook receipts and Message handling.
The existing Message record provides durable deduplication for notices
that committed. Process loss before that decision can lose the signal.
No new Ledger Event, Delivery state, table, or migration is needed.

### Stalled Task delivery

The last displayed recovery time describes when a read-only check becomes
eligible. It does not establish that a check ran or that input reached the
agent. Use the existing recovery owner and its deadline to detect a missed
check, including when the Worker subscription stops being polled. Arm a
Server-side wake for the earliest outstanding check on the Node when the
recovery owner publishes the schedule. Allow the existing check-response
budget after the scheduled time. At that point, compare the same delivery
head and check identity with current evidence. A current check, new
readiness outcome, handoff, cancellation, or replacement supersedes the
old deadline. Leave normal capacity backoff and uncertain input recovery
unchanged. Reconstruct the wake when ordinary recovery rebuilds the
schedule after restart. This does not poll agent windows.

If the same delivery has made no progress after that budget, use the
existing delivery-failure Message writer and dispatcher. Identify the
Task, assignee and missed check time. Key the notification by the original
Delivery intent, so another attempt, another overdue time or a retried
write cannot create another notice for the same intent. Confirm the open
Task, current head and coordinator at the write decision. This notice
does not authorize another input or ask the sender to recreate the Task.

## Stage 2: Notify on confirmed window loss

Use the existing window-loss implementation and its verification.

Compare complete window layouts within the same continuous Worker view.
Herdr emits updates before removals, and the Worker sends an existing
snapshot report after the last delta of a layout change. A single delta
can describe part of a move or reuse a pane number. Ordinary activity
changes do not need a layout snapshot.

Compare the observed layouts against one read of the Node's occupied
windows. If a pane has no window ID, retain missing windows with seats
until all panes are identified. Clearing continuity discards candidates.
An initial snapshot, a snapshot that restores continuity, and a Worker
or Server replacement establish a baseline. A Worker that reports only
deltas cannot confirm a disappearance until it supplies a complete
snapshot.

Only a placement that still owns the disappeared window and has open
Tasks qualifies. Recheck its placement and the active Team as part of the
existing Message write, and give the notice a stable identity for that
placement and window. Record and dispatch notices after the observation
response and its normal conversation and delivery handling. Send the notice
to the current coordinator using the existing direct Message path and the Team language. Include the Member,
the number of remaining Tasks, the first five and how many others remain,
and the existing rebind command. The notice describes
the missing window. The work and its process may continue elsewhere.
A queued notice keeps its original recipient if the coordinator changes before delivery.

A rebind, vacate, or Team end already committed at the notice decision
makes the old placement ineligible. A planned close followed by a rebind
and an accidental close have the same evidence before rebind. Record the
notice immediately if the placement still qualifies at the write decision.
The rebind command in the notice helps the coordinator recover either case.

## Follow-up: unverified coordinator seat

A recorded Report and a recorded Message remain available even when the
coordinator's placement cannot be verified. After recording either, use
the existing direct-dispatch decision for that recipient. If it identifies
the current coordinator but has no verified route, preserve the original
delivery and show its waiting reason to the author in the existing result
or history view. Never treat lack of a verified route as evidence that
input failed after admission. Include unresolved outcomes in the
existing exact-ID lookup.

Keep blocked items in the existing durable queue. When current seat
evidence becomes available, wake that queue and hand off the original
items using their existing identities. While blocked, a single direct
notice per unverifiable placement may be recorded for the coordinator
and held by that same queue. It names the waiting work without copying
bodies. Suppress it if all affected work already reached a successor,
and never create a notice about a notice. No unverified destination,
alternate recipient or external channel is used.

These notices obey [ADR 0018](../../../docs/adr/0018-keep-azami-independent-of-host-plugins.md).
The decision, kept records, and native delivery belong to Azami. A host
plugin may supply observations through the existing optional contract.
