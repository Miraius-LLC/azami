# Design

## Context

See [proposal.md](proposal.md) for motivation. Source inspection at `48ccc5b`
found the following executable paths; these are code-derived examples, not
captured live sessions. No server, Worker, Herdr, or user settings were changed,
and no runtime acceptance test was executed while preparing this proposal.

- `apps/azami/src/main.rs::run_worker` uses
  `run_connection_with_persistent_receipts` on Unix and
  `run_connection_with_worker_and_receipts` otherwise. Both pass an empty
  `on_connected` callback into the connection implementation. Initial success
  prints no lifecycle confirmation.
- `apps/worker/src/connection.rs::run_connections` opens the authenticated
  connection and then the Delivery subscription. It logs `worker_connection_lost`
  with a safe reason, `worker_reconnect_attempt` at power-of-two attempt counts,
  and `worker_reconnected` with outage duration. `log_connection_event` writes
  JSON records with `level: info` and `timestamp_unix_ms` to stderr regardless
  of terminal status or selected language. Initial retry failures have no outage
  record; a first eventual connection is not a recovery from an established stream.
- `worker_shutdown` handles Ctrl+C and, on Unix, SIGTERM. Graceful completion
  normally prints no lifecycle text. Receipt uncertainty can still produce
  `worker_shutdown_receipt_unconfirmed`; other existing diagnostics also remain.
  `run_invocation` writes `{"result":null}` to stdout on successful JSON completion
  and preserves typed failure rendering and exit codes on error.
- Existing `apps/worker/src/connection/tests.rs` covers reconnect timing,
  interrupted delivery, and shutdown receipt draining. Those contracts must
  survive the presentation wiring.

## Goals / Non-Goals

**Goals:** Use real lifecycle transitions to explain the foreground process,
without deriving status from logs or placing terminal policy in transport code.

**Non-Goals:** A new monitoring command, spinner, dashboard, service installation,
new readiness protocol, enrollment flow, build banner, or changed retry policy.
Connection success does not promise that any particular agent, Delivery, or Run
is ready or complete. Existing ADR 0002 boundaries suffice; no new ADR is needed.

## Decisions

### Keep terminal presentation at the CLI boundary

Wire a small typed lifecycle observer from `apps/worker` through `apps/azami` to
CLI rendering and its existing English/Japanese catalogs. Supply events for first
connection, initial retry wait, retryable loss, restored connection, and stopping.
Do not add a stopped-completion notice. The observer carries state, not credentials, raw errors, or endpoints.
Retain no-op behavior for callers that do not request presentation. Extend the
actual persistent-receipt and non-Unix call paths, not only the currently unused
connection callback in other wrappers.

Keep current JSON logging at its existing sites. Do not parse those logs to
infer state, change their schemas, or replace them with translated strings.
When terminal output is congested, an optional notice may be truncated before
its newline, so the next diagnostic can follow that partial line. The notice
path does not discard or alter diagnostic content; existing diagnostic write
failures retain their existing behavior. Nonterminal and JSON invocations have
no optional notices and retain their machine-readable framing. Accept this
terminal-only degradation rather than adding output coordination. Coalesce only human notices using
the policy below; do not delay diagnostics to match presentation. Avoid an unbounded event queue
or a presentation task that can block shutdown. A failed optional notice write
must not disconnect the Worker or replace its operation result; follow the
existing best-effort diagnostic-writing behavior.

### Select a conservative terminal gate

Enable notices only for bare running `azami worker` (including its existing
configuration option), with both stdout and stderr terminals and JSON off.
Write notices to stderr. Do not require stdin to be a terminal: the Worker does
not read interactive input to stay running. This gate deliberately suppresses
notices for `azami worker >worker.log` as well as `azami worker 2>worker.log`,
pipes, and ordinary service-manager launches. No new switch or config key is
needed. A process explicitly launched with terminal stdout and stderr receives
the same presentation regardless of its parent process.

