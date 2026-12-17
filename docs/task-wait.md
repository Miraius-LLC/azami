# Wait for Task reports

From the current coordinator seat, wait for Reports from all readable open
Tasks in one Team, including work added while the command runs and work
inherited from a predecessor.

```sh
azami task wait -p
```

Add `--team` if more than one coordinator seat qualifies. Review the Result
and close the Task explicitly when ready. A Result can describe a failure.
Omit `-p` to wait for Results only. Use `azami task list --all` for
cancellation reasons.

Repeat the same wait to continue even if the previous Task stays open.
Azami saves the last successfully printed Report position on this machine,
separately for each Server, Team, seat and Report filter. The Server must
confirm the history through that position. If it cannot, wait reads from
the beginning. For large Reports use the displayed body-read command.
An unavailable local store or an older Server can cause a Report to repeat.
Use the displayed continuation command to resume from a Report even if Azami
could not save its position. A new conversation with a new seat binding starts
from the beginning. After a restart that restores the binding, use
`--after=0` to replay.
Use `--after=0` to replay from the beginning without updating the saved
position. An explicit `--after` continues independently of the local
position. JSON still returns `result.next_cursor` for explicit continuation.

An empty Team can wait for new work. A timeout reports what the last check
found and gives the same wait command and a Task list in `next_commands`.
Timeout keeps exit 7. The all-open wait considers Teams with more than 16
open Tasks and returns one match at a time.

## Wait for named Tasks

Supply explicit Task IDs from any verified seat authorized to read their
Reports. Use `--team` to narrow a multi-seat caller.

```sh
azami --json task wait 'task:a' 'task:b' --team 'run:work' --timeout 300
```

The default returns on the first observed Result, including stored Results
whose body has expired. It never closes or cancels work. Other targets are
unconfirmed and may already have finished. Wait includes the selected Report's
body. JSON exposes it in result.body. An expired body is unavailable. If
the rendered body is too large, follow the command in result.body_read_command.
Cancelled Tasks without a matching report may time out. One invocation selects
one Team and Member; use separate invocations for two Teams.

Use `--progress` to also return when a previously unseen progress report is
observed. Exit 0 means a matching report, **not Task completion**. Always inspect
`result.kind`. JSON stdout contains one success object; there is no intermediate
JSON stream. Text mode notifies newly observed progress on stderr.

Example JSON (identifiers are illustrative):

```json
{"result":{"task_id":"task:a","member_id":"member-2","report_id":"report:10","kind":"progress","sequence":10,"body":"The build is ready.","body_read_command":null,"unconfirmed_task_ids":["task:b"],"observed_progress":[{"task_id":"task:a","member_id":"member-2","report_id":"report:10","sequence":10,"kind":"progress"}],"next_cursor":"{\"version\":1,\"run\":\"run:work\",\"member\":\"lead\",\"consumed\":{\"task:a\":10}}"}}
```

Text mode labels the observation, for example:

```text
progress (not completion): "task:a" / "member-2" / "report:10"
The build is ready.
Unconfirmed: ["task:b"]
--after='{"version":1,"run":"run:work","member":"lead","consumed":{"task:a":10}}'
```

Pass the returned `next_cursor` unchanged as one `--after` argument on the
next wait. Use `--progress` to continue returning on unseen progress.
For example, with the response saved in a private scratch file:

```sh
cursor=$(jq -er '.result.next_cursor' wait-result.json)
azami --json task wait 'task:a' 'task:b' --team 'run:work' --progress --after "$cursor"
```

The cursor records consumed sequence separately for each Task. It does not skip
reports committed between invocations or unread records in a returned page.
Without a cursor, existing progress counts as unseen. Results always match;
remove a Task whose Result you already handled before waiting for others.
New targets start at zero; removed targets are dropped. Cursors are scoped to
Team and Member, not credentials, and must not be edited or used across deployments.
For up to 16 Tasks, a prepared reader can hold one authorized request open
for up to five seconds. A relevant committed Report wakes it. If that
notification is missing, the next request checks the Ledger. Larger waits
use paced short reads. The Server releases held reads when it begins
shutting down and the CLI resumes within its original deadline.
A failed body read preserves the cursor from before the selected Report.

`observed_progress` contains at most the latest observed progress per requested
Task, without bodies. It is not a complete report inventory. Timeout (exit 7),
interruption (exit 130), and read failures include observation metadata and
`next_cursor` in their JSON diagnostics on stderr. Read/authentication errors
retain their classification; a missing target is not silently skipped. A
successful wait does not claim every unconfirmed target was authorized or read. When a
prepared batch rejects a Task, the failure identifies it and includes the
cursor from consumed reports. Remove that Task and follow the supplied wait
command for the remaining Tasks. It carries the cursor and keeps the wait
mode, including when the original wait only returned on a Result.
The finite overall deadline includes Member preparation, pagination, retries
and polling delays. No Operator credential fallback is used.

On failure, JSON is written to stderr. Save it separately and extract the
top-level cursor from the failure object, rather than `.result.next_cursor`:

```sh
azami --json task wait 'task:a' --team 'run:work' \
  --progress --timeout 300 >wait-result.json 2>wait-error.json
# After a failure that includes a cursor:
cursor=$(jq -er '.next_cursor' wait-error.json)
azami --json task wait 'task:a' --team 'run:work' \
  --progress --after "$cursor"
```

Argument failures before observation starts may have no cursor. Inspect the
error code and next commands before resuming; a cursor does not repair a denied
seat. `--after` suppresses consumed progress only, never a stored Result.

Eligible held sweeps use up to five seconds from the first request.
Short reads back off to five seconds across the requested Tasks.
Continuation pages stay immediate. A negotiated read channel is reused
while valid. Transient preparation and transport failures retry within the original deadline;
reconnection renegotiates the channel. An expired cached credential is renewed
through the pinned binding once; rejected preparation, a changed binding, or a
rejected fresh credential ends the wait.

Backoff considers every target: an unvisited target or any unread page keeps
polling immediate, including when another target returns an empty page.

See the [controlled-clock backoff record](experiments/cli/task-wait-backoff.md)
for the regression fixture and limits of the timing claim.
