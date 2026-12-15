# Compatibility cleanup Stage 3 implementation plan

Source baseline `67cc2684` (shared Formation entry). The fetched
`origin/develop` was `b0bc36f0` at inspection. Use the Stage 2 plan at
`c5e06fb4:docs/reviews/compat-cleanup-stage-2-plan.md` as the handoff
for old-peer refusal and the frozen fixture coverage gate. The public
v0.0.3 deployment starts on a fresh Ledger with matching binaries.
Development reuse requires its own decision and evidence.

## Sequence and overlap

1. **Land and verify the Stage 1 guard first.** At `cfa6b51e`,
   `guard-ledger-startup/design.md:18–35,83–111,113–162,165–171` and
   `tasks.md:3–20` specify the boundary. This is a design dependency.
   At the source baseline, `apps/server/src/lib.rs:460,481,584` still
   shows migration and reader registration as separate calls. Require
   read-only inspection of the actual target, typed refusal before
   persistent changes, writer-locked admission and reader fencing,
   and exact-build backup recovery on both adapters. Reconcile the
   earlier replacement rules in `docs/adr/0005-storage-and-speed.md:25–48`
   with the Stage 1 policy before pruning their implementation.
2. **Finish Stage 2 and freeze supported inputs.** Keep its replacement
   tests and its migration/replay coverage map. Use the development
   inventory below to establish which histories must still open. Land
   the shared Formation entry first and re-audit current write callers
   at that commit. It changes the same `ledger.rs`, reader registry,
   and storage tests. Keep current reconciliation and authority checks.
3. **Settle the schema additions on the integration branch.** Team
   naming at `6359fbd3` adds
   `migrations/sqlite/0008_active_team_names.sql:1–38` and
   `migrations/postgres/0004_active_team_names.sql:1–28` under
   `packages/storage/`. The policy is in its `compatibility.rs:104–110`.
   Team Message storage at `dbdbc5dc` contains the approved design at
   this inspection, with no new SQL file. Its
   `openspec/changes/add-team-messages/design.md:84–93,298–302` and
   `tasks.md:9–13,20–30` call for durable Message facts, private body,
   inbox and Command result under the writer fence. Integrate naming
   before enabling name addresses in Message. Allocate migration
   numbers and Event pairs against the landed guard and feature changes.
   Protect any checksums already applied to a retained Ledger. Review
   guard snapshot coverage for new durable relations, including private
   Message content and saved command metadata, plus the Team name
   projection or its verified rebuild. Recheck Team naming triggers if
   any allocation payload shape changes. Run the combined candidate
   before relying on a migration or Event inventory from one branch.
4. **Prune emitters, then narrow historical policy and readers.** Start
   with a writer-only slice and preserve strong refusal when a required
   Event cannot be recorded. Follow with the minimum migration history
   and decoder set proved by the approved inputs. Keep a baseline
   consolidation separate, if it is chosen at all. Never change an
   existing database to make it appear fresh. Unsupported targets fail
   closed, with their backup and original executable available through
   the Stage 1 recovery procedure.

## Development Ledgers to retain

The review did not inspect deployments or backups. Commit IDs below
identify possible sources or checkpoints, with ownership and provenance
still to be confirmed. The released and development builds can have the
same migration checksums and generation (`guard-ledger-startup/design.md:3–6`
at `cfa6b51e`).

| Candidate | Reason and evidence needed |
| --- | --- |
| The latest approved development Ledger per deployed adapter, preferably from the checkpoint with Team names, Message storage and the startup guard integrated | Smallest reuse surface. Ask the deployment owner which histories must continue, then pin each backup to a build, backend, migration checksums, and a redacted inventory of stored and activated Event pairs. An already named Ledger avoids inventing names for active Teams. Check the actual backup, since a recent binary can serve data written much earlier. |
| A required development Ledger from before the feature migrations, such as the shared-entry or preceding development checkpoint | Keeps ongoing Teams and retry evidence if their owner needs them. The test harness provides a starting point for disposable fixtures (`apps/azami/tests/shared_entry_compat.rs:839–873,876–895`), with binary paths supplied externally. Its mixed-process matrix cannot establish deployment provenance or approval. Confirm how required names work for pre-naming active Teams. The naming candidate has no backfill, and `additive_upgrade_bound: None` only blocks automatic startup migration. An explicit migration can still apply structurally pending SQL (`compatibility.rs:313–339`). Require a separate approved naming transition or exclude those snapshots from reuse. |
| Fresh-only support where no development Ledger is approved | Smallest public cutover. Keep backups and original builds for approved same-build restoration. Reject unapproved existing targets. Do not infer that a Ledger is disposable from its age, zero Events, or a matching schema. |

