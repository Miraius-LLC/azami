# Tasks

## 1. Ledger and server

- [ ] 1.1 Define the shared required name validator and versioned creation and rename facts. Persist active-name reservations and command receipts atomically on SQLite and PostgreSQL, with an explicit fresh-ledger compatibility policy.
- [ ] 1.2 Add authorized create, rename and exact name resolution. Carry the current name in verified discovery, directory and status. Verify that directory rows cannot supply authority and that foreign metadata never reaches diagnostics.
- [ ] 1.3 Exercise two same-Formation Teams, the 1/63-byte bounds, invalid names, concurrent create and rename collisions, old-name reuse after rename and close, cross-Operator reuse and ambiguity, failed writes with no effects, and replay and projection rebuild on both backends. Verify that renames retain seats, Tasks and Deliveries and that a Command ID cannot write after its target or intent changes.
- [ ] 1.4 Exercise rename receipt lookup after current authority and before the new-write active check. Cover a committed rename followed by close and reuse, an original owning Operator replay, an uncommitted attempt with close and reuse followed by an ID-based refusal, and loss of the original coordinator seat on active and closed Teams. Check both Teams' histories and name reservations for unintended changes.
- [ ] 1.5 Record the Member placement Event ID and verify it during rename and receipt replay. Test a move away and back to the same Role, a placement change before commit, and credential renewal without a placement change.

## 2. CLI and release

- [ ] 2.1 Require `team create NAME` and distinguish name-based inspection from immutable-ID rename writes. Keep other Team selectors, source selection and own-seat defaults. Verify positional/flag agreement and reject a name in either slot before submitting a rename RPC. After an uncommitted ID-confirmed rename and name reuse, run the same name-based line and verify zero rename RPCs and no changes to either Team. Verify closed-Team reads and recovery by original ID.
- [ ] 2.2 Display names and IDs together and add localized failure guidance with authorized ambiguity candidates. Update the CLI failure table, help/completion and current guides and skills. Exercise both languages, JSON and the emitted next commands with the actual CLI.
- [ ] 2.3 Exercise opaque ID selectors whose contents fail the name grammar. Verify ambiguous guidance replaces existing target inputs and that inspection commands shell-quote IDs, including IDs with spaces or punctuation. Verify uncertain recovery uses the original ID and Command ID and preserves `--operator`, and an unknown original ID stops the workflow. For a lost seat, test separate Operator inspection without a credential switch. A status name by itself must never be offered as evidence that a Command ID committed.
- [ ] 2.4 Document the fresh v0.0.3 ledger and matched-peer rollout. Regenerate any changed bindings and verify the checked-in output. Run OpenSpec strict, the workspace check and the disposable PostgreSQL tests when available, and record failures and skips.
