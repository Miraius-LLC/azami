# Tasks

## 1. Message reference and notice

- [x] 1.1 Add typed reference parsing and validate the existing full-ID paths. Reuse the shared Formation read and its authorization snapshot.
- [ ] 1.2 Select an indexed Message prefix lookup on SQLite and PostgreSQL. Preserve expired identity metadata, bound the query, and confirm the statement and row counts against the full-ID read before selecting the implementation. Follow the experiment guide if comparing performance.
- [x] 1.3 Derive eligible short Message commands in the existing Worker notice path. Test the full fallback for missing, multiple, or different Teams in the recipient window. Test sent and received reads, unauthorized lookup, collisions with expired metadata, and pointer-only fallback frames on both backends.
- [ ] 1.4 Introduce a collision after a short notice is emitted. Verify the recipient can find the original full Message ID through a later authorized JSON inbox page and the sender can reconcile with the original full Command ID and empty stdin without sending again.

## 2. Task references and command syntax

- [ ] 2.1 Resolve Task references across all retained Teams and states, using the existing authority for the selected Team. Test custom full IDs, hidden collisions without identity or count disclosures, mixed full and short wait targets, and closed, canceled, or expired matches. Test Team A and Team B with the same eight digits, move the caller from A to B, and verify the old short reference cannot read, wait for, or write to B's Task. Include duplicate full Task IDs in different Teams.
- [ ] 2.2 Pin the full Task IDs and immutable Team at Prepare and reuse them for Execute, wait continuations, and reconciliation. Exercise an inferred Team, a seat move between Prepare and Execute, a closed Task and an uncertain Report outcome using the pinned originals.
- [x] 2.3 Add the explicit positional Message Member selector and the planned short flags. Exercise existing spellings, conflicting selectors, immutable Team scopes, and stdin rejection on Message reconciliation.

## 3. Output and verification

- [x] 3.1 Update notices, the Task Delivery template, help, Agent skills, and recovery examples in English and Japanese. Exercise short and full forms and preserve canonical JSON identities. Count only the command lines that actually shrink, keeping existing report, paging, and wait payloads.
- [x] 3.2 Verify generated protocol artifacts if needed, strict OpenSpec, and the normal workspace and PostgreSQL gates. Exercise older stored identities and verify that an offer without short-reference eligibility uses full commands.
- [x] 3.3 Shorten routine native notice text and its marker. Pin scoped and unscoped notices, eight-digit registration and full-ID fallback, admission-bound receipt verification, and malformed marker handling. Record character counts with rendered examples.
- [x] 3.4 Send eligible private bodies to Codex after admission and keep Claude Code notices body-free. Verify both routes, the abbreviated sender label, and TurnStarted evidence.
- [x] 3.5 Reuse the Message prefix lookup for ordinary recorded sends. Preserve canonical Command IDs in recovery commands and successful output.
- [x] 3.6 Resolve short announcement lookups for both sender modes, retain the canonical ID, and verify existing v3 receipt compatibility.
