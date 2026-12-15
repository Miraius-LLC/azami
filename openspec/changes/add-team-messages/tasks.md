# Tasks

## Immutable-ID storage slice

- [x] Implement the storage portions of 1.1–1.4 and 2.1 with immutable
  Team IDs, a verified source placement, and no native notice registration.
  The SQLite and PostgreSQL contract exercises the private inbox and exact
  reads, authorization, atomic rollback and replay, seat changes, quota
  rejection, expiry, and Operator and Node boundaries.
- [ ] Finish source selection and name allocation pinning at the server
  boundary. Exercise name reuse, missing and ambiguous source selection,
  detailed read and write fence interleavings, and the integrated
  response-loss paths once the new protocol operations are available.
- [x] Exercise immutable-ID discovery, cross-Node CLI write, restart before
  reservation, body-free native socket handoff, scoped read, and lookup
  after unconfirmed input on SQLite and PostgreSQL.
- [x] Use the shared Team name resolver and pin its allocation Event.
  On both databases, upgrade an active unnamed Team from each side of the
  Team naming migration, preserve its history, and send and reply by name
  and immutable ID. Reject a preparation if its destination name is
  released and reacquired.

## 1. Authorization and durable write

- [ ] 1.1 Reuse verified seat selection and the Team name resolver to pin one
  recipient. Exercise every allowed route, an ambiguous actor, a foreign
  Operator, an ordinary cross-Team sender, a Worker or Operator credential,
  a closed Team, and the two route words used as Team names.
- [ ] 1.2 Add the versioned Message fact, private content, atomic inbox entry
  and command result. Test SQLite and PostgreSQL rollback and concurrent
  writes. Use deterministic barriers for name reuse by another Team and by
  the original Team, seat changes away and back, Team closure, and Node
  revocation at the write fence.
- [ ] 1.3 Enforce body validation, retention and atomic sender and recipient
  limits and both stored-body budgets. Race concurrent writes for the last
  capacity and check that rejection leaves no Message or notice. Use a
  controlled clock to test the rate window, exact expiry, and capacity
  restored by deletion. Test oversize and recognized credentials through direct Server
  and CLI entry points, including absence of submitted text in diagnostics.
- [ ] 1.4 Implement scoped receipt lookup and pinned command submission.
  Test response loss after commit, submission that never arrives, and a
  rollback whose failure response is lost. Use a controlled clock and fence
  contention to cover both commit-first and closure-first orders, deadline
  rejection before cleanup, and delayed submission after removal and restart.
  Fill the sender and Server open caps separately. Verify that commit or
  closure frees a slot immediately and that a removed preparation cannot
  be reopened. Test changed intent, source seat changes, missing or foreign
  outcomes, and receipt survival after body expiry. Assert that open
  preparations give pending, removed preparations give unavailable with
  manual confirmation guidance, and lookup never writes or offers a resend.

## 2. Read and command surface

- [ ] 2.1 Implement the endpoint-scoped inbox and exact read. Test stable
  pagination under concurrent inserts, page token misuse, private reads
  after role transfer, authorized same-Member reseating, expired content,
  and retrieval when no native notice is available. Race both inbox and
  exact reads with seat or Node revocation on both sides of the authorization
  snapshot. Verify that an earlier invalidation denies the read and a later
  one applies to the next read, including the next page.
- [ ] 2.2 Wire the two verbs, help, completion, and bilingual typed failures.
  Update the command and failure conventions. Verify body-free write output,
  safe terminal rendering and JSON, help for transcript retention, explicit
  targeting, ambiguous seat rejection, and rejection of a destination or body
  in lookup mode. Check code, exit, retry safety, and that every supplied
  next command parses in its intended mode.

## 3. Optional native notice

- [ ] 3.1 Add the Message notice purpose and persist its registration or skip
  reason with the original write. Verify protocol regeneration and the
  storage compatibility declaration. Test quota races, capacity skips,
  expiry, and the ordinary Task queue budget.
- [ ] 3.2 Reuse the admission, generation and native route fences with the
  pinned Message recipient. Exercise Codex and Claude adapters with
  disposable fixtures. Check a moved recipient, stale coordinator, and
  lost confirmation after native input. Assert one possible submission,
  a body-free notice and logs, and no effect on read or Task state.
- [ ] 3.3 Implement durable startup and reconnect discovery with the shared
  conditional first reservation. Stop the Server immediately after commit
  and before first reservation, reopen the same ledger, and reconnect the
  Worker. Count one Message and one native input separately. Check the
  original Delivery ID and one reservation even when scans race normal
  dispatch. Cover expiry and endpoint invalidation before reservation with
  the Worker offline, and temporarily unavailable capacity. Lose native
  input confirmation in a separate run and verify no second input on restart
  or reconnect.
- [ ] 3.4 Use the authorized receipt lookup to project the current durable
  notice state. Reconcile a previously pending notice after expiry and
  suppression using the same Command ID. Assert recorded plus the new
  notice state, private inbox guidance without a read or reply claim, and
  no new Message, reservation, or native input.

## 4. Integrated verification

- [ ] Move Message read and explicit Command ID lookup to shared Formation
  entry. Verify one connection and two RPCs, seat revocation, recovery
  across replacement, and no writes during lookup.
- [ ] Follow-up: move new Message sends to shared entry and remove the
  dedicated RPC and header. Verify one connection and two RPCs, no
  reservation on proof issuance failure, no new reservation after the ID
  is known, and the Message and Report byte limits.
- [ ] 4.1 Exercise seated Member to coordinator, coordinator to Member, and
  cross-Node coordinator to coordinator through matching CLI, Server and
  Worker builds. For cross-Node delivery, assert a distinctive test body
  is absent from every Worker-bound RPC for the notice. Execute the exact
  read command from the notice in the original recipient's verified seat
  and verify the body. Run the same command as a different Member and as a
  successor in that seat to verify they receive neither body nor existence
  information. Check that native deferral still leaves the original body in
  the inbox and that lookup by Command ID does not send again. Run the
  workspace check and strict OpenSpec validation.
