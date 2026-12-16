## 1. Restore the verified placement

- [ ] 1.1 Add exact replacement references and the explicit coordinator action. Verify current same-Node selection, changed pane identifiers, stale or copied references, duplicate labels, absent proof, and coordinator or Node revocation.
- [ ] 1.2 Add the versioned same-Member transition under the existing writer fence. Test replay, same-ID retry, an old credential after replacement, both DBs and the Ledger reader gate.

## 2. Continue open Tasks

- [ ] 2.1 Repair only provably unsubmitted Task Delivery in the placement transaction. Test both orders against old admission and cancellation, definitive non-submission, abandoned and unresolved input, prior reports, replay and late Receipts.
- [ ] 2.2 In a disposable reboot fixture, keep a Claude coordinator seat and recover four restarted Codex Members. Verify their Member and Task IDs remain, only eligible Tasks get a new Delivery, and blank unverified windows are refused. Confirm the new seats can read existing Tasks and write reports.