Checking stderr alone would add prose when stdout is redirected. Printing to
stdout would alter the existing result stream. Both are avoided by this policy.
Reuse `--lang`, `AZAMI_LANG`, user language configuration, OS locale, and English
fallback exactly as already resolved by the CLI.

### Bound repeated notices without showing a stale recovery

Append `Keep this terminal open. Press Ctrl+C to stop.` (Japanese:
`この端末を開いたままにしてください。停止するには Ctrl+C を押してください。`)
only to the first connection or initial-wait notice in this process. Never
repeat it on later connection, outage, recovery, or stopping notices.

First connection success requires authenticated connection, open Delivery
subscription, receipt-node selection, and observation initialization/restart
(including any required catalog construction) to have succeeded. The current
notification boundary is `apps/worker/src/connection.rs:326`, after that local
initialization. Apply the same boundary to every replacement connection; a
subscription followed by local initialization failure is not display success.

After a previously displayed connection is lost and retry is allowed, emit
`Worker connection interrupted. Waiting for a stable connection.` once. This
means an interruption occurred and recovery is being confirmed, not that every
instant thereafter is disconnected. Keep this notice through repeated loss and
recovery. Emit `Worker connection restored and running.` only after the latest
successfully initialized connection remains connected for two continuous seconds.
Each new loss cancels the pending recovery notice and resets this presentation
interval. No human lines are added for the intervening retries or recoveries.
The interval uses monotonic time and affects presentation only: deliveries,
heartbeats, receipt handling, reconnect scheduling and all diagnostic events
continue immediately under their existing rules.

On timer expiry, check the latest connection generation and state before emitting;
process an already-observed loss, terminal failure, or shutdown before a due
recovery notice. Never emit queued success from an earlier generation. If the
last state stays disconnected, keep the interruption/waiting line without a
false recovery; if it stays connected, emit recovery after two seconds even
when no further event arrives. This is a stability debounce, not an unbounded
wait for another event or an assertion of instantaneous network health.
Continuous flapping produces one waiting notice, not one line per outage.
Outages separated by at least two seconds of stable recovery are new episodes.

Stopping overrides the connection display immediately, cancels the timer, and
prevents all later connection notices. Keep only `Stopping Worker...` / `Worker
を停止しています…`: draining admitted work can take time and otherwise the last
notice would misleadingly say running or waiting for recovery. Omit `Worker
stopped.` in this first version; process return and the existing exit status
already indicate completion. Existing failure and unconfirmed-receipt diagnostics
remain authoritative. A terminal failure cancels pending recovery and leaves
its existing diagnostic as the final outcome, without a retry promise.

### Define before and after examples by lifecycle stage

The current column applies equally to English and Japanese invocations for
these operational events. JSON examples omit no schema fields; numeric values
are illustrative, not measurements. Unrelated diagnostic lines remain possible.
The proposed columns show short state lines (the first gets the one-time
guidance above); current diagnostic records
remain in place. Japanese text below is the requested localized UI copy.

| Stage | Current output | Added English output | Added Japanese output |
| --- | --- | --- | --- |
| First successful subscription | No lifecycle output. | `Worker connected and running.` | `Worker が接続し、稼働しています。` |
| Initial temporary connection failure | No connection lifecycle output while retrying. | `Worker is not connected yet. Retrying automatically.` | `Worker はまだ接続できていません。自動で再試行します。` |
| Retryable loss after connection | `{"level":"info","timestamp_unix_ms":0,"event":"worker_connection_lost","reason":"client_unavailable"}` | `Worker connection interrupted. Waiting for a stable connection.` | `Worker の接続が途切れました。安定した接続を待っています。` |
| Selected retry during outage | `{"level":"info","timestamp_unix_ms":0,"event":"worker_reconnect_attempt","attempt":1,"backoff_ms":1000}` | No additional human line. | No additional human line. |
| Replacement subscription opens and local initialization succeeds; human notice waits for two stable seconds | `{"level":"info","timestamp_unix_ms":0,"event":"worker_reconnected","disconnected_ms":2000}` | `Worker connection restored and running.` | `Worker の接続が復旧しました。稼働中です。` |
| Ctrl+C or supported termination signal accepted | No lifecycle output; shutdown may still be draining work. | `Stopping Worker...` | `Worker を停止しています…` |
| Graceful shutdown completes | No lifecycle output in normal mode; existing receipt uncertainty diagnostics can appear. | No additional line. | No additional line. |
| Terminal failure, including shutdown failure | Existing localized typed failure, next commands, and nonzero exit status. | No additional success or retry notice. | No additional success or retry notice. |

