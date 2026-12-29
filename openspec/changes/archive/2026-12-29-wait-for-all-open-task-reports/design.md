## Context

Start implementation after the shared Execute snapshot and Message shared-entry
changes are on the integration branch. Build on the held-wait path, which has a
five-second hold, a Team-scoped Report notification, and a 16-target bound for
explicit batches. The prepared reader pins a verified Member and placement.

The current open Task list uses the Team projection's open predicate, followed
by inbox visibility. Share the open predicate with the wait. The current
coordinator can read eligible Reports on Tasks that were issued by a predecessor.
The wait uses the existing Report authority and does not need inbox pages,
delivery metadata or issuance evidence.

## Goals / Non-Goals

- Let the coordinator repeat one command to follow all readable open Tasks,
  including Tasks added during the wait and work inherited from a predecessor.
- Use a cursor when reading on while keeping a Task open.
- Keep inbox and Message waiting, persistent read markers, ledger migrations,
  and a general history reader outside this change.

## Decisions

### Use the enrolled seat and one Team

An omitted target list selects a typed all-open mode on the existing prepared
wait path. The wire contract adds a Prepare route and Execute request and
response variants. The first Execute consumes the preparation and returns the
first snapshot. A matching Report needs only Prepare and Execute and uses no
reader slot. An idle response carries a scoped reader and the open-set status.
Both modes then use the same read deadline and idle delay. If the initial unary
request times out, prepare again within the original wait deadline and retain
the pinned placement once it is known. An authority refusal ends the wait.
The explicit route retains its wire tags and behavior.
A Server without the new route directs callers to explicit waits or a Server
upgrade. Explicit empty IDs remain invalid. Resolve the Team using the
ordinary seat selector and pin its immutable ID, Member and placement. Each
snapshot uses the current coordinator and Report-read checks. A verified
regular Member gets the existing Team actor refusal (`team_actor_required`,
exit 6, retry unsafe) and `azami task wait --help` for the explicit Task form.
A displaced coordinator's in-flight invocation keeps its typed authority
failure. The new coordinator starts the same command from their verified seat
without the previous Member's cursor. No Operator fallback.

### Reuse Report wakes and read one eligible match

The first held read takes a fresh snapshot after subscribing so it can see a Report committed between the empty Execute and subscription.

On a committed Report notification for that Team, re-read the current open set and matching Report
evidence with the same prepared reader. The explicit mode keeps its Task ID
notification filter. The all-open mode watches Reports through an empty
snapshot. A newly issued Task's first Report wakes the reader; assignment,
closure and cancellation need no additional notification. Use the same
five-second fallback, admission limit, deadline, cancellation, typed retry
and drain path. Release the transaction while waiting.

Select the smallest eligible Report sequence after the cursor from the
current snapshot. The default matches Results, including Results describing a
failed attempt. With `--progress`, match Progress and Results in ledger order.
The same snapshot validates the placement and identifies the open, readable
Task. Reuse the exact body read and recheck open state, authority, observation
and retention before handing back the match. If the Task closes or is canceled
while the seat still has authority, read again from the same cursor within the
original deadline. Authority loss ends the invocation with its typed refusal.

One request considers all open Tasks and returns at most one Report. This
works beyond 16 open Tasks without raising the explicit batch limit or
sending a request per Task. With zero Tasks, keep waiting until the original
deadline. A canceled Task stays out of the wait. Inspect its reason with
`azami task list --all --team TEAM`. A timeout gives no evidence that
unreported work failed.

### Repeat the wait after closing a checked Task

Use this Japanese help copy from the review.

> この Team の未完了 Task の結果を待ちます。待っている間に追加された Task も含みます。結果を確認して Task を閉じたら、同じコマンドで次を待てます。Task を開いたまま続きを読む場合は、表示された続きのコマンドを使ってください。続きのコマンドが手元になければ同じ wait をやり直せます。未完了 Task の報告が再表示されることがあります。

English help copy

> Wait for Results from open Tasks in this Team, including Tasks added while
> you wait. After checking a Result and closing the Task, run the same command
> to wait for the next one. To read on while leaving a Task open, use the
> continuation command shown in the output. If you lose that command, run the
> same wait again. You may see a Report from an open Task again.

Text success shows a localized Report kind, the body or its availability,
and a shell-quoted continuation command. A Result also shows the explicit
`task close` command under an instruction to check the body first. Progress
shows the continuation alone. JSON success carries the same actions in
`result.next_commands`, the Report kind and identity, `body`,
`body_read_command`, and `next_cursor`. Omit `unconfirmed_task_ids` for
all-open wait. Keep the existing body bounds and exact body follow-up when
the Report text exceeds the output bound.

The optional all-open cursor stores the last returned committed Report
sequence, bound to the Team, Member, mode and Report filter. Advance it only
with a returned body or explicit body availability outcome. Use the
continuation command when leaving a Task open. To change Report kinds or
restart after losing the cursor, run the wait without `--after`. The wait
can return an existing Report again while its Task remains open. There is
no persisted read marker. Reject a cursor from another mode, filter or seat
identity and direct the caller to resume the original wait or restart
without the cursor.

### Preserve the wait and show what timed out

