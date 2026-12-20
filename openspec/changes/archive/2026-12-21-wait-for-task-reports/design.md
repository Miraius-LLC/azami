# Design

## Context

See proposal.md for motivation. After `rename-assignment-to-task` lands,
`TaskReportsArgs` and `Client::list_task_reports` name the existing
authenticated paginated Report read. The inspected implementation performs
one page read (apps/cli/src/formation.rs:945).
That shared-client read uses `ReplayPolicy::ReadOnly`
(packages/client/src/lib.rs:1633). Server pagination ends with an empty
next token (apps/server/src/formation_reads.rs:345); its numeric encoding
is not a public cursor contract. The protocol exposes report kind, ID,
sequence and nullable body, but no Report subscription
(packages/protocol/proto/azami/v1/formation.proto:869).
Worker Delivery streams and registry watchers serve a different authority
and recovery path. They are not reusable Report notifications.

## Goals / Non-Goals

**Goals:** Compose existing reads into a bounded coordinator operation,
retain explicit Member authority, and return the first observed Result.

**Non-Goals:** Server push, new RPCs, durable wait jobs, implicit identity,
all/any switches, automatic closure or cancellation, Report body output,
or performance claims. The noun layout belongs to `organize-cli-by-noun`.

## Decisions

### Return the first observed Result

Accept one or more positional Task IDs, required --run/--as-member,
and positive --timeout seconds (default 300). Reject overflow before I/O
and collapse duplicate targets. Start the monotonic deadline before Member
preparation. By default progress does not satisfy the wait; existing Results do.
Optional --progress also returns on a progress report beyond the supplied
--after cursor, with kind=progress and no completion claim.

Restarting a poll from the first page after draining history is an internal
implementation defect. Continue with server-issued page tokens while paging.
At the end of a Task's history, use the Report read API's existing decimal
sequence position to poll after the last fully read page. Keep this position
per Task and local to the invocation. Do not initialize it from the CLI's
progress cursor, so an existing Result still matches after resuming. Once all
initial pages are drained, empty polls retain idle backoff. No new OpenSpec
change is needed for this correction because the CLI output, authorization,
matching rules, and wire fields remain the same. Servers must continue to
accept a decimal Report sequence as a read position even if they change the
format of returned continuation tokens. Both the released v0.0.2 server and
the current server already accept this position.
Return immediately when a read reveals a Result, without finishing that
history or waiting for other targets. This does not promise the globally
earliest Report. A Result still counts if its body has expired.

One large history must not indefinitely defer other targets. The traversal
order and polling interval are implementation choices: space unsuccessful
polls, give other targets opportunities to be read, and bound all work by
the overall deadline. Do not add subscriptions or server-side persistent cursors.

### Return report observations, not a completion inventory

Emit one JSON success object with `result.task_id`, `member_id`
(the reporting Member), `report_id`, and `unconfirmed_task_ids`
(all distinct requested IDs except the matched Task). Terminal
output presents the same information with localized text. Remaining IDs
are unconfirmed, not asserted to be unfinished or without Results, even
if they were read earlier. The caller uses `task reports` for bodies
and may repeat wait for the remaining targets. In text mode, notify newly observed progress on stderr without bodies.
JSON emits no intermediate records. Success and failures include observed_progress
(latest observed metadata per Task) and next_cursor.

A cancelled Task without a Result does not satisfy the wait. Explain
this limitation in help; do not infer cancellation from an empty Report
list or add status reads to classify it.

### Keep bounded reads and existing failures

Cap preparation, reads, retries, and sleeps by the remaining overall time
without extending existing unary retry budgets. On overall expiry before
observing a Result, return `task_wait_timeout`, exit 7, retry_safe
true. Say only that no Result was observed before the deadline and provide
a shell-quoted repeat command with the same targets, actor and timeout.
Do not attach matching/pending/unconfirmed status partitions to the timeout;
attach only observed_progress and next_cursor.
Define the typed failure with thiserror and derive its public classification
from the same error category.

An encountered authentication, authorization, missing-target, wrong-Run,
failure retains its existing typed classification; do not
skip it or silently turn it into success. A successful wait does not claim
to have read or authorized every unconfirmed target. Ctrl-C stops local
waiting and pending operations without remote mutation or success output.

