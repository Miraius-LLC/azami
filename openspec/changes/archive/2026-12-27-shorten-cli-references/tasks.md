# Tasks

## 1. Message reference and notice

- [x] 1.1 Add typed reference parsing and validate the existing full-ID paths. Reuse the shared Formation read and its authorization snapshot.
- [x] 1.2 Select an indexed Message prefix lookup on SQLite and PostgreSQL. Preserve expired identity metadata, bound the query, and confirm the statement and row counts against the full-ID read before selecting the implementation. Follow the experiment guide if comparing performance.
- [x] 1.3 Derive eligible short Message commands in the existing Worker notice path. Test the full fallback for missing, multiple, or different Teams in the recipient window. Test sent and received reads, unauthorized lookup, collisions with expired metadata, and pointer-only fallback frames on both backends.

## 2. Task references and command syntax

- [x] 2.1 Resolve Task references across all retained Teams and states, using the existing authority for the selected Team. Test custom full IDs, mixed full and short wait targets, and closed, canceled, or expired matches.
- [x] 2.2 Pin the full Task IDs and immutable Team at Prepare and reuse them for Execute, wait continuations, and reconciliation. Exercise an inferred Team, a seat move between Prepare and Execute, a closed Task and an uncertain Report outcome using the pinned originals.
- [x] 2.3 Add the explicit positional Message Member selector and the planned short flags. Exercise existing spellings, conflicting selectors, immutable Team scopes, and stdin rejection on Message reconciliation.

## 3. Output and verification

- [x] 3.1 Update notices, the Task Delivery template, help, Agent skills, and recovery examples in English and Japanese. Exercise short and full forms and preserve canonical JSON identities. Count only the command lines that actually shrink, keeping existing report, paging, and wait payloads.
- [x] 3.2 Verify generated protocol artifacts if needed, strict OpenSpec, and the normal workspace and PostgreSQL gates. Exercise older stored identities and verify that an offer without short-reference eligibility uses full commands.
- [x] 3.3 Shorten routine native notice text and its marker. Pin scoped and unscoped notices, eight-digit registration and full-ID fallback, admission-bound receipt verification, and malformed marker handling. Record character counts with rendered examples.
- [x] 3.4 Send eligible private bodies to Codex after admission and keep Claude Code notices body-free. Verify both routes, the abbreviated sender label, and TurnStarted evidence.
- [x] 3.5 Reuse the Message prefix lookup for ordinary recorded sends. Preserve canonical Command IDs in recovery commands and successful output.
- [x] 3.6 Resolve short announcement lookups for both sender modes, retain the canonical ID, and verify existing v3 receipt compatibility.

## Closeout evidence

- The [prefix lookup record](../../../../docs/experiments/storage/short-message-prefix-lookup.md)
  records the exact and abbreviated paths on SQLite and PostgreSQL 19.
- `mixed_wait_references_pin_one_canonical_target` checks that the full
  ID and its short spelling become one target in Prepare and its reader.
  The retained identity and cross-Team refusal are exercised by
  `a_short_task_reference_cannot_follow_a_seat_to_another_team`.
- `lost_short_report_reply_recovers_the_original_task_once` removes the
  committed response, checks the reconciling call and canonical history
  command, and reads exactly one Report on the original Task.
