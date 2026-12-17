# Tasks

## 1. Message reference and notice

- [ ] 1.1 Add typed reference parsing and validate the existing full-ID paths. Reuse the shared Formation read and its authorization snapshot.
- [ ] 1.2 Select an indexed Message prefix lookup on SQLite and PostgreSQL. Preserve expired identity metadata, bound the query, and confirm the statement and row counts against the full-ID read before selecting the implementation. Follow the experiment guide if comparing performance.
- [ ] 1.3 Derive eligible short Message commands in the existing Worker notice path. Test missing seats, multiple seats, cross-Team and unauthorized lookup, sent and received Messages, collision with expired metadata, the full fallback, and unchanged body-free handoff frames on both backends.

## 2. Task references and command syntax

- [ ] 2.1 Resolve Task references against all retained tasks in the selected Team. Test custom full IDs, authorized and hidden collisions, mixed full and short wait targets, and closed or canceled matches.
- [ ] 2.2 Pin resolved full identities in wait continuations and first Report preparations. Exercise a changed seat, closed Task, and uncertain Report outcome using the pinned originals.
- [ ] 2.3 Add the explicit positional Message Member selector and the planned short flags. Exercise existing spellings, conflicting selectors, immutable Team scopes, and stdin rejection on Message reconciliation.

## 3. Output and verification

- [ ] 3.1 Update text output, help, Agent skills, and recovery examples in English and Japanese. Keep stable JSON identity fields and the existing report, paging, and wait payloads. Compare the changed examples with the command length survey.
- [ ] 3.2 Verify generated protocol artifacts if needed, strict OpenSpec, and the normal workspace and PostgreSQL gates. Exercise older stored identities and any supported mix that may receive full or short notice commands.
