# Tasks

## 1. Ledger and server

- [ ] 1.1 Define the shared required name validator and versioned creation and rename facts. Persist active-name reservations and command receipts atomically on SQLite and PostgreSQL, with an explicit fresh-ledger compatibility policy.
- [ ] 1.2 Add authorized create, rename and exact name resolution. Carry the current name in verified discovery, directory and status. Verify that directory rows cannot supply authority and that foreign metadata never reaches diagnostics.
- [ ] 1.3 Exercise two same-Formation Teams, the 1/63-byte bounds, invalid names, concurrent create and rename collisions, old-name reuse after rename and close, cross-Operator reuse and ambiguity, failed writes with no effects, and replay and projection rebuild on both backends. Verify that renames retain seats, Tasks and Deliveries and that a Command ID cannot write after its target or intent changes.

## 2. CLI and release

- [ ] 2.1 Require `team create NAME`, add explicit `team rename`, and accept name or ID wherever a Team target is supported. Keep the source selector and own-seat defaults. Verify positional/flag agreement, closed-Team reads by ID, and immutable ID recovery after a name changes hands.
- [ ] 2.2 Display names and IDs together and add localized failure guidance with authorized ambiguity candidates. Update the CLI failure table, help/completion and current guides and skills. Exercise both languages, JSON and the emitted next commands with the actual CLI.
- [ ] 2.3 Document the fresh v0.0.3 ledger and matched-peer rollout. Regenerate any changed bindings and verify the checked-in output. Run OpenSpec strict, the workspace check and the disposable PostgreSQL tests when available, and record failures and skips.