For each approved snapshot, record only safe build and format metadata.
On disposable restores collect schema and migration checksums, actual
and activated `(event_type, schema_version)` pairs, Command IDs missing
range records as counts, and the presence of retained content and
unresolved Delivery evidence. Verify a consistent logical snapshot,
allocation high-water mark and replay using the guard procedure.
The approval is scoped to the exact source, target and candidate.
If an inventory or ownership decision is missing, leave the affected
codec and migration-policy pruning pending.

## Remove

| Item and source | Implementation and coverage |
| --- | --- |
| Reader-compatibility downgrades for new deferrals and reservations in `packages/storage/src/ledger.rs:1937–1955,2658–2738` and the definitive gate retry in `apps/worker/src/delivery.rs:79–110` | Once Stage 1 fences incompatible readers and Stage 2 establishes the matching Worker contract, stop weakening a detailed deferral, writing an unfenced offer to work around a gate refusal, or substituting an ordinary deferral solely for old readers. Keep legitimate simple deferral reasons. A missing required gate must still block input, with a typed failure or the existing safe recorded-result path where commit already occurred. Keep pre-input no-submission, reservation cleanup, and same-ID retry coverage, including the Worker fixtures at `delivery.rs:2095–2126`. |
| Compatibility-only write entry points in `packages/storage/src/ledger.rs:408–449,2291–2320` and old-format encode alternatives in `packages/storage/src/ledger/v1.rs:474–630` | Remove or restrict production callers to checked writers after inventorying call sites on the landed shared entry. Move fixture construction to fixture helpers when it is the last caller of an obsolete write. Preserve the tests that prove current writes cannot bypass authority or the input fence. Retain the inverse decode for approved histories. |

## Retain and why

- The writer fence, deadline and rollback handling in
  `packages/storage/src/sqlite.rs:107–143,179–241` and
  `packages/storage/src/postgres.rs:288–343,370–426`. Retain exact
  applied-history and checksum validation, dirty/incomplete schema
  refusal, explicit policy per migration and bounded startup upgrades
  in `packages/storage/src/compatibility.rs:51–125,232–355,361–405`.
  Keep the admission marker, external instance record and exact-build
  restore gates from Stage 1. Keep the old origination/read semantics
  for approved stored evidence and deny unknown histories.
- Current Command range writer and replay path
  (`packages/storage/src/ledger.rs:2516–2565,2810–2844,3205–3369`).
  Preserve report retention and digest matching
  (`packages/storage/src/ledger/report_content.rs:17–26,58–117,139–225`),
  seating intent and historical actor comparison
  (`packages/storage/src/ledger/seating.rs:12–41,201–216`), delivery
  admission and receipt fences, and typed configuration, read-only
  inspection and refusal paths.
- The current v1 codec is still a writer. The default encode uses it
  (`packages/storage/src/ledger.rs:1893–1912,2005–2042`), and it
  supplies nested facts for newer Report and seating payloads.
  Active pairs are registered by kind and version
  (`packages/storage/src/ledger/event_registry.rs:50–137,450–511,546–623`).
  Keep current reader registration and activation, and distinguish
  decodable historical pairs from pairs eligible for new writes.

## Conditional on the retained Ledger inventory