On `task_wait_timeout` (exit 7, retry safe), preserve Team, timeout,
Report filter and any supplied valid cursor in the retry command. Text and
JSON `next_commands` both show that command and `azami task list --team TEAM`.
Label the condition using the most recent authorized snapshot: no readable
open Tasks, or open Tasks with no matching Report. Carry only a boolean for
whether any eligible Task existed, reusing the selection snapshot. If the
invocation ran out of time before such a read completed, say the open set
could not be checked. Preserve a typed preparation or read failure when
one is known. Do not add a last-minute read or extend the deadline. JSON
prose remains English. Preserve an available cursor in the usual top-level
`next_cursor` field on failure.

### Acceptance examples

These transcripts use synthetic identifiers. In the first case, a prior
coordinator issued `task:probe`. After the seating change the new
coordinator invokes `azami task wait --team run:work --timeout 300`
without a cursor and receives the Report from that Task. `CURSOR` stands
for the returned opaque string and is substituted by the CLI.

English text

```text
Result for task:probe (report:probe-result)
The probe failed at the final check.
After reviewing the Result, close the Task if appropriate.
azami task close 'task:probe' --team='run:work'
To leave this Task open and read on:
azami task wait --team='run:work' --timeout=300 --after='CURSOR'
```

Japanese text

```text
task:probe の Result（report:probe-result）
The probe failed at the final check.
結果を確認し、閉じてよければ実行してください。
azami task close 'task:probe' --team='run:work'
Task を開いたまま続きを読む場合は、次を実行してください。
azami task wait --team='run:work' --timeout=300 --after='CURSOR'
```

JSON success from the same new seat

```json
{
  "result": {
    "task_id": "task:probe",
    "member_id": "reviewer",
    "report_id": "report:probe-result",
    "kind": "result",
    "sequence": 18,
    "body": "The probe failed at the final check.",
    "body_read_command": null,
    "next_cursor": "CURSOR",
    "next_commands": [
      "azami task close 'task:probe' --team='run:work'",
      "azami --json task wait --team='run:work' --timeout=300 --after='CURSOR'"
    ]
  }
}
```

Timeout with open Tasks and no matching Report is shown here for
`azami task wait --team run:work --timeout 300 --progress --after 'CURSOR'`,
where this cursor was obtained in Progress mode.

```text
The last check found open Tasks. No matching Report arrived before the timeout.
azami task wait --team='run:work' --timeout=300 --progress --after='CURSOR'
azami task list --team='run:work'
```

```text
最後の確認では未完了の Task がありました。期限までに該当する報告は届きませんでした。
azami task wait --team='run:work' --timeout=300 --progress --after='CURSOR'
azami task list --team='run:work'
```

```json
{
  "code": "task_wait_timeout",
  "exit_code": 7,
  "message": "The last check found open Tasks. No matching Report arrived before the timeout.",
  "retry_safe": true,
  "next_cursor": "CURSOR",
  "next_commands": [
    "azami --json task wait --team='run:work' --timeout=300 --progress --after='CURSOR'",
    "azami --json task list --team='run:work'"
  ]
}
```

For a timeout after an empty snapshot, both output modes say the last check
found no readable open Tasks. Japanese text says
「最後の確認では、報告を読める未完了の Task がありませんでした。」
The same commands apply; omit `--after` when no cursor was supplied.

### Compare the two history read implementations

The original estimate was 150–225 net handwritten product Rust lines.
The reviewed implementation is approximately 633 net product Rust lines
relative to `6e8eb417`. It carries more code for two-RPC initiation,
bounded unary retry, cursor-aware diagnostics, and preserving the explicit
route. Both modes share the polling driver, deadline and idle delay, the
wire response serializer and the timeout classification. The first match
bypasses reader allocation. See the [cost comparison](../../../../docs/experiments/cli/task/open-task-wait-cost.md)
for measured SQL and decoded-row counts. Tests and generated bindings are
outside the product line count. Centralizing idle scheduling added 11 CLI
lines and removing the test-only wrappers removed 41 client lines.

The Team history reader survey (`7fa393e1:docs/research/team-history-reader.md`)
separates current authorized state from operation-specific evidence. If its
typed primitives have landed, select one ordered Report after the cursor
from the current, authorized set of open Tasks. Apply visibility and open
state before the one-row bound. The state reader still validates the full
ledger contract. Reuse that same snapshot per recheck. The query does not
need issuance events, a dedicated index, or a cache.

With the typed reader available, estimate **130–205 net Rust lines** for
the feature. Budget **25–45 extra lines** if introducing the typed Report
evidence primitive as part of this work. Start with the landed snapshot and
ordered evidence. Consider the narrower query if a paired trial shows enough
reduction in decoded rows or latency to justify the change.

## Risks / Trade-offs

- Full history replay and Team-wide wakes can add reads under mixed Report
  traffic. Count exchanges and decoded rows under idle and larger histories.
- A cursor orders consumption by committed sequence, including work added
  after an earlier wait. Closing accepted Tasks keeps the ordinary workflow
  free of cursor bookkeeping. A lost cursor allows repeat display of open work.
- Skill instructions based on listing IDs still miss newly issued Tasks
  during a running wait. Refreshing the list in the CLI adds polling and scope
  reconciliation. Reusing the Server's Report notification avoids that loop.