### Three rapid loss/recovery cycles (proposed, not an executed trial)

Use synthetic time: first initialized connection at 0.0 s; losses at 0.2,
0.6, and 1.0 s; initialized recoveries at 0.4, 0.8, and 1.2 s. The last
connection remains up. The only added human lines are:

```text
[0.0 s] Worker connected and running. Keep this terminal open. Press Ctrl+C to stop.
[0.2 s] Worker connection interrupted. Waiting for a stable connection.
[3.2 s] Worker connection restored and running.
```

```text
[0.0 s] Worker が接続し、稼働しています。この端末を開いたままにしてください。停止するには Ctrl+C を押してください。
[0.2 s] Worker の接続が途切れました。安定した接続を待っています。
[3.2 s] Worker の接続が復旧しました。稼働中です。
```

Bracketed times annotate this example only; they are not output prefixes.
All three lost and all three recovered JSON records, plus any existing sampled
attempt records, still appear at their original transitions between these lines.
They are omitted here only to make the added human output clear. If another
loss occurs before 3.2 s, there is no 3.2 s recovered line; the waiting notice
remains accurate until a later stable recovery. If shutdown occurs instead,
`Stopping Worker...` / `Worker を停止しています…` replaces the pending outcome,
with no later connection or stopped line. Existing diagnostics still appear.

### Preserve neighboring proposal ownership

The delta adds unique requirements to the pending `worker-connection` capability.
Archive `connect-workers-to-server` first, or explicitly reconcile archive order;
strict validation alone does not establish archive readiness. Do not duplicate
its Purpose or rewrite its enrollment/reconnect requirement.

`identify-prerelease-builds` owns startup version, commit, role, PID, and timestamp
records. These notices contain none of those values and are triggered by
connection state, not process launch. `clarify-worker-pairing` owns pairing labels,
hidden join input, and join guidance. These notices apply only after choosing
the running command, not pairing/join/recover/revoke. Both changes can ship
independently with the existing diagnostic and enrollment contracts.

## Risks / Trade-offs

- Human notices and JSON logs share terminal stderr → preserve diagnostic content,
  accepting truncated notice lines under terminal backpressure as described above;
  use no cursor movement, ANSI requirements, or repainting.
- A transport handshake alone is insufficient → announce success only after
  subscription and required local connection setup succeed.
- Slow graceful shutdown could look stuck → keep one stopping notice, cancel
  pending recovery, and leave drain deadlines and completion output unchanged.
- Extra notices could disclose context → render fixed localized text without
  origin, host, port, path, Node ID, token, pairing input, or pasted values.

## Migration Plan

After proposal approval, ship notification wiring, catalogs, focused tests, and
the running-Worker guide together. No persisted data or deployment migration is
required; rollback removes the added presentation only. Verify controlled state
sequences and PTY/redirected-output fixtures without using live user services.
Run strict OpenSpec validation and the workspace check before shipping.

### Nonblocking optional output

The transport observer only replaces bounded presentation state. The executable
runs a cancellable output future with one latest pending notice; state changes
cancel superseded writes. Unix output independently reopens and verifies the
stderr terminal with NONBLOCK, without changing stderr flags or taking its lock.
WouldBlock retries sleep for 20 ms and never delay transport polling. Shutdown
spends at most 100 ms on the stopping notice and cancels output afterward; it
never joins a stuck writer. Unsupported terminal adapters suppress optional
prose. Already accepted bytes cannot be retracted; partial writes are not retried.
Existing synchronous diagnostic logs are a separate known blocking path and
remain unchanged in this change.
