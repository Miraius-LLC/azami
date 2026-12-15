+++
[[trials]]
date = "2026-12-16"
topic = "worker"
trial_kind = "latency"
title = "Measure Codex native queue pickup in an idle standalone session"
status = "On hold"
reason = "The standalone baseline isolates a Codex-side wait. A queue call to the app server that owns the session needs a comparable measurement."
anchor = "preregistration"
revisit_when = "Compare external queue and same-owner queue in disposable Codex sessions using matched idle samples and one turn per enqueue."

[[trials]]
date = "2026-12-16"
topic = "worker"
trial_kind = "latency"
title = "Compare Codex external queue pickup with direct App Server submission"
status = "On hold"
reason = "Direct submission avoids the queue poll. Shared App Server execution inherits the daemon's pane environment and can break seated commands."
anchor = "shared-app-server-preregistration"
revisit_when = "Verify window-specific seat context and Receipt handling on the actual Herdr setup before an opt-in trial."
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

## Shared App Server preregistration

Compare direct native queue submission to the App Server that owns the loaded
thread with external submission through the regular `codex queue` command.
Use Codex 0.177.4 from the same binary as the standalone baseline. Write
each arm's plan to its journal before warm-up. Measure from invocation and
from subprocess exit to receipt of the App Server's `turn/started` event on
a separate socket connection. Record negative exit-to-event values as
observed. They mean the observer got the event while the command was still
returning. Require exactly one completed turn for each acknowledged enqueue.
Stop on an unknown enqueue outcome. Also hold a model response open while
sending a second item and check that its turn starts once the first finishes.

Take ten direct samples immediately after completion and ten after 65 seconds
of idle time. Take five per cohort through the default CLI as a contemporaneous
external control. Each arm has its own App Server, state store, TUI and
loopback mock Responses endpoint with the same fixed prompt and reply. The arms
run on the same host without paired or alternating samples. The prior standalone
baseline used a real model and history timestamps, so it supplies independent
context. There is no staged adoption or change to the Azami binary.

### Shared App Server conditions

