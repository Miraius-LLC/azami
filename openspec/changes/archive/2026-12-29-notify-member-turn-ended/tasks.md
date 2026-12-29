# Tasks

## 1. Confirmed window loss and notice delivery

- [x] 1.4 Reuse existing Message and Delivery persistence on SQLite and
  PostgreSQL. Verify zero supplemental records when existing rows
  can explain an addressed route, handoff, failure or expiry. Test
  the minimal facts for no coordinator, missing placement and
  otherwise lost evidence at body removal. Verify identity reuse on
  duplicate observations and recovery after COMMIT before wake,
  the send cutoff, Team-end behavior and retention with Team history.
Stage 1 verification uses a real disposable Linux PTY hangup and the
Server's Worker observation RPC. The 30-window fixture records no
notice across Worker replacement or an observation gap and uses both
the complete host layout and the native close report for positive
cases. The SQLite and PostgreSQL 19 fixture covers duplicate
observation, pending placement, reopening the Ledger, promotion to one
Message, body sweep, retargeting after verified non-submission, and
preservation of the previous recipient and input reference on unknown
outcome. It also covers expiry before addressing, Team closure with a
pending fact, and absence of a second notice about an unsuccessful
notice. The Server fixture compares the coordinator and Operator status
views. The storage fixture discards the acknowledgement after an
addressed notice commits, opens a new connection, and verifies the
original Command range and one waiting Message. A confirmed Codex
queue admission before turn start keeps its old recipient and input
reference across Role rotation. The original Member can still read
the sent Message and its body after that rotation, and the Server
fixture reads the original author's Report body through Task history.
A named Team read retains its notice set when a Task cancellation
commits during the read.
The shared fixture replays that cancellation, seats a new Member,
and records a notice for new work before ending the Team. The legacy
path rejects an offer with a different window, reports an admitted
notice as unconfirmed until a Receipt exists, and shows it as handed
off after its body expires.

- **1.4 verified on SQLite and PostgreSQL:** The shared fixture asserts that
  addressed notices have no supplemental rows. It records missing placement
  and preserves a seeded no-coordinator reason after placement. Current
  seating commands require a coordinator.
- **1.5 verified on SQLite:** A direct offer that has no response keeps
  its original recipient and reference across coordinator rotation
  and Ledger reopen. The replacement coordinator cannot claim it.
  The same fixture covers proven non-submission, accepted input before
  turn start, and explicitly unknown input.

## 2. Unanswered published Task recovery check

- [x] 2.1 Verify that an unanswered published read-only recovery check releases its slot once when expiry consumes it and ordinary recovery can issue a new check. Verify that an in-progress response owns its slot across expiry, including when it reports capacity or placement waiting.
- [x] 2.2 Verify that an unpolled subscription, an unarmed schedule after restart, and a retired or superseded check grant no new input authority. Preserve the existing display for capacity waits and unknown input outcomes. An expired check does not generate a missed-check notice.

## 3. Verified turn completion

See [next-release verification](../../../../docs/roadmap/v0-0-3.md#next-release-verification).
