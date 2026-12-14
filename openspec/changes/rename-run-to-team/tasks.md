# Tasks

## 1. Stage 1 contract and adapters

- [ ] 1.1 Reconcile help/contact/shared-status proposals against the sole design table; verify no competing Stage 1 command or default remains, and message write/read and naming are explicitly deferred.
- [ ] 1.2 Inventory public JSON/error mappings and rename live Run/domain vocabulary behind frozen DTOs; verify historical SQLite replay, IDs, Formation snapshots and original command receipts, including general-write replay through the new CLI after end and changed-content conflicts.
- [ ] 1.3 Specify reserved self/coordinator Member-ID rejection at creation and legacy-ID upgrade audit; verify no stored identity silently redirects.

## 2. Stage 1 CLI and reads

- [ ] 2.1 Implement every table row and reject obsolete spellings; test primary positional equality/conflicts, start source only through --team, explicit destructive targets, explicit create recipient and explicit close/wait Tasks.
- [ ] 2.2 Implement verified actor resolution with multi-seat read grouping and unique-seat writes; test zero/one/multiple seats, held-versus-created Task defaults, binding changes, selected IDs on failure and no credential fallback.
- [ ] 2.3 Reuse authorized Member status projection for show/list/status and lookup-only coordinator; test same-Team scope, rejected body input, ordinary Member non-disclosure and unsupported servers.
- [ ] 2.4 Implement directory/pane reads without --team, with immutable --machine filters and verified context-set authorization; test owner filtering, coordinator Node matching, paging context changes and no new names or credentials.
- [ ] 2.5 Preserve Operator-only abandon-input evidence checks; verify explicit Team/Delivery requirements and existing --reason/replay semantics.

- [ ] 2.6 Implement separate atomic member add/delete/move batches, no --plan; verify final-state swaps, destination-first ROLE=MEMBER, unfinished-Task rejection, no partial effects, explicit deletion and no Transfer. Test old seating_intent rejected by new membership syntax and new seating version replay, with verified actor context replacing caller as_member.
- [ ] 2.7 Verify task list is self-only with assigned work/cancellation notices, task close selects only Task ID, task write requires --kind, and only add/delete/move/wait take multiple primary positional values.

## 3. Stage 1 guidance and integration

- [ ] 3.1 Update root/leaf help, completion, Worker delivery, skill sources and recovery commands from the same table; parse all English/Japanese examples, verify --version/help setup and the initial self-default line, and assert Stage 2 features are absent.
- [ ] 3.2 Update docs and upgrade/rollback instructions for task write/read, member show and task list and removed actor flags; exercise one delivered Task report through the exact rendered command without rewriting historical bodies.
- [ ] 3.3 Run mise run check and OpenSpec strict; verify regenerated protocol output where new read bindings change, historical readability, unchanged general-write content-based replay and separate old/new seating_intent versions and disposable PostgreSQL when available. Report every failure and unexecuted check.

- [ ] 3.4 Verify alias acceptance/composition and canonical replay intent, rm rejection, plural help equivalence, bare-object non-execution and no legacy routing. Inspect generated help/docs and every supported shell completion for canonical-only candidates, including completion after manually typed aliases.

- [ ] 3.5 Update help, all current docs, README, both installed skill sources, delivered Task text, error next commands and CONTEXT.md in the implementation candidate. Add the Azami obsolete-syntax check for docs/skills with seeded failure tests, narrow historical/upgrade exceptions and parser checks for generated commands.
- [ ] 3.6 Document finishing in-progress legacy seating retries with the old CLI before upgrade; test legacy reserved-ID audit, seating_intent version boundaries, unchanged general-write replay and history readability. Verify organize-cli-by-noun points to the sole current table and sibling unmerged dependencies are integrated before advertising their functionality.

## 4. Stage 1 maintenance update (separate implementation assignment)

- [ ] 4.1 Implement skills update for installed targets using existing refresh/user-edit protection; verify no installation, unchanged content, stale content and modified files using temporary directories.
- [ ] 4.2 Implement hooks update for owned entries pointing to the invoking stable executable; verify preserved unrelated settings, hand edits, missing installation and repeated updates without touching real agent settings.
- [ ] 4.3 Implement worker update as an owned service transition using the invoking executable and all saved settings; verify socket/PATH/config preservation, stable executable entry, graceful stop, failed rewrite/restart recovery and repeat invocation with fake managers. Keep restart on its saved executable; do not add server update.
- [ ] 4.4 Add working update commands to help setup and upgrade guidance only with their implementation; test parser/help availability and status reporting. Investigate automatic upgrade handling only after Stage 1.

## Stage 2 follow-up (not Stage 1 implementation tasks)

- Prepare separate reviewed naming/machine rename/title migrations and compatibility gates using the retained design constraints.
- Move all questions/replies/cross-Team communication to message write/read; coordinator remains lookup-only.
- Require explicit team rename targets and use positional team create input only for the new Team name.
- Add Stage 2 help only alongside its working implementation and tests.

## Server directory implementation note

Task 2.4 server directory subset is implemented independently: additive
ListActiveTeams RPC/client, same-owner context-set authorization, coordinator
Node-ID filter, consistent storage read and context-bound pagination. Naming
fields remain absent in Stage 1. The checkbox remains open for the separately
owned pane/CLI integration. See docs/architecture/team-directory.md for the API
and verification entry points; this does not claim the full syntax cutover ships.