### Reuse verified Member preparation

Reuse the existing executable preparation and pin the first verified
origin/Run/Member/pane/session for the invocation
(apps/azami/src/main.rs:480-541). Reverification and credential renewal
retain that identity and their existing budgets; do not assume one
short-lived credential lasts indefinitely. An idle wait reuses its negotiated
read channel and credential. Check the local pane/session before each read.
A stale cached token may be renewed once through the pinned binding; rejected
preparation or a rejected fresh credential fails without Operator fallback or actor selection. Keep
normal local and server verification and do not reuse mutation replay.

CLI owns arguments and output; the executable and Worker compose provider
verification; the shared client owns RPC retries. No database access, new
pool, credential persistence, or Ledger write is added. A clock/sleep seam
supports deterministic tests without a generic scheduler.

## Risks / Trade-offs

- Other targets may already have Results when wait returns → label them
  unconfirmed and let callers inspect reports or repeat wait.
- Large histories and unsuccessful polls add work → keep target progress
  fair, pause between unsuccessful polls, and honor the overall deadline.
- Cancelled work may never produce a Result → document timeout and removal
  of unwanted targets on a later invocation.

## Migration Plan

This is additive CLI behavior using existing APIs. Older servers need no
new capability. Ship help and examples with implementation; rollback simply
removes the new command. No migration or new ADR is needed: ADR 0003's unary
transport and ADR 0004's Report retention remain unchanged.

Add requirements to the pending formation-cli capability without copying
its base. Before archive, ensure expose-formation-cli establishes that base
and reconcile ordering with organize-cli-by-noun. Explicit --run/--as-member
remain required regardless of discover-member-identity's separate omission
work. The implementation remains isolated until the coordinated Task cutover.

## Progress wake-up and resumable observation

Use --progress and optional --after CURSOR. The versioned CLI cursor contains
Run, Member and per-Task last consumed ledger sequence, serialized as JSON;
it is not an RPC page token or an authorization credential. Validate size,
version and actor before I/O. New targets start at zero; removed targets may
be omitted. Results always satisfy wait, even before the cursor. Progress only
satisfies wait when its sequence is greater than that Task's watermark. Without
a cursor, stored progress is unseen and may return immediately.

Scan each history from its start using only server-returned page tokens;
filter progress locally using watermarks. Advance only through reports actually
consumed, stopping at the matching report, never through unread entries in the
same page or another Task. Thus a report committed between invocations is found
by the next scan. The cursor is a read position, not a global completion bound;
never use a single highest sequence across Tasks. Retain only the latest observed
progress metadata per Task (task_id/member_id/report_id/sequence/kind), no bodies.
Repeated scans do not re-notify old sequences. Return kind=result or progress
in both output modes, plus next_cursor and observed_progress; progress exit 0
means a report was observed, not Task completion. Timeout/read failures retain
classification and include the resumable observation metadata. One Run per call;
use separate invocations for two Runs. No new protocol or Ledger state.

Implement new Task types and task wait only, with the existing Assignment RPC
names confined to the adapter until the coordinated rename. Do not add assign
wait. Integration into develop waits for the noun/Task cutover.

### Bounded idle polling and recovery

Back off unsuccessful polls from 250 ms, doubling to a per-target share of a
five-second sweep. New observations reset the delay. Check pending pages across
all targets: any unread page or unvisited target prevents backoff, even when
the latest target returns an empty page. RPC time
is additional; the overall monotonic deadline still bounds every operation.
Reuse a negotiated report reader, so a healthy eight-target, five-minute empty
wait makes fewer than 500 server RPCs including preparation. Local binding
checks remain in place; this bound counts server RPCs, not local Herdr reads.
No new protocol operation, subscription, or persisted credential is introduced.

Transient handshake, prepare, exchange, local observation, and report transport
failures retry with 250 ms to five-second backoff inside the original deadline.
Discard failed channels and renegotiate replacements. A cached token rejection
permits one renewal through the original binding; preparation rejection, changed
binding, typed Run rejection, and a freshly issued token rejection are final.
All retry sleeps and pending operations remain interruptible.
