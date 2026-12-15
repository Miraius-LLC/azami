# Need review for v0.0.3 compatibility cleanup

Source baseline `99277feb`. The December 15 decision establishes a fresh
Ledger for v0.0.3 and matching server, Worker, and CLI artifacts. Existing
v0.0.2 data stays with the old deployment. For development-server replacements,
take a backup first and decide Ledger readability for each change. This review
uses source inspection and file counts. No build, runtime test, or timing trial
was performed. The sizes below count existing source or fixture lines, or give
a rough removal range where the file also serves current behavior. They are
scope estimates and should not be added across overlapping rows.

## Candidates to remove or narrow

| Area and source evidence | What can go and what it saves |
| --- | --- |
| **Frozen v0.0.2 Ledger data.** `packages/storage/src/ledger/release_contract.rs:14,133` compares old event encodings and loads the published SQLite dump to replay and retry. `packages/storage/src/ledger.rs:5304` includes the module. The five files under `packages/storage/tests/fixtures/v0.0.2/` total 420 lines and 175,734 bytes. | Remove the two release-specific tests from active coverage and their 221-line module once current-format replay and idempotence coverage is accounted for. The fixture directory can leave the active test tree. Preserve published evidence in history and keep any referenced capture provenance reachable. This removes one frozen event corpus and one release-to-release retry contract. It also removes the SQLite load/replay run from the default suite. |
| **Frozen v0.0.2 wire data.** `packages/protocol/tests/release_contract.rs:6,42,80` checks old request bytes, the old schema declarations, and an old decoder reading a new status reply. `packages/protocol/src/lib.rs:9` calls these contracts. | Remove three release-specific tests, the 130-line test file, and its 999-line schema snapshot and three binaries. The protocol fixtures total 31,462 bytes. These are small in-process checks, with savings mainly from removing the old wire contract and duplicate schema. Keep current generated binding verification. Renaming `Assignment` on the wire is a separate choice with little immediate benefit. |
| **Old-peer client branches.** The second handshake in `packages/client/src/lib.rs:1314–1345` exists to distinguish old enrollment discovery from rejected member exchange. Status at `:1783–1823` negotiates an optional overview and clears it for peers that never advertised it. `apps/cli/src/run_member_status.rs:39,462` emits and tests the unsupported view. Old-peer fixtures include `packages/client/src/tests.rs:333,793,1757` and `packages/client/src/lib.rs:2667`. | Remove the second handshake and the degraded status path once the supported matched artifacts are defined, about 25–45 production lines across those cases. Narrow old-peer fixtures to a small typed rejection check and keep current success and malformed-reply cases. This removes a spare network round trip on one rejected credential path and drops the separate usable-old-server state. `Unimplemented` at `packages/client/src/lib.rs:656,2221` is already a typed rejection, so keep it as an inexpensive diagnosis. `hyper_util::client::legacy` at `:76` is the current HTTP client implementation. |
| **Old Worker/server capability combinations.** Worker negotiation and observation/input/receipt switches are in `packages/client/src/lib.rs:1386–1462`. An oversized payload is logged and then silently left pending on a peer without the payload-size capability in `apps/worker/src/delivery.rs:1024–1044`. Recovery skips new successors for older Workers at `apps/server/src/workers/registry.rs:1112–1120`, with combined coverage at `apps/server/src/workers/tests.rs:3709–3776`. The old-reader fallback for a deadline before admission is in `apps/worker/src/delivery.rs:78–100` and has tests around `:2055–2120`. | Remove older-peer-only outcomes where the current matched path can report a typed cause. The two Worker branches alone account for roughly 25–40 lines plus mixed-mode assertions. Distinguish missing peer support from a Ledger reader gate. The latter can still be relevant in an approved development replacement. Do not remove checks for the local suspend-aware clock, actual host observation support, generation binding, or input admission. The Claude and Codex native routes at `apps/worker/src/delivery.rs:446,932` address different current host runtimes. |
| **Mixed CLI executable and output fixtures.** `apps/azami/tests/cli_smoke.rs:3763–3789` uses a previous binary and an opt-in environment variable. The optional helper and assertions are at `:4074,4543,6212`, with an ignored-test exception in `xtask/src/main.rs:271`. `apps/cli/src/formation.rs:3450` compares a frozen status fixture. | Remove one explicitly ignored mixed-binary smoke case and its optional branches, roughly 60–100 test lines. This removes a full server/Worker/CLI fixture invocation when explicitly selected, with no direct default-suite saving from that ignored case. Keep current CLI JSON assertions and convert the old status snapshot to a current contract only if it still catches changes to fields users consume. |
| **Historical replay and command formats.** `packages/storage/src/ledger.rs:2035–2071` falls back from a command receipt to raw event rows. `:2417` permits matching old SQLite Report replay before current NUL validation. `:3140–3168` matches a Task retry to its pre-rename ID. `apps/server/src/run_commands.rs:834,1600–1605` accepts and tests both seating intent formats. | These are candidates only where the supported development Ledger no longer needs them. Removing the raw event lookup eliminates one query, one ambiguity branch, and roughly 20–30 source lines. Removing the other cases eliminates separate historical ID, NUL, and seating-fingerprint rules. Current replay by matching Command ID and intent must remain. If an existing development Ledger contains these records, simply dropping the lookup or parser can reject a valid retry or remove evidence of a prior write. |
| **Ledger downgrade and older-reader allowances.** `packages/storage/src/compatibility.rs:269–282` accepts an unknown increasing migration tail if the floor allows it. `packages/storage/src/migration_tests.rs:125–164,280–304` proves older-binary views against synthetic expansion and rejection after a floor change on both adapters. `packages/storage/src/postgres.rs:476–561` verifies migration 0003 and checks reopening with a pre-0003 migrator at `:559–561`. | Remove the promise that a preceding binary can reopen a newer Ledger. The acceptance branch for unknown tails is about seven lines, with roughly 20–40 lines of positive reopen assertions across these fixtures. Remove the older-migrator assertion separately from fresh schema, forward migration, and transactional failure coverage. An unknown schema still needs an explicit refusal. There is no reverse migration in `packages/storage/migrations/`. PostgreSQL migration 0003 is actual schema creation. Event `INTENT_VERSION = 3` at `packages/storage/src/ledger/seating.rs:12` is a current codec, read and written at `packages/storage/src/ledger.rs:1974,3339`. Neither is a downgrade path. |
| **Compatibility policy and reader activation.** `packages/storage/src/compatibility.rs:23–123,230–353` combines a generation floor, old metadata bootstrap, explicit policy per migration, history validation, and startup budgets. `packages/storage/src/ledger/event_registry.rs:450–611` advertises codecs, activates versions, and checks writes. The historic write alternatives are in `packages/storage/src/ledger.rs:2540–2578`. Mixed-reader tests include `packages/storage/src/ledger/event_registry.rs:944–1126,1240` and `packages/storage/tests/ledger.rs:947,2389`. | The old metadata bootstrap and positive old-reader reopen behavior are candidates, conditional on the development Ledger baseline. The small acceptance branches can go independently. A larger pass could retire the compatibility-only write alternatives and some mixed-reader fixtures, on the order of tens of production lines and hundreds of test lines. Keep the validation, transactional migration, and fail-closed reader behavior listed below. Removing all 411 lines of `compatibility.rs` or all 1,278 lines of `event_registry.rs` would remove current operational behavior. |
| **Installed side state.** Hook ownership and recognized legacy hook migration are in `apps/cli/src/hook_settings.rs:190–244,718`. A legacy hook can still put verified evidence in the local receipt store at `apps/worker/src/receipt_host.rs:176`. | A new Ledger does not remove installed hook definitions, Worker credentials, or saved Receipts. Remove old delivery shims only when the cutover accounts for those files. Keep ownership verification, user-authored hooks, and an explicit account of any pending evidence retained with the old deployment. No wholesale deletion is justified by the database decision. |

