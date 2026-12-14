# Tasks

## 1. Stage 1 contract and adapters

- [ ] 1.1 Reconcile help/contact/shared-status proposals against the sole design table; verify no competing Stage 1 command or default remains, and message write/read and naming are explicitly deferred.
- [ ] 1.2 Inventory public JSON/error mappings and rename live Run/domain vocabulary behind frozen DTOs; verify historical SQLite replay, IDs, Formation snapshots and original command receipts including creation after end.
- [ ] 1.3 Specify literal Member-ID handling for self/coordinator collisions before enabling symbols; verify no stored identity silently redirects.

## 2. Stage 1 CLI and reads

- [ ] 2.1 Implement every table row and reject obsolete spellings; test primary positional equality/conflicts, start source only through --team, explicit destructive targets, explicit create recipient and explicit close/wait Tasks.
- [ ] 2.2 Implement verified actor resolution with multi-seat read grouping and unique-seat writes; test zero/one/multiple seats, held-versus-created Task defaults, binding changes, selected IDs on failure and no credential fallback.
- [ ] 2.3 Reuse authorized Member status projection for show/list/status and lookup-only coordinator; test same-Team scope, rejected body input, ordinary Member non-disclosure and unsupported servers.
- [ ] 2.4 Implement directory/pane reads without --team, with immutable --machine filters and verified context-set authorization; test owner filtering, coordinator Node matching, paging context changes and no new names or credentials.
- [ ] 2.5 Preserve Operator-only abandon-input evidence checks; verify explicit Team/Delivery requirements and existing --reason/replay semantics.

- [ ] 2.6 Implement atomic member add/delete/move batches and explicit mixed plans through the existing seating operation; verify swaps, partial-failure rollback, no implicit eviction, unfinished Tasks, retired IDs, legacy command hashes/replay and consistent positional/repeated flags. Parse help examples including mixed-plan removals.

## 3. Stage 1 guidance and integration

- [ ] 3.1 Update root/leaf help, completion, Worker delivery, skill sources and recovery commands from the same table; parse all English/Japanese examples, verify --version/help setup and the initial self-default line, and assert Stage 2 features are absent.
- [ ] 3.2 Update docs and upgrade/rollback instructions for task write/read, member show and task list and removed actor flags; exercise one delivered Task report through the exact rendered command without rewriting historical bodies.
- [ ] 3.3 Run mise run check and OpenSpec strict; verify regenerated protocol output where new read bindings change, historical compatibility and disposable PostgreSQL when available. Report every failure and unexecuted check.

- [ ] 3.4 Verify alias acceptance/composition and canonical replay intent, rm rejection, plural help equivalence, bare-object non-execution and no legacy routing. Inspect generated help/docs and every supported shell completion for canonical-only candidates, including completion after manually typed aliases.

## Stage 2 follow-up (not Stage 1 implementation tasks)

- Prepare separate reviewed naming/machine rename/title migrations and compatibility gates using the retained design constraints.
- Move all questions/replies/cross-Team communication to message write/read; coordinator remains lookup-only.
- Require explicit team rename targets and use positional team create input only for the new Team name.
- Add Stage 2 help only alongside its working implementation and tests.
