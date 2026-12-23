## 1. Reproduce the failures

- [ ] 1.1 In isolated storage, reproduce rejected replacement against a fresh Ledger at the same origin and the missing local recovery command.
- [ ] 1.2 Reproduce rejected managed Receipt attachment with an old persisted Node and a new verified child. Assert that old evidence remains isolated.

## 2. Restore the workflow

- [ ] 2.1 Implement the origin-scoped local forget command with JSON and English and Japanese output. Verify that the old credential no longer blocks an approved join and that unrelated credentials remain available.
- [ ] 2.2 Attach the new verified child to its Node's queue. Verify that a competing child fails while the old child is active and that the old Node can recover its own saved evidence.
- [ ] 2.3 Document the fresh-Ledger sequence and its distinction from ordinary credential replacement. Run the two regressions and one workspace check with no retries.
