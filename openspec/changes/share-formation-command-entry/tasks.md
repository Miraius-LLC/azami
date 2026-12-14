# Tasks

## 1. Baseline and shared policy

- [ ] 1.1 Refresh the PostgreSQL baseline on the integration revision using
  the registered one-Team fixture and the added ended-Team cohort. Verify
  entry/body counts reconcile with the per-command totals and preserve the
  raw count artifact and normalized outputs.
- [ ] 1.2 Define explicit command entry modes and typed intent/selector
  policies. Verify that the command matrix separates acting Member from
  target and that unregistered or mismatched routes fail closed. Cover
  no-seat, ambiguous-seat, multi-context inspection, ended-coordinator and
  explicit Operator cases.

## 2. Storage and protocol

- [ ] 2.1 Implement named storage reads for verified Worker registration and
  the complete eligible candidate set inside the established writer fence.
  Verify SQLite and PostgreSQL against the same fixture, including a writer
  committing before a waiting reader acquires the lock, and safe tail or
  replay when the Event position advances.
- [ ] 2.2 Add versioned preparation and admission in the new Member entry
  route, sharing the existing evidence and typed errors. Regenerate
  protocol bindings and run the generated-binding test. Exercise scope
  substitution, expiry, concurrent reuse, wrong issuer, stale local
  observation, newly ambiguous selection, seat movement and Worker
  revocation with controllable state transitions.
- [ ] 2.3 Wire legacy and new entry to the same authorized handlers. Verify
  new client/new Server, old client/new Server, new client/old Server and
  issuing Server replacement, including no downgrade after rejected or
  uncertain execution.

## 3. Commands and concurrency

- [ ] 3.1 Route reads, seat inspection and the initialized report reader
  through shared entry. Compare output, visibility, retained/expired
  bodies and read errors with legacy fixtures. Verify earlier wait
  matches beat later failures, renewal preserves the same seat and
  cursors, and a Result below the Progress cursor remains observable.
- [ ] 3.2 Route mutations through shared entry without replacing
  intent-specific checks and the final Worker check. On both databases,
  inject a lost commit reply, expire a proof with an in-flight retry, and
  move the original target or actor. Verify fresh proof with the same
  Command ID reconciles the original intent, conflicting input fails,
  and an inferred Task is never silently substituted. Include replay
  of an existing historical report rejected by fresh-body validation.
- [ ] 3.3 Exercise cancellation/admission in both writer orders, seat
  move and notice withdrawal, Worker replacement after commit and crash
  before dispatch or first notice reservation. Verify no extra offer or
  input, retained uncertain-input evidence, and unchanged reader Event
  activation behavior on both engines.
- [ ] 3.4 Run the mixed-version matrix against persisted fixtures and
  roll back to the preceding compatible Server with old clients and
  Workers. Verify existing schema and Event bytes, reader version gates,
  authorized replay, stable errors and Command ID outcomes.

## 4. Count regression and integration verification

- [ ] 4.1 Capture before/after entry and body counts by command on disposable
  PostgreSQL. Verify the counter detects a deliberate extra awaited query.
  Record observed budgets for representative successful paths and report
  other paths separately, including fallback, initialized wait, many
  Teams and revoked seats. Attribute row/byte volume, replay and writer
  occupancy separately, and verify reader lease renewal under contention.
- [ ] 4.2 Run the workspace check and
  `mise exec -- .config/openspec-ci validate --all --strict`; record actual
  passes and skips. Record that remote latency is pending until an isolated
  ai-lab fixture is available and the shared-entry comparison is preregistered.
