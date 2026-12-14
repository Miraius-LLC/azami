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
preparation. Progress does not satisfy the wait; existing Results do.

Use existing paginated Report reads and only returned opaque page tokens.
Return immediately when a read reveals a Result, without finishing that
history or waiting for other targets. This does not promise the globally
earliest Report. A Result still counts if its body has expired.

One large history must not indefinitely defer other targets. The traversal
order and polling interval are implementation choices: space unsuccessful
polls, give other targets opportunities to be read, and bound all work by
the overall deadline. Do not add subscriptions or persistent cursors.

### Return identifiers, not a completion inventory

Emit one JSON success object with `result.task_id`, `member_id`
(the reporting Member), `report_id`, and `unconfirmed_task_ids`
(all distinct requested IDs except the matched Task). Terminal
output presents the same information with localized text. Remaining IDs
are unconfirmed, not asserted to be unfinished or without Results, even
if they were read earlier. The caller uses `task reports` for bodies
and may repeat wait for the remaining targets. Do not print poll progress.

A cancelled Task without a Result does not satisfy the wait. Explain
this limitation in help; do not infer cancellation from an empty Report
list or add status reads to classify it.

### Keep bounded reads and existing failures

Cap preparation, reads, retries, and sleeps by the remaining overall time
without extending existing unary retry budgets. On overall expiry before
observing a Result, return `task_wait_timeout`, exit 7, retry_safe
true. Say only that no Result was observed before the deadline and provide
a shell-quoted repeat command with the same targets, actor and timeout.
Do not attach matching/pending/unconfirmed partitions to the timeout.
Define the typed failure with thiserror and derive its public classification
from the same error category.

An encountered authentication, authorization, missing-target, wrong-Run,
or transport failure retains its existing typed classification; do not
skip it or silently turn it into success. A successful wait does not claim
to have read or authorized every unconfirmed target. Ctrl-C stops local
waiting and pending operations without remote mutation or success output.

### Reuse verified Member preparation

Reuse the existing executable preparation and pin the first verified
origin/Run/Member/pane/session for the invocation
(apps/azami/src/main.rs:480-541). Reverification and credential renewal
retain that identity and their existing budgets; do not assume one
short-lived credential lasts indefinitely. A replaced binding or rejected
credential fails without Operator fallback or actor selection. Keep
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
work. Implementation remains pending review of this draft.