| Item and source | Decision gate |
| --- | --- |
| Pre-contract initialization and permissive later-history tail, `packages/storage/src/compatibility.rs:271–311` | Remove the metadata-less baseline upgrade path when no approved snapshot needs it. Replace acceptance of a merely well-shaped later migration suffix with exact known/admitted history when the guard and both adapters have equivalent refusal coverage. Preserve initialization of proven fresh destinations and verified same-build recovery. Keep synthetic rollback cases in `packages/storage/src/migration_tests.rs:2–190,193–308,311–347`. |
| Single-Event lookup for historical Command IDs without a result-range row, `packages/storage/src/ledger.rs:2098–2135` | Keep until every accepted history either has complete ranges or uses a proven replay-preserving transition. Removing lookup too soon lets an old command appear new. Verify missing, duplicate, and changed intents are refused or replayed correctly before removing it. |
| Historical decoders in `packages/storage/src/ledger/v1.rs:19–31,716–945` and `packages/storage/src/ledger.rs:3444–3563` | Keep the pairs and envelope rules needed for stored replay and existing registry rows on every supported input. This includes older Report facts and legacy bindings or reservations where present. Pre-admission readers must reject unknown pairs without appending. Retire specific branches only with an evidence-backed coverage map. |
| A consolidated bootstrap under `packages/storage/migrations/{sqlite,postgres}` | Evaluate after the guard, naming and Message migrations settle. Current roots are SQLite `0001`–`0007` and PostgreSQL `0001`–`0003`, embedded by `sqlite.rs:7` and `postgres.rs:212`. Keep old SQL and checksums wherever an approved development path needs them. |

### Bootstrap options

**Keep the append-only chain first.** It initializes fresh Ledgers with
the same final schema as supported development upgrades and keeps the
existing checksum planner and operational recovery path. A few early
steps are redundant on empty databases, including the `SELECT 1`
baseline. No startup saving from consolidation has been measured.

**One bootstrap migration per adapter.** Once the release schema is
settled, this reduces the number of bootstrap steps and gives a single
DDL starting point. Replacing any applied prefix with a new checksum
makes existing histories fail validation. If development reuse remains
required, two explicit, provenance-checked histories plus common later
migrations would add complexity. Prefer keeping the chain in that case.
A consolidated path is reasonable if only a fresh history is supported
by the release and the retained development policy is independently
settled. Never fake applied rows, replace checksums, or drop and remake
relations in place. Verify both definitions for constraints, indexes,
triggers, leases and the next Event sequence before choosing it.

### Event version numbers

Keep `(event_type, schema_version)` stable. Versions are scoped by Event
kind, so a v1 Task issue can remain current alongside a v2 Report body,
v2 fenced offer and v3 detailed deferral or seating intent
(`ledger.rs:35–39,1893–1912,2035–2042,3470–3534`;
`report_content.rs:17`; `seating.rs:12`). Preserve gaps and avoid
renumbering or recycling an older number, even on a fresh Ledger.
Allocate a new version for changed semantics and keep writer eligibility
separate from the read set. SQL migration numbers, the admission
marker revision, the compatibility generation and wire versions each
remain independent.

## Implementation verification

Use disposable SQLite files and PostgreSQL databases or application
schemas. Test fresh startup and restart, explicit migration and
read-only check against every approved development fixture, plus an
unapproved existing target, wrong checksums, unknown Event pair and
failed migration. Include a PostgreSQL search-path ambiguity and a
restored Event allocator behind the maximum sequence. Compare state
before and after each refusal. The plan should leave admission, reader
leases, Events and SQLx history untouched after a refused attempt.

On each approved development restore, replay history, recheck
Command IDs and receipts with original and conflicting inputs, verify
report bodies and retention, unresolved and abandoned Delivery states,
Team name uniqueness and Message inbox only where those features are
present, and append one current write above the restored sequence
maximum. Exercise the same guarded startup on the restored artifact and
confirm replay leaves Event counts unchanged. Use a current-image
schema comparison and both backend fixtures if the bootstrap is replaced.
Record the fixture revisions and test outcomes, then run
`mise run check:shared` for the implementation candidate.

This plan was checked by source and diff inspection. No database,
build or executable test was run.
