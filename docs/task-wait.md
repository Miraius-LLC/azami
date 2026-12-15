# Wait for Task reports

This guide uses the Stage 1 Team CLI. Wait always requires explicit Task IDs
and one verified acting seat; it never defaults to all work or to the latest Task.
Use --team to narrow a multi-seat caller. It is unavailable in v0.0.2.

```sh
azami --json task wait 'task:a' 'task:b' --team 'run:work' --timeout 300
```

The default returns on the first observed Result, including stored Results
whose body has expired. It never closes or cancels work. Other targets are
unconfirmed, not necessarily unfinished. Read bodies with `azami task read`.
Cancelled Tasks without a matching report may time out. One invocation selects
one Team and Member; use separate invocations for two Teams.

Use `--progress` to also return when a previously unseen progress report is
observed. Exit 0 means a matching report, **not Task completion**. Always inspect
`result.kind`. JSON stdout contains one success object; there is no intermediate
JSON stream. Text mode notifies newly observed progress on stderr.

Example JSON (identifiers are illustrative):

```json
{"result":{"task_id":"task:a","member_id":"member-2","report_id":"report:10","kind":"progress","sequence":10,"unconfirmed_task_ids":["task:b"],"observed_progress":[{"task_id":"task:a","member_id":"member-2","report_id":"report:10","sequence":10,"kind":"progress"}],"next_cursor":"{\"version\":1,\"run\":\"run:work\",\"member\":\"lead\",\"consumed\":{\"task:a\":10}}"}}
```

Text mode labels the observation, for example:

```text
progress (not completion): "task:a" / "member-2" / "report:10"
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
There is no server subscription or durable wait state. The prepared reader
visits a group of up to eight Tasks in one authorized snapshot and fetches
only report metadata. Changes committed after that snapshot apply to the
next read. Each invocation retains its consumed pages, while the server
reloads the Team history to authorize each batch.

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

Idle polling backs off to a five-second sweep across the requested Tasks,
excluding time spent in RPCs. A sweep can take several batches and sleeps
only after visiting every Task. A negotiated read channel and its Member credential
are reused while valid. Eight empty Tasks over five minutes require fewer than
500 RPCs in a healthy, immediate-response fixture (including preparation), not
one credential exchange per poll. New pages or observations resume fast polling.
Transient preparation and transport failures retry within the original deadline;
reconnection renegotiates the channel. An expired cached credential is renewed
through the pinned binding once; rejected preparation, a changed binding, or a
rejected fresh credential ends the wait.

Backoff considers every target: an unvisited target or any unread page keeps
polling immediate, including when another target returns an empty page.

The earlier fixed-polling estimate was 6,000 server calls over 300 seconds:
300 / 0.25 polls, each with four preparation calls and one page read. This is
an arithmetic model, not a measured baseline. The current healthy idle fixture
uses 485 calls (481 page reads and four preparation calls).

See the [controlled-clock backoff record](experiments/cli/task-wait-backoff.md)
for the regression fixture and limits of the timing claim.
