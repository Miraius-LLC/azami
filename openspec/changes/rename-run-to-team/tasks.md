# Tasks

## 1. Resolve the public cutover contract

- [ ] 1.1 Record the access-policy investigation for member coordinator/list, including caller/target selection, visible fields and denied/absent/ended outcomes; verify authorization scenarios are approved before implementing those two entries.
- [ ] 1.2 Inventory all public commands, selectors, JSON fields/enum values and error codes and record the explicit old/new mapping; verify each existing output fixture has a mapped or deliberately unchanged contract.
- [ ] 1.3 Coordinate with show-run-member-status and confirm one owner for its projection, renderer and visibility tests; verify this change only adds entry-point selection and terminology.

- [ ] 1.4 Implement the design's complete selector table as a shared argument contract; verify all team/member/task/pane/skills leaves, self defaults, zero/multiple/partial seats, cross-Team actor/target separation, explicit Operator mode, preserved bindings, unique owned Task defaults, symbolic Member targets, and equal/conflicting positional forms. Update setup/recovery examples and JSON selected-context fixtures with the same candidate.

- [ ] 1.5 Inventory literal Member IDs colliding with self/coordinator and specify an unambiguous migration/representation before implementation; verify no stored identity is rewritten or silently redirected. Verify content options and stdin normalization preserve existing command fingerprints.

## 2. Rename behind frozen boundaries

- [ ] 2.1 Rename live domain/application Run identifiers to Team and update CONTEXT.md and current architecture prose; verify frozen storage/transport DTOs remain explicit and historical records are untouched.
- [ ] 2.2 Preserve Formation snapshots, run: ID generation, event payloads and fingerprints; verify historical SQLite replay and recorded creation retry before/after Team end, including stored command receipts.
- [ ] 2.3 Verify disposable PostgreSQL replay and old/new client-server combinations, and compare regenerated protocol bindings with tracked output; record any unavailable environment as unexecuted rather than passing.

## 3. Ship the public interface together

- [ ] 3.1 Implement team commands, --team and member self, with parser/help/locales/completion tests for valid syntax and rejection of legacy spellings; preserve selector inference, binding checks and all seating/replay tests.
- [ ] 3.2 Implement explicit public JSON/error mappings; verify frozen IDs, user text, numbers, exit statuses and retry_safe do not change using golden fixtures.
- [ ] 3.3 Implement targeted Member reads through the shared authorized overview; test self/other/nonexistent/reserved targets, both authority modes, ambiguous seats, unsupported servers and ended Teams with no information disclosure.
- [ ] 3.4 Update Worker delivery, skill sources, recovery commands, docs and upgrade/rollback instructions for task report and member inbox; parse every example and exercise a delivered report without rewriting stored Task bodies.

- [ ] 3.5 Add the capability-gated active-Team directory RPC and CLI with bounded pagination; test all authority classes, same-owner visibility and cross-owner denial, lifecycle, multiple Teams per Formation, failed pages and unsupported servers. Verify generated bindings and document the new shared-metadata boundary and authority-source selectors.

- [ ] 3.6 After 1.1 resolves authorization, implement member coordinator [--team TEAM] and member list [--team TEAM]; verify cross-repository discovery, each authority class, target/actor separation, named target parsing, coordinator/list target omission for unique/zero/multiple Teams, pinned bindings and information-disclosure cases against that policy.
- [ ] 3.7 Align help with group-help-by-purpose using team/self and object-local report/inbox; verify English/Japanese root order, Member terminology, executable examples and rejection of obsolete root commands.

## 4. Team names

- [ ] 4.1 Implement validated explicit names and Formation-id seed/suffix allocation, with atomic active-name uniqueness in both storage backends; verify concurrent starts, explicit conflicts, 63-byte suffix truncation, invalid seeds and name reuse after end.
- [ ] 4.2 Add versioned naming events, rebuildable indexes, capability and compatibility migration policies; verify old histories and receipts remain readable, active unnamed Teams can be named, unsupported servers fail honestly and old readers/rollback are gated before writes.
- [ ] 4.3 Implement rename for the current coordinator and owning Operator, with exact command replay; verify same-name no-op, conflicting intent, lost responses, end/rename races and unchanged Task/seat/delivery IDs.
- [ ] 4.4 Implement name-or-ID resolution and pinning shared with cross-Team contact; test reused/unbound names, authorized suggestions, hidden-history non-disclosure, retry pinning and concurrent rename. Confirm this change owns naming while contact-team-coordinators owns contact authorization.
- [ ] 4.5 Update name-bearing JSON, help, directory/status display and upgrade/rollback instructions; parse the three-Team examples and verify each reports assigned name and immutable ID without publishing live environment details.

- [ ] 4.6 Implement title validation, optional wire/storage data and authorized list/status projection; verify legacy nulls, changed-title replay conflict, unsupported servers and no body-derived labels. Document future Herdr display as unimplemented.
- [ ] 4.7 Reconcile contact-team-coordinators using the design discrepancy table; verify one name allocator/contract, immutable reply targets, owner-scoped directory cursors and opaque foreign-target errors. Verify two same-owner Teams on different Nodes are listed with current coordinator Node display names, foreign-owner Teams stay hidden, null/disconnected/replaced coordinators are honest, and pane/session data is absent.

- [ ] 4.8 Add Worker name allocation/rename and the separate registration namespace with capability/migration gates; verify default hostname validation, explicit conflicts, concurrent suffix allocation, atomic pairing consumption, old unnamed registrations, same-command replay and own-Worker/Operator authorization.
- [ ] 4.9 Implement machine name-or-ID resolution and team/pane filters; verify coordinator-only matching, disconnected/unseated cases, same-owner scope, rename-pinned pagination and rejection on unrelated commands. Parse join/rename examples and confirm directory names come from registrations without host/session probes.

## 5. Integration

- [ ] 5.1 Run mise run check and OpenSpec strict validation, report skips, and inspect the final diff for accidental changes to persistent/wire contracts or historical records.
- [ ] 5.2 Exercise a fresh agent's self discovery, Team status, targeted Member read, seating and Task report workflow; verify both languages explain the selected authority and Team without legacy CLI guidance.
