# Tasks

## 1. Prepare and verify rollout

- [ ] 1.1 Rehearse the inspection on isolated macOS and Linux endpoints.
  Review the cutoff and rollback matrix separately from the code review.
- [ ] 1.2 After the approved Ledger cutover, apply the endpoint inspection
  to each in-scope account. Confirm old work is settled or preserve the old
  pair and hold the affected removal.

## 2. Managed Worker and service

- [ ] 2.1 (M4) Exercise old, unknown and current definitions in the
  launchd and systemd fixtures. Rehearse the old build's repair and
  check effective configuration, manager state and repeated install.
- [ ] 2.2 (M2) Verify the supported host/child update and rollback matrix
  after the M4 endpoint checks. Retire v1/v2 child negotiation and cover
  the retained host control, replacement failure, and ordinary and late
  Receipt forwarding across child restart.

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
  points, explicit deployment, optional absence and redaction.

## 5. Verify the combined candidate

- [ ] 5.1 Run the actual first-deployment Server replacement on SQLite
  and PostgreSQL. Verify Ready, authenticated reads, and retained
  activation metadata. Run the current Delivery and managed-restart tests.
- [ ] 5.2 Verify documented repair using the corresponding old build,
  approved rollback without evidence replay across Ledgers, and current
  install and delivery behavior on macOS and Linux.
