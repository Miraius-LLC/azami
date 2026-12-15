+++
date = "2026-12-16"
topic = "worker"
trial_kind = "latency"
title = "Measure Codex native queue pickup in an idle standalone session"
status = "On hold"
reason = "The standalone baseline isolates a Codex-side wait. A queue call to the app server that owns the session needs a comparable measurement."
anchor = "preregistration"
revisit_when = "Compare external queue and same-owner queue in disposable Codex sessions using matched idle samples and one turn per enqueue."
+++

## Preregistration

Measure how long an idle standalone Codex session takes to pick up a native
queue item. The harness wrote its sampling plan to the journal before warming
up the fixture. After one warm-up, take five samples as soon as the previous
turn completes, then five after 65 seconds of continuous idle time. Use one
session and one outstanding item throughout. Stop on failed enqueue, unknown
enqueue outcome, missing turn data, or an incomplete turn. This is a baseline
diagnosis with no adoption decision. The fixed cohort order and one session
limit what the difference between cohorts can establish.

## Conditions

- Codex CLI 0.177.4, source tag commit
  `50c90d2e9294930c2a5ee77eb106498f1e2a096e`. Binary SHA-256
  `6d04966587a2a8e4673cb93d1e2ea42c750b272b30abfa03c69e70a32012dd53`.
  The Azami code comparison uses `911a1ed97d01075cb10fcc8d2c6fcc5495ea0c1d`,
  including the native queue invocation in `apps/worker/src/delivery.rs:1637`.
  No Azami process is on the measured path. There is no modified candidate.
- Apple Silicon development host, 18 logical CPUs, 64 GiB RAM, macOS 27.3,
  Bun 1.4.5. Start 1-minute load was 16.38. Background host work was
  uncontrolled. Only the disposable Codex fixture was warmed up.
- Start a TUI with `codex --no-daemon --no-alt-screen -s read-only -a never
  'ok とだけ返して'` in an empty workspace with a dedicated home and an
  authenticated test session. Send the same text in each sample with
  `codex queue --thread "$thread" --message 'ok とだけ返して'`. Input
  SHA-256 `06e0193b7d4feb807d6788a89d7cf27609c29912701c4a55cd771d423888a28d`.
  Check exit and the queue acknowledgement. Observe the first new user item
  and its matching turn with a read-only history query every 40 ms. The turn's
  start time is persisted in whole seconds. Use its first user item's
  millisecond timestamp as the finer pickup proxy and retain both values.
  Elapsed values use the same host clock. Completion times used to check idle
  age have whole-second precision too.

## Results

All ten enqueues started one turn each on one thread. All turns completed,
including the warm-up. Pickup times are seconds after command return.

| Cohort | Valid / attempted | First user item samples | p50 | p95 | p99 |
| --- | ---: | --- | ---: | ---: | ---: |
| Immediately after completion | 5 / 5 | 5.777, 8.159, 7.993, 8.345, 8.341 | 8.159 | 8.345 | 8.345 |
| At least 65 seconds idle | 5 / 5 | 3.501, 3.355, 2.718, 3.414, 3.049 | 3.355 | 3.501 | 3.501 |

Descriptive tails use nearest rank. Subtracting queue return from the stored
whole-second turn start gives ranges of 4.950–7.629 s and 2.054–2.834 s.
The CLI took 38–57 ms. The observer saw the user item 3–53 ms after its
recorded timestamp. Sample load ranged from 7.19 to 22.95. The measured
spreads were 2.568 s and 0.783 s. No A/A repeat or candidate A/B was run.
The idle cohorts hit different phases of the polling clock. The ordering
does not establish that longer idle time speeds up pickup. Dependence on
other machines, CPU load and daemon topology remains unmeasured.

The [public sample journal](codex-native-queue-pickup-samples.jsonl) retains
all timing fields. SHA-256
`e189999506be02f208f922c0bd40c81fa7dba9d9a00d62fa320e5def2e1d36cd`.
The original journal includes the temporary fixture root, which is removed
from the public copy. Original SHA-256
`1a31e75042cbcb4498c8d34f56ced7ffe849cb727ce4cd14db6961faa35c0230`.
The harness exited, its private history contained eleven completed turns on
one thread, and no process held a file under the fixture root after cleanup.
The temporary authentication file was removed. The disposable history and
original journal remain locally for verification.

## Decision

Keep the measured baseline and defer any production route change. In the
[exact Codex source](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/queue/src/service.rs#L126-L210),
an app server watches external SQLite changes on a 10-second interval and
dispatches independently per thread. Enqueue on the server that already owns
the loaded thread can signal it immediately. This is an eligibility signal for
idle dispatch and still respects the active turn and interrupt behavior.
[Same-server enqueue and wake](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/queue/src/service.rs#L303-L326)
and [idle notification](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/queue/src/service.rs#L581-L592).

The [CLI queue entry point](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/tui/src/session_queue_commands.rs#L35-L187)
uses `thread/queue/add`. `--resume` tries to load an unloaded thread on a
daemon or selected server. A failed resume leaves the original message queued.
`--remote unix://PATH` can target the owning app server when the session was
started there. The standalone measured fixture exposes no such listener.
[Codex developer commands](https://learn.chatgpt.com/docs/developer-commands).
The same app server also exposes an experimental `thread/queue/start`
method for starting an eligible item already in its queue. The same-owner
enqueue already tries to wake an idle thread, so a second RPC is unnecessary
for the first comparison.
[Queue start implementation](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/ext/queue/src/service.rs#L467-L507).

For a successful seated Azami Message with no retries, the PostgreSQL writer
lock is acquired five times through commit (seat discovery, credential
preparation and exchange, Message preparation and submission). It is acquired
three more times before native input (reserve notice, bind native session, and
admit input). The agent Receipt is a later acquisition. See
`packages/storage/src/ledger.rs:1250`, `:1297`, `:1510`,
`packages/storage/src/ledger/messages.rs:467`, `:521`,
`packages/storage/src/ledger/message_notices.rs:397`, and
`apps/server/src/workers.rs:927`, `:977`, `:1052`, `:1091`, `:1383`.
SQL, ledger replay and commit are on the critical path while the lock is
held. The Worker observes the pane and calls Codex outside those transactions.
Read-only notice discovery has no writer acquisition. Sender status checks
can contend too. Each full seated status request currently acquires three
identity fences and one lookup fence (`packages/storage/src/ledger/messages.rs:681`).
The 30-second sweep can hold the same writer lock across pending-notice reads
and per-Team replay (`apps/server/src/lib.rs:330` and
`packages/storage/src/ledger/message_notices.rs:266`). The production wait
warnings do not identify the lock holder or establish a per-notice split.
The prior four-Message rehearsal measured 4.3 s to the last simulated
native enqueue. A live four-Message observation measured 6.8–24.3 s from
the corresponding CLI responses to first user items. The live cohort lacks
matching native enqueue timestamps, so neither cohort establishes the Azami
share of an individual live delay.

## Revisit conditions

First verify the app server that owns the destination thread. Compare the
same fixture prompt and queue entry point using external and same-owner
submission, holding the model and host conditions fixed. Place both modes
across the 10-second polling phase, measure queue exit to first user item and
invocation to that item, and require exactly one turn per submission. For an
initial candidate require a paired median improvement of at least two
seconds and larger than the largest A/A pair difference. Check busy and
interrupted turns before changing the route. An ambiguous native outcome
must remain ineligible for automatic resubmission.
