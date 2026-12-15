# Tasks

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
  contention to test pending, sealed non-commit, commit before sealing, a
  late submission after sealing or cleanup, Server restart, and missing or
  foreign outcomes. Test changed intent, source seat changes, preparation
  caps, and receipt survival after body expiry. Fill the sender and Server
  open caps separately. Seal an attempt and verify immediate admission of
  a new preparation and authorized lookup of the old Command ID without
  advancing the clock 24 hours. Saturate both terminal caps to verify that
  sealing still frees open slots, the latest outcome remains available, and
  evicted outcomes return unavailable and cannot accept delayed submissions.
  Assert that lookup is read-only
  and never offers a resend for an unknown or terminal outcome.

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
  storage compatibility declaration. Test recovery before reservation,
  quota races, capacity skips, expiry, and the ordinary Task queue budget.
- [ ] 3.2 Reuse the admission, generation and native route fences with the
  pinned Message recipient. Exercise Codex and Claude adapters with
  disposable fixtures. Check a moved recipient, stale coordinator, and
  lost confirmation after native input. Assert one possible submission,
  a body-free notice and logs, and no effect on read or Task state.

## 4. Integrated verification

- [ ] 4.1 Exercise seated Member to coordinator, coordinator to Member, and
  cross-Node coordinator to coordinator through matching CLI, Server and
  Worker builds. Check that native deferral still leaves the original
  body in the inbox and that a retry by Command ID does not send again.
  Run the workspace check and strict OpenSpec validation.