Use the same platform, installed binary and synthetic prompt as the standalone
trial. Keep the fixture `HOME`, `CODEX_HOME`, workspace and Unix socket address
private and distinct for each process set. The App Server keeps the socket's
dedicated backing entry in its per-user private socket directory. Launch the
owner with `codex app-server --listen "unix://$socket"` and connect the TUI
with `codex --remote "unix://$socket"`. The direct arm runs
`codex queue --remote "unix://$socket" --thread "$thread" --message "$text"`.
The external arm omits `--remote`. Verify the target appears in
`thread/loaded/list` on the owning App Server. No authentication state is
read, copied or created. The fixture model runs on loopback with no API key.
The test uses no typed TUI prompts and no real agent hooks.
[Codex App Server transport](https://learn.chatgpt.com/docs/app-server).

The original smoke run completed its warm-up but did not receive a reply
through the stdio proxy and stopped before any timed enqueue. The successful
smoke and scored runs use a direct read-only Unix WebSocket observer after
attaching it to the disposable thread. The observer sends no prompt.

### Shared App Server results

All 30 scored enqueues produced exactly one completed turn. Times are
milliseconds to the observer's `turn/started` notification.

| Route and idle age | Valid / attempted | From invocation (min–max) | p50 | p95 | p99 | From command exit (min–max) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Direct, just idle | 10 / 10 | 13.449–17.124 | 14.740 | 17.124 | 17.124 | −0.100–0.138 |
| Direct, at least 65 s idle | 10 / 10 | 14.789–59.740 | 18.294 | 59.740 | 59.740 | −16.120–0.157 |
| External, just idle | 5 / 5 | 9,580.449–9,990.019 | 9,982.398 | 9,990.019 | 9,990.019 | 9,538.579–9,948.760 |
| External, at least 65 s idle | 5 / 5 | 4,958.615–4,983.448 | 4,981.091 | 4,983.448 | 4,983.448 | 4,911.777–4,947.400 |

The external ranges mainly reflect where each cohort fell within the
polling cycle. No phase-matched A/A or A/B series was run. Host load was
uncontrolled (1-minute values 11.83–22.18) and the tails are descriptive.
An end-to-end live Azami improvement and machine dependence remain unmeasured.
In the busy test, the second enqueue succeeded while the model response was
held. No second turn ran for the following 1.402 s. The second turn started
once, 1.502 ms after the first turn completed.

The [public sample journal](codex-shared-daemon-samples.jsonl) removes local
fixture roots and labels each trial. SHA-256
`51617cd4298f42dce5f0455c76556340246082ba620598e5c7fbef300500753b`.
Original journal digests are below.

| Original journal | SHA-256 |
| --- | --- |
| Initial proxy smoke | `1a959b3ad8bae262c2b84a243e2fc832aeb233b5ef55f80829141f354c79a2de` |
| Unix WebSocket smoke | `49fed354358be1e600eb5fbd9dc1e29abb80aacd91cf4cbfd91c864d0f755c9a` |
| Direct and busy samples | `201d45af3a26a34196b739af030f92c5b41b0976d18526ceee76b1baa48e87ab` |
| External control | `f7aa32eeee0c204e7a07f9c0cc143fdb007ea5c6b48aa15ab2d8cc2626d7339e` |
| Environment and idle reconnect | `7b092c81570a565ce73b7a5234542ffb201cc5eb6bcc000350357f31afd184e6` |
| Active-turn crash | `2ae15a552d151f3adf0113ffad3592e688d33967a815e8af1adda3f9f405d9e9` |

All fixture processes stopped. The dedicated socket aliases, open files and
auth files were absent after cleanup. The isolated histories and original
journals remain locally for verification.

In a separate fixture, set `HERDR_PANE_ID` to different synthetic values for
the App Server and TUI. A shell tool in the conversation received the App
Server value. Azami's seated CLI reads `HERDR_PANE_ID` to select its pane
before verifying the session (`apps/azami/src/main.rs:1826`). This experiment
directly reproduces the shell environment mismatch. The installed Codex
Receipt hook uses explicit socket and Codex home arguments
(`apps/cli/src/hook_settings.rs:100`), so test that hook and Herdr's pane
observation independently before drawing a conclusion about Receipts.
[Upstream pane environment report](https://github.com/openai/codex/issues/48500).

In that fixture, killing the App Server left the TUI alive and disconnected.
Restarting the owner at the same socket and state store let the original TUI
automatically resume the same thread 3.13 s after the kill confirmation,
including a deliberate 1.6 s outage. A new enqueue completed once. A second
crash probe killed the owner during a gated model request. The reconnected
App Server reported the interrupted turn as `interrupted` in `thread/read`
and accepted a fresh enqueue in the same thread. An approval in flight was
not tested. The TUI source provides bounded reconnect attempts and uses the
known thread ID to resume.
[Reconnect implementation](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/tui/src/app/reconnect.rs#L62-L159).

### Shared App Server decision

Keep the existing Azami route by default. Switching all panes to one server
would trade the external poll for a shared failure domain and change where
tools run. The TUI keeps its ordinary prompt and approval interface. The
selected App Server executes tools and applies approvals and configuration.
`/clear` starts a new thread, `/compact` works on the existing thread
through the server, and `/resume` selects a saved thread on that server.
Reobserve pane identity after a thread replacement. These controls were read
in source. Approval, clear and compact were not exercised in the fixture.
[TUI command dispatch](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/tui/src/chatwidget/slash_dispatch.rs#L385-L428).

A custom socket requires an owner to run and supervise the App Server as the
same user that owns its configuration and history. Pin and update the App
Server and its two CLI clients together. The managed daemon offers start,
version, restart and update. It manages its own socket, and the foreground
custom-socket fixture did not test its update policy. Codex 0.177.4 enables
managed auto-start by default for eligible TUI startups, and the ordinary
queue command can already discover the default daemon. Verify the actual
owner before introducing any Azami-specific transport.
[Auto-start flag](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/features/src/lib.rs#L1266-L1271)
· [Managed restart](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server-daemon/src/lib.rs#L533-L572)
· [Native queue selection](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/tui/src/session_queue_commands.rs#L39-L69).

For an opt-in use of a custom socket, extend the existing native session
observation with the trusted pane's local endpoint. Verify its private owner
and loaded exact thread ID before selecting a route. A persisted thread or a
reachable socket alone is insufficient. Select the regular queue when there
is no verified eligible endpoint before input. After dispatch only one route
may enqueue. A timeout or lost reply after dispatch stays uncertain under
the existing Delivery contract. Estimated production changes are 80–150
lines if a trusted launcher or provider already exposes its socket and
thread mapping, plus separate tests. A new observation or RPC client boundary
could add 150–250 lines. Neither estimate includes fixing pane environment
propagation. Today's adapter in `apps/worker/src/delivery.rs:592`, `:1020`,
and `:1637` carries a Codex executable and native ID but no Codex socket.
[Codex loaded versus saved thread lookup](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server/src/request_processors/thread_queue_processor.rs#L271-L310).

The official CLI reference documents `codex queue` and the Unix
`--remote` route. It labels the standalone App Server experimental, and the
underlying `thread/queue/add` RPC is experimental in the pinned source.
Upstream merged support for dispatching other processes' writes. The request
to shorten or configure external polling is open, and the inspected upstream
main still uses 10 seconds.
[CLI maturity](https://learn.chatgpt.com/docs/developer-commands)
· [Queue RPC declaration](https://github.com/openai/codex/blob/rust-v0.177.4/codex-rs/app-server-protocol/src/protocol/common.rs#L675-L680)
· [External dispatch PR](https://github.com/openai/codex/pull/39034)
· [Polling request](https://github.com/openai/codex/issues/58759)
· [Upstream polling implementation](https://github.com/openai/codex/blob/316548fade1917e134de5d0502223a7a154810cd/codex-rs/ext/queue/src/service.rs#L126-L137).

### Shared App Server revisit conditions

Revisit when a disposable two-pane test shows that each pane can execute a
seated read and reply using its own identity, the real Receipt and pane
observation agree, and changing threads refreshes the binding. Compare
paired external and direct sends with the same idle-phase placement under
relevant load. Require exactly one turn per enqueue, including a busy turn
and loss of the queue acknowledgement. Apply the registered median and
A/A spread criteria before changing defaults.
