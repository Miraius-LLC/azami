# Seating a fresh Codex pane

## Observed behavior

The fixture ran Codex CLI 0.177.4, Herdr 0.9.5, and the Azami binary at
`1dcd04cf`. The task base `6e8eb417` changes only the workspace check's
ignored-test inventory. The fixture used an isolated home, Herdr session,
Azami Server, Worker, and SQLite ledger. The Codex model endpoint was
loopback and unavailable. No real credentials or external model service
were used.
Herdr's Codex integration and a probe hook ran with hook trust bypassed
only in the fixture. The probe recorded event names and session identity.

| Condition | Codex and Herdr | Azami |
| --- | --- | --- |
| Interactive launch with no prompt | Codex was idle. An internal thread ID existed, but the hook probe had no events, the thread database had no row, and the rollout directory had no file. Herdr detected Codex and returned no `agent_session`. Standalone `codex queue` for the exact ID refused with `no rollout found`. | Team creation with that pane as coordinator exited 5 with `seat_identity_pending`. |
| A fixture prompt supplied as Codex's launch argument | `SessionStart` with source `startup` preceded `UserPromptSubmit`. Both carried the same ID. Herdr returned that ID from `herdr:codex`, and the corresponding rollout appeared. Standalone queue accepted a fixture message. | The same Team creation command, selecting the new fixture pane, exited 0. |
| A blank TUI connected to a private App Server Unix socket | Before a turn, `thread/loaded/list` found one live thread, with no rollout and no Herdr session. Both `thread/queue/add` on that App Server and, in a separate fresh TUI, `codex queue --remote unix://…` accepted the first fixture message. The TUI began the turn, both hooks ran, and Herdr and the new rollout showed the same ID that the queue targeted. | This verifies a native first-message transport. The Azami fixture used its existing seating rules. |

The first-turn comparison launches Codex with a positional fixture
argument. It does not write into the Codex input field. The private
App Server probe uses that server's native queue for the first turn.
Successful queue responses and turn-start evidence were observed. Model
completion was outside the fixture.

A separate Codex CLI 0.178.0 check ran two isolated terminal launches
against an unavailable loopback model endpoint. Before exit, the blank
launch had zero `SessionStart` events, zero `UserPromptSubmit` events and
zero rollouts. The launch with a positional fixture prompt had one event
of each kind, in that order, and one rollout. Both hooks carried a session
ID. This recheck did not run Herdr or Azami.

Herdr's Codex integration already installs a `SessionStart` hook. At
first turn it calls `pane.report_agent_session` with the pane and the
Codex ID. [Codex hooks](https://learn.chatgpt.com/docs/hooks#sessionstart)
define that event and its payload. The stock interactive startup timing
above is the observed behavior of the tested version.
[Codex App Server](https://learn.chatgpt.com/docs/app-server#protocol)
documents the Unix socket transport and the loaded thread query.

## Azami boundary

Herdr observation accepts a nonempty agent session of kind `id` and
namespaces it by source and agent
([`observation.rs`](../../plugins/herdr/src/observation.rs), lines 381–414).
The Server emits a binding revision only for a current observation with
a session. It checks the same revision against Node, pane, and session at
seating ([`registry.rs`](../../apps/server/src/workers/registry.rs),
lines 754–791). The CLI recognizes the missing-session refusal
([`seating_target.rs`](../../apps/cli/src/seating_target.rs), lines 46–73).
Delivery checks the live binding again before queuing the exact native
ID ([`delivery.rs`](../../apps/worker/src/delivery.rs), lines 1597–1654).
An internal UUID on disk supplies neither a verified pane binding nor
an addressable standalone queue.

An enrolled Team creator previously received only vacant panes with a
binding revision. The filtering hid pending panes from label resolution
and made an initial seat look like an invalid label. Pending observations
can pass the same enrollment and vacancy filters for diagnosis without
supplying a binding revision. Team creation and Member addition report
any other selection error first. If pending identity alone blocks a
batch, the CLI lists every blocked Role and pane together and asks each
pane's user to complete the first turn.

## Smallest safe change

The smallest change to the existing Azami workflow is for Codex and
Herdr to publish the verified pane session before the first turn and
make the same session addressable by the native queue at that point.
With both upstream guarantees in place, Azami can retain its seating,
delivery, and receipt contracts. A second hook for the same event would
have the same first-turn dependency in the tested version.

If Azami must provide the launch path, use a private per-pane App Server
endpoint and reuse `codex queue --remote` for the actual Task text.
The launch integration must identify the exact TUI thread and publish
it as the existing pane session, scoped to that pane and launch lifetime.
The Worker must verify the same endpoint and session before input.
A single loaded thread was sufficient for this isolated probe. It
does not establish which thread is in the foreground of a user's pane.
The integration must cover tab or thread changes and pane replacement.

Keep the existing binding revision and input admission checks. Refuse or
defer stale, unavailable, and ambiguous routes. Keep submission outcomes
distinct from a later hook receipt, and preserve the existing treatment of
unknown submissions. The acceptance case should seat a blank pane, deliver
its real first Task once through the native queue, and verify the receipt.
Add a replacement case between seating and delivery to prove the other
thread receives nothing. Launch ownership and endpoint verification need
design and review before this path can ship.
