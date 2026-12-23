# Tasks

## 1. Prepare and verify rollout

- [ ] 1.1 Rehearse the inspection on isolated macOS and Linux endpoints.
  Review the cutoff and rollback matrix separately from the code review.
- [ ] 1.2 After the approved Ledger cutover, apply the endpoint inspection
  to each in-scope account. Confirm old work is settled or preserve the old
  pair and hold the affected removal.

## 2. Managed Worker and service

- [ ] 2.1 (M4) Exercise retired, supported single-process, unowned and
  managed definitions on launchd and systemd. Cover originating-build
  repair for retired definitions, existing restart or live replacement
  as applicable, effective configuration, manager state and repeat install.
- [ ] 2.2 (M2 and M4) With a managed host running, replace and roll back
  its child between builds that implement the same contract. Verify host
  control and ordinary and late Receipts through the same listener.
  Confirm a different contract is refused before Prepare and the
  running child stays active. For an update or rollback across
  contracts, restart the host and child from the selected build and
  verify forwarding of pending Receipts.

## 3. Native hooks and markers

- [ ] 3.1 (M3) Inventory actual hook producers and consumers. Remove
  independently obsolete entry points or wire forms only after proving
  the current and rollback contracts. Cover both provider configurations,
  verified old uninstall, unknown ownership, ACK loss and retry.
- [ ] 3.2 (M1) After M3 convergence and original Delivery reconciliation,
  remove v1 success. Prove v2 and v3 positives and a retired/malformed
  marker refusal without input or a new Receipt.

## 4. Global configuration

- [ ] 4.1 (O) Verify selected global layers and effective target before
  and after applying the existing migration. Replace unversioned global
  acceptance with a typed refusal. Cover both layers and all entry
  points, explicit deployment, optional absence and redaction. Exercise
  a Worker using only saved `worker-origin` and a Server whose explicit
  deployment file overrides `database_url` in both legacy global files.
  Remove both global DB keys before versioning the files. Verify the same
  Worker origin and effective database before and after conversion for
  Server startup and explicit migration, with the same arguments and environment.

## 5. Verify the combined candidate

- [ ] 5.1 Run the actual first-deployment Server replacement on SQLite
  and PostgreSQL. Verify Ready, authenticated reads, and retained
  activation metadata. Run the current Delivery and managed-restart tests.
- [ ] 5.2 Verify documented repair using the corresponding old build,
  approved rollback without evidence replay across Ledgers, and current
  install and delivery behavior on macOS and Linux.
