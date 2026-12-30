# Tasks

> Consolidated into [recover-commands-during-server-replacement](../2026-12-30-recover-commands-during-server-replacement/tasks.md) on 2026-12-28.

Shared entry covers the seven commands in the design. Seat operations
(`member add`, `member move`, `member delete`, and related picker
flows) retain their existing path. Their lower frequency does not
justify expanding preparation. Revisit only with a defined position
and authority for the picker read, preserving the authorized Command
ID lookup before target resolution and seating revision selection.


## 1. Baseline and shared policy

- [x] 1.1 Pin the baseline and fixtures from the PostgreSQL count record,
  including one and ten Teams. Move counting to one storage execution
  boundary shared by both entry RPCs and the command body. Verify that an
  extra non-history awaited query changes the real CLI invocation count
  and that phase totals reconcile without counting pooled background work.
- [x] 1.2 Define typed route modes, selectors and versioned normalization.
  Verify aliases/defaults normalize consistently, changed intent conflicts,
  and ordered inputs and exact Report bytes keep their semantics. Verify
  target selectors never select the actor and no new route silently invokes
  legacy negotiation.

## 2. Storage, proof and write boundary

- [x] 2.1 Derive placement identity from committed placement Events using
  shared full and suffix replay rules. Verify on SQLite and PostgreSQL with
  initial and additive seating, transfer, withdrawal, move-away-and-back
  before write admission and before a read decision, unrelated Events, and
  history written by the preceding compatible Server. Verify a post-lock read sees the
  previous writer's commit.
- [ ] 2.2 Add the versioned preparation and admission and regenerate bindings.
  Verify rejection on changed scope, origin, issuer, generation, revocation
  and gained/lost matches. Verify client-side re-observation prevents
  submission. Exercise concurrent reuse, TTLs below and above 30 seconds,
  expiry while waiting for the lock, and successful consumption before expiry
  with current authority checked at decision.
- [ ] 2.3 Add `admit_member_write_in_transaction` before command decisions
  in the existing write transaction. Keep live proof consumption in the
  synchronous Server callback. Verify exactly two writer acquisitions on
  the fresh Member write path, no nested transaction, post-lock authority,
  and the pre-commit veto on both engines.
- [ ] 2.4 Verify correlated proof and write outcomes independently under
  rejection, consumption followed by confirmed rollback, confirmed
  commit, authorized replay and lost acknowledgement. Verify proof stays
  spent after rollback and the records contain no credentials or payloads.

## 3. Reads, writes and recovery

- [ ] 3.1 Compare new and legacy read output, caller visibility, retained
  and expired bodies, and read errors. Commit Node revocation from another
  Server before the snapshot for a fresh read or initialized reader page,
  and while a proof-bearing write waits for the lock. Verify each rejects
  with no Team Event or local disconnect.
- [ ] 3.2 Return pinned resolved selectors before write dispatch and keep
  typed intent for retry. On both engines, lose the COMMIT reply and restart
  issuer and CLI. Cover a matching authorized range, a missing or
  insufficient range, and recovery using original explicit inputs. Verify
  unknown outcome without re-inference, no Report on a newly open Task,
  conflicting input, and legacy Report replay before fresh-body validation.
- [ ] 3.3 Commit Task cancellation while the proof-bearing write waits for
  the writer lock. Verify the admitted write uses current Task state and
  does not append a Report to the cancelled Task. Exercise both
  input-admission/cancellation orders, notice withdrawal, Worker replacement
  and crash before dispatch or first notice reservation. Verify no extra
  offer or input and unchanged handling of uncertain input and Event activation.
- [ ] 3.4 Land shared entry and its prepare-response capability contract
  before batched wait. Verify singleton reader scope, renewal, Progress
  positions and Result/error precedence. Check negotiation with no
  optional batch support and changing advertised limits, including below
  and above eight. Preserve singleton fallback and cursors.

## 4. Mixed versions, rollback and count verification

- [ ] 4.1 Pin the preceding supported and candidate CLI, Server and Worker
  builds and exercise their eight old/new combinations on both databases.
  Verify successful paths' chosen route, capabilities, scope, output,
  committed effects and authorization errors. Include two Servers with
  different versions, an issuer change between prepare and proof, a legacy
  writer changing a seat or revoking a Node, and unsupported versus
  auth/transport failure. Only confirmed absence may choose legacy before
  dispatch. An uncertain write keeps its original ID and inputs.
- [ ] 4.2 Verify rolling replacement and rollback with those builds. Retain
  the preceding binary, redacted reconciliation inputs, restorable
  configuration and a consistent backup. Drain or classify in-flight
  calls and reopen the current Ledger with the preceding Server. Check
  stable Event bytes, reader activation, report retention, replay and
  unknown outcomes. Verify backup recovery separately on a disposable DB.
- [ ] 4.3 Capture before/after storage counts by command, separate from RPCs,
  pings and asynchronous traffic. Count admission in the write transaction
  and count its begin, lock and finish once. Compare create and Report
  writes against the 12–14 and 11–13 warm-path estimates. Verify per-page wait
  counts and separate entry, inferred selection, replay and fallback counts.
  Record representative budgets, retained extra operations, row/byte volume,
  replay and lock occupancy. Verify reader renewal under contention.
- [ ] 4.4 Run the workspace check and
  `mise exec -- .config/openspec-ci validate --all --strict`; record results.
  Remote latency remains pending until isolated test resources and a
  preregistered shared-entry comparison are available.
