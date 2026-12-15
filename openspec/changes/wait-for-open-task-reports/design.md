## Context

Start implementation after the shared Execute snapshot and Message shared-entry
changes are on the integration branch. Build on the held-wait path, which has a
five-second hold, a Team-scoped Report notification, and a 16-target bound for
explicit batches. The prepared reader pins a verified Member and placement.

The current open Task list uses the Team projection's open predicate, followed
by inbox visibility. A coordinator sees the Team's open Tasks, including Tasks
issued before a coordinator change. Reuse the predicate in Application and
take authorship from the original `IssueTask.by`. A handover changes the
assignee and keeps the original issuer. The wait needs neither the inbox page
nor its delivery metadata.

## Goals / Non-Goals

- Let a coordinator follow reports for their own open work without rebuilding a
  Task ID list.
- Return the next Report and reuse the existing body, timeout, and recovery
  behavior.
- Keep inbox and Message waiting, persistent read markers, ledger migrations,
  and a general history reader outside this change.

## Decisions

### Use the enrolled seat and one Team

An omitted target list selects a typed open-issued mode on the existing
prepared wait path. Explicit empty IDs remain invalid. Resolve the Team
using the ordinary seat selector and pin its immutable ID, Member and
placement. Each snapshot checks current coordinator authority and Report
visibility. A verified regular Member gets the existing Team actor refusal
(`team_actor_required`, exit 6, retry unsafe) with an explanation that open
issued work requires the coordinator seat and `azami task wait --help` for
the explicit Task form. No Operator fallback. A replacement coordinator
sees only Tasks they issued and may explicitly name another readable Task.

### Reuse Report wakes and read one eligible match

Subscribe before the first authorized snapshot. On any committed Report
notification for that Team, re-read the current open set and matching Report
evidence with the same prepared reader. The explicit mode keeps its Task ID
notification filter. The open-issued mode watches Reports even when the open
set is empty. Issuing or closing a Task needs no wake of its own. A newly
issued Task's first Report wakes the reader. Use the same five-second
fallback, admission limit, cancellation, deadline, typed retry and drain path.
Release the transaction while waiting.

In the current shared snapshot, select the smallest Report sequence after the
cursor with the requested kind and a Task that is still open and was issued by
this Member. The same snapshot validates the placement and membership of the
Report in the eligible Task set. Keep the existing authorized body read for the
selected Task and exact Report position. Recheck open state, authority,
observation and retention before returning its body. If the Task closed or
was canceled while the seat is still authorized, read again from the same
cursor within the original deadline. Authority loss ends the invocation with
its typed refusal.

The dynamic request carries no list of Task IDs and returns at most one
Report, so 17 or more open Tasks can be considered in one selection without
raising the explicit batch limit or adding per-Task RPCs. A zero-Task
snapshot also uses the same wait and its original timeout.

### Continue after the last returned Report

Use a versioned open-issued cursor with one committed Report sequence plus
the selected Team ID, Member ID, mode and Report filter. Validate the scope
before selecting from the ledger. Without a cursor, existing eligible Reports
can match. The default matches Results. `--progress` includes both kinds.
Reject a cursor used with a different mode or filter. On empty reads, errors
and interruption, keep the last returned sequence. Advance only once the
selected Report and its authorized body or explicit body availability outcome
are ready to return. Keep the existing body size limits and exact follow-up
read command for oversized text. A new Result on the same open Task has its
own sequence and remains eligible.

Illustrative text invocation and response

```text
$ azami task wait --team run:work --timeout 300
Result "task:probe" / "member-2" / "report:probe-result"
The probe passed.
azami task wait --team='run:work' --timeout=300 --after='{"version":2,"mode":"open_issued","team_id":"run:work","member_id":"member-1","filter":"result","sequence":18}'
```

Treat the cursor's encoded form as opaque in clients. The continuation command
keeps the Team, timeout and Report filter and uses the CLI's shell quoting.
JSON returns one success object with the matching metadata, `body`,
`body_read_command`, and `next_cursor`. No Task ID inventory is needed for
continuation. In open-issued mode `unconfirmed_task_ids` is empty, and
`observed_progress` contains the matching Report metadata only when it is a
Progress. Failure JSON preserves the same top-level cursor convention as
explicit wait when a validated cursor is available.

### Compare the two history read implementations

The baseline estimate is **150–220 handwritten product Rust lines net**.
Reuse the checked Execute snapshot with its ordered ledger evidence. Select
open Tasks issued by the Member and the first qualifying Report from that
evidence. The estimate includes roughly 55–80 lines for selection, authority
and body reuse, 50–75 for prepared wait dispatch and holding, and 45–65 for
CLI cursor and output. Tests and generated bindings are separate.

The Team history reader survey (`7fa393e1:docs/research/team-history-reader.md`)
describes a current authorized state plus operation-specific selected evidence.
If those read primitives have landed, keep the same hold, CLI and body
behavior. Have one typed Storage selector use the authorized Team snapshot
and read issuance evidence and ordered Report evidence after the cursor.
Use the live open state and original issuer; bound the **eligible** selection
to one row, so an earlier Report from a closed Task or another issuer cannot
hide a match. The state reader still validates the full ledger contract.
The wait handler gets the chosen evidence and current state from one
transaction per recheck. No cache or new durable index is needed.

With the shared typed primitives available, estimate **130–200 net Rust
lines** for this feature. Shared snapshot plumbing and narrower evidence
could replace about 30–45 lines of dispatch and in-memory selection while
adding about 10–25 lines for the wait-specific selector and its wiring.
If the typed evidence primitive still has to be introduced, budget roughly
**25–45 additional lines** plus its verification. These estimates describe
design options and exclude the broader history refactor. Start with the
landed snapshot and ordered evidence. Adopt the narrower query when the
primitive is available and a paired trial shows enough reduction in decoded
rows or latency to justify it.

## Risks / Trade-offs

- The in-memory selection still replays Team history. Team-wide wakes can
  trigger extra reads on unrelated Reports. Count SQL exchanges and decoded
  rows on idle, mixed-Report and larger histories before optimizing the wake.
- A global sequence works because eligibility is limited to the current
  issuer's open Tasks and the ledger commits Team events in sequence. New
  Tasks contribute later events. Results on Tasks closed before selection
  remain available through the explicit Task read, subject to its authority.
- A skill example with `task list --open` and explicit wait IDs leaves running
  waits blind to new Tasks. Polling that list in the CLI adds reads, scope
  refresh and cursor bookkeeping and still leaves a polling delay. The
  operational case supports using the existing Server wake and scope.