The directly identifiable first pass covers five normally selected
release-contract tests and one opt-in mixed-executable test. The historical
fixture trees contain 207,196 bytes, separate from 351 Rust test lines.
The old payload and schema comparisons mainly cost test setup. The SQLite
replay and mixed-executable cases also exercise database or process setup.
Exact elapsed or CI wall-clock savings are unknown. The ignored executable
test has zero default-suite run time. The PostgreSQL checks are selected
separately from the normal suite. Preserve those checks that still cover
current database behavior. [Test selection](../../xtask/src/main.rs#L200).

## Keep

- **Development Ledger safety.** Preserve existing event codecs and schema
  histories for a development replacement that promises continuity. Replay
  from backup and compare current projections, command receipts, pending
  Delivery evidence, and Worker registrations as relevant to that change.
  Check readability before writing, and say when the replacement instead
  requires a fresh Ledger. An earlier release capture does not answer
  whether two particular development commits can replace each other.
- **Migrations and refusal.** Keep transactional SQLite and PostgreSQL
  migration, durable checksums, known-history validation, writer locks,
  startup budgets, rollback, and an explicit migration path. Retain
  incomplete-schema detection and the refusal to open unsupported data.
  A fresh-start release still needs schema creation and a later
  development build can require a controlled migration. Keep existing
  migration files and numbers unless a separate rebaseline explicitly
  accounts for the development Ledgers that use them. The readiness
  consequence of reader expiry also serves the current server.
  [SQLite migration](../../packages/storage/src/sqlite.rs#L107),
  [PostgreSQL migration](../../packages/storage/src/postgres.rs#L304),
  [reader renewals](../../packages/storage/src/ledger/event_registry.rs#L331).
- **Current formats and recovery.** Event schema `v1` is still the default
  encoder, including current writes, and `v2` and `v3` serve specific
  current events. Keep versioned envelopes, projection replay, Command ID
  collision and retry checks, receipt reconciliation, and fenced Delivery
  recovery. Keep rejecting unexpected reader or Worker capabilities where
  a wrong assumption could admit input. Dropping a compatibility promise
  must never make authorization, proof of receipt, or duplicate protection
  optional. [Current encoder](../../packages/storage/src/ledger.rs#L1951),
  [fenced reoffer eligibility](../../domain/formation/src/run.rs#L923).
- **Inexpensive future boundaries.** Keep explicit event and wire version
  identifiers, typed mismatch diagnostics, and generated-binding checks.
  Keep capability distinctions that also describe present host/platform
  limits. A version range can remain even when only wire version 1 is
  supported. An unsupported peer should fail clearly. It need not be
  given an automatic fallback. Release artifact checks, plugin host API
  checks, and platform compatibility cover different contracts.
  [Negotiation](../../packages/client/src/lib.rs#L2058),
  [binding verification](../../packages/protocol/tests/generated.rs),
  [plugin check](../../.github/workflows/platform-check.yml#L32).

## Documentation conflicts and draft wording

| Current text | Suggested English wording |
| --- | --- |
| `AGENTS.md:35–39` requires readable data across supported upgrades and an explicit storage compatibility policy. Keep the rule and define which upgrade is supported. | “v0.0.3 starts with a new Ledger and does not carry over v0.0.2 records. For each development-server replacement, state which Ledger data the candidate can read and back up the Ledger before replacement. Keep Event schemas versioned and document the migration and recovery policy.” |
| `docs/adr/0005-storage-and-speed.md:25–48` prescribes old-binary read/write and a separate expansion release. `docs/operations/server.md:23–68` tells readers to reuse the Ledger, keep Workers running, and rely on the preceding compatible binary. | “Keep schema changes and their migration history transactional. For each development replacement, declare whether the existing Ledger can be reused and what restoration requires. Stop incompatible writers before switching. The v0.0.2 to v0.0.3 cutover uses a separate new Ledger.” |
| `docs/adr/0003-protocol-transport-and-auth.md:28–41,71–79` promises additive-only evolution and explicitly handles skew. `docs/adr/0004-delivery-and-state.md:219` and `docs/conventions/cli.md:318` describe old-peer feature behavior. | “Use matching server, Worker, and CLI artifacts for v0.0.3. Keep the handshake and typed refusal for incompatible peers. Capability checks continue to protect operations that depend on runtime support. Reconnect and receipt reconciliation remain available for supported replacements.” |
| `docs/operations/upgrade-v0-0-3.md:3–5,169–179,347–371` combines release and development cutovers, keeps the Ledger/credentials, and promises some old-reader access to newer Tasks. `README.md:99`, `docs/getting-started.md:24`, `docs/roadmap/v0-0-3.md:17–20`, and `docs/release.md:206–221` send existing deployments there or verify an upgrade. | “Archive the v0.0.2 Ledger and its matching configuration. Start v0.0.3 with a separate database and matching server, Worker, and CLI artifacts. Re-establish Worker enrollment and Teams for the new deployment. To return to v0.0.2, stop v0.0.3 and use the preserved v0.0.2 deployment and Ledger. Development-server replacements follow the candidate's Ledger policy.” Keep the Homebrew binary upgrade check and pair it with a fresh application Ledger. |
| Active OpenSpec promises include `openspec/changes/rename-assignment-to-task/design.md:195–207`, `openspec/changes/rename-run-to-team/design.md:119–126,387–391`, `openspec/changes/show-run-member-status/design.md:154–174`, and `openspec/changes/publish-release-candidates/design.md:165–179` plus its release-distribution spec at line 31. | “The v0.0.3 fresh-Ledger policy supersedes v0.0.2 replay and mixed-artifact acceptance. Each development or RC replacement documents its own data continuity and restore conditions.” Update active requirements and acceptance checklists. Preserve the historical release pages and recorded verification results. |

**CHANGELOG Unreleased:** “Breaking: v0.0.3 starts with a fresh Ledger and
requires matching server, Worker, and CLI versions. Archive the v0.0.2 Ledger
with its matching deployment.”

**v0.0.3 release notes:** “Start v0.0.3 with a separate new Ledger and matching
server, Worker, and CLI artifacts. To access v0.0.2 records, use the
preserved v0.0.2 deployment and Ledger.”

## Recommendation and order

1. **Small, policy and cutover documentation.** Set the fresh-Ledger
   direction in the active rule, deployment and release guides, and
   specifications. Keep the existing backup/restore procedure available
   for the development exception. Establish how startup will distinguish
   a knowingly selected old database from a fresh target and an allowed
   development Ledger before removing the checks that currently protect it.
   The current generation floor alone does not distinguish v0.0.2 from
   v0.0.3. Never empty an existing database on startup.
2. **Medium, release-only test and peer cleanup.** Remove the frozen
   release contracts and mixed-binary case. Retain current codec, replay,
   status and generated-binding tests. Simplify old-peer fallback by
   boundary, with a typed refusal and a matched-artifact check. Keep the
   CLI/Worker/server changes together where they depend on each other.
   This pass can leave all live development Ledger history readable.
3. **Larger, conditional Ledger cleanup.** Identify the supported
   development baseline and the formats still present before dropping
   adapters or narrowing reader gates. Start with positive downgrade
   allowances and old-format write alternatives. Keep version checks,
   transactions and current codecs. Only remove a reader or retry shim
   after confirming it is outside the approved development path, or
   after an explicit reset decision with a backup and a restoration
   procedure. This can be split further by schema policy, event activation,
   and command replay. Those boundaries have different failure modes
   and independent tests on SQLite and PostgreSQL.
