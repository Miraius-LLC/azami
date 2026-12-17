# Compatibility cleanup before v0.0.3

Need review of `99277feb` on 2026-12-15. The release starts on a fresh
Ledger with matching CLI, Worker, and server builds. Each development-build
replacement may make a separate decision about retaining its backed-up
Ledger. This review proposes scope and order for later work.

## Removal candidates

Sizes are static counts or estimates of the affected code, tests, and fixtures.
Test time is expressed as work avoided. Elapsed savings and CI critical-path
savings are unmeasured, and related rows overlap.

| Candidate and source | What can go | Expected reduction |
| --- | --- | --- |
| v0.0.2 Ledger and wire contracts. `packages/storage/src/ledger/release_contract.rs:14,133`; `packages/storage/src/ledger.rs:5304`; `packages/protocol/tests/release_contract.rs:6,42,80`; respective `tests/fixtures/v0.0.2/`. | Retire the frozen v0.0.2 rows, SQL restore, capture patch, proto snapshot, binary fixtures, and assertions that require them. Keep current encoders, schema generation checks, and current replay/retry tests. Point historical provenance links to the original Git revision. | 351 lines across two Rust test modules, 1,419 text fixture/provenance lines, three binary fixtures. Five cases leave the default suite, including one in-memory SQLite migrate/restore/retry. This removes two frozen release boundaries, stored bytes and wire bytes. |
| Alternate paths for older servers. `packages/client/src/lib.rs:1324,1783,1817`; `packages/client/src/tests.rs:333`; `packages/client/src/lib.rs:2679`; `apps/cli/src/formation.rs:3450`; `apps/cli/tests/fixtures/README.md:3`. | Retire the second enrollment handshake used to diagnose rejection on an old peer, and the successful Team-status path that omits the entire Member overview solely for a peer without its capability. Retain an explicit capability rejection and current sparse/ended/unauthorized observations. The pre-overview JSON fixture bundles field-shape coverage with old-peer coverage. Keep or replace its same-build assertions if dropping the old-peer branch. | About 20 lines for the second handshake, a smaller status branch, and old-peer mock cases. An extra request disappears on affected credential failures. Unit/mock execution savings are unmeasured. The caller handles one supported status contract. |
| Worker delivery negotiation and old-peer tests. `packages/client/src/lib.rs:1390,1437`; `apps/worker/src/connection.rs:406,563,612`; `packages/protocol/tests/worker_connection.rs:36`; `apps/server/src/workers/tests.rs:3824`; `apps/azami/tests/cli_smoke.rs:3239`. | Require current capabilities for the selected Worker mode and remove branches and tests that simulate a supported mixed release. Some unavailable features are real even on matched builds. Retain no-observer operation where supported, rejection of input without a fence, and typed incompatibility when a required capability is absent. | Tens of lines across negotiation and Worker dispatch and several mock/loopback-server cases. Fewer combinations of absent cross-release capabilities and legacy offers. The clock, provider, authorization, and backend conditions still need coverage. |
| Versioned seating and Ledger write fallbacks. `apps/server/src/run_commands.rs:727,834,1600`; `packages/storage/src/ledger/seating.rs:12,21,30`; `packages/storage/src/ledger.rs:1972,2465,2538,3104,3304`; `apps/worker/src/delivery.rs:78`; `packages/storage/tests/ledger.rs:1794,2480`. | Review removal of old wire intent v1 and requests without a digest on the current seating-plan path. Current Ledger v3 stores the intent digest. The digest-free path writes baseline facts. An inactive required v3 gate refuses the write and preserves that distinction. Remove old-reader-only fallbacks from new writes once the retained development-ledger policy permits it, including fenced-offer to ordinary-offer and definitive pre-input deferral substitutions. Keep v3 encoding/decoding and the authorized retry digest. | Several independent branches, roughly tens of lines each with their test setup. Saves old-reader permutations and part of the connection/SQLite test setup. A new write has one selected encoding. Retained history still needs replay. |
| Historical replay shims beyond the tagged fixture. `packages/storage/src/ledger.rs:2030,2220,2417,3059`; `packages/storage/tests/storage.rs:296,643`; `packages/storage/tests/ledger.rs:635,995,2041`. | Inventory command ranges inferred from old events, unkeyed legacy writes, historical SQLite NUL-body retries, legacy Bind facts, and old Task IDs separately. Delete only paths exclusive to a retired corpus. Several also apply to retained development Ledgers, historical command retries, or denial of unsafe input. Removing the v0.0.2 fixture alone does not prove they are dead. | A later pass could retire multiple replay shapes and their SQLite/PostgreSQL fixtures. Net lines and runtime depend on retained histories. Removing these paths prematurely risks replay and deduplication regressions. |
| Migration and live-reader compatibility policy. `packages/storage/src/compatibility.rs:23,41,230,269,294,311,394`; `packages/storage/src/migration_tests.rs:125`; `packages/storage/src/ledger/event_registry.rs:108,331,450,546,792,1126`. | Revisit acceptance of unknown trailing migrations and synthetic previous-binary write/reopen cases. Retire baseline-without-metadata adoption only if no selected development history needs it. Once overlapping server readers are outside the supported workflow, separately review the need for live-reader intersection and its expiry coupling. Keep a way to reject incompatible storage and unsafe Event reads before serving. | `compatibility.rs` is 411 lines and includes shared migration machinery. The unknown trailing-history and unmarked-baseline branches are about two dozen lines together. Registry removal would be much larger and affect both backends, startup and drain. Relevant tests occupy SQLite and disposable CI PostgreSQL cases. Elapsed savings are unmeasured. |
| Legacy configuration inputs. `packages/config/src/lib.rs:189,218,308`, `apps/azami/tests/cli_smoke.rs:1722`, `apps/server/src/config.rs:174`, `docs/configuration.md:83`. | Consider retiring unversioned global configuration after checking development deployments. The explicit deployment file and current credential settings are separate inputs. The fresh Ledger decision alone gives no basis for removing an authentication method or silently ignoring an old config. | Roughly 25 parser lines plus callers and fixture cases if only the unversioned global shape retires. One fewer configuration shape. Tests cover parsing and small CLI invocations. |

`Unimplemented` mappings in `packages/client/src/lib.rs:656,2221` turn an
unsupported RPC into `client_protocol_incompatible`. Keep that refusal, the
version/capability handshake, and at least one version-mismatch test. They
provide a clear outcome if a component is upgraded out of order. The existing
handshake can still accept older peers advertising the same protocol version,
so cleanup needs an explicit supported-peer boundary before optional paths
become assumptions. The currently used pairing and revocation HTTP routes
(`apps/server/src/workers.rs:209`, `packages/client/src/lib.rs:1106`) and the
`hyper_util::client::legacy` library namespace (`packages/client/src/lib.rs:76`)
have current callers. Historical names in RPCs, Event tags and SQL are naming
choices. Renaming them offers little cleanup value and can break retained
Ledgers or confuse version mismatch detection.

## Keep

- **Development Ledger continuity where selected.** Keep the readers, hashes
  and replay tests needed by the retained history, including pending Receipts,
  input admission, and same-Command-ID recovery. A lost COMMIT response leaves
  the outcome unknown even on one build. Preserve the writer transaction,
  generation/binding fences, immutable intent, and atomic result ranges.
  Keep the current reader admission and diagnostic path until an explicit
  replacement safely rejects unreadable Ledgers and accounts for old in-flight
  work. The live reader lease, the schema generation, and Delivery input
  leases solve separate problems. Sources `packages/storage/src/ledger.rs:120,2376,2634`,
  `packages/storage/src/ledger/event_registry.rs:450,546`,
  `apps/server/src/lib.rs:180,191`.
- **Migration mechanics.** Keep SQLx history/checksum and schema validation,
  connection and lock budgets, transactional DDL and history updates,
  bounded startup migrations, explicit migrations when required, and
  SQLite/PostgreSQL initialization, failure and rollback coverage. Keep the
  generation/floor refusal or an equally clear format boundary while deployed
  development Ledgers exist. A fresh public release needs a distinct destination
  and an actionable refusal for unsupported Ledger input, including a v0.0.2
  database if the schemas happen to overlap. Back up and verify the old Ledger
  separately. Sources `packages/storage/src/compatibility.rs:230,269,311,394`,
  `packages/storage/src/sqlite.rs:107,178`,
  `packages/storage/src/postgres.rs:297,368`.
- **Low-cost foundations.** Keep explicit Event kind/version tags and unknown
  version rejection, stable Protobuf numbers and reserved tags, generated
  binding checks, and handshake negotiation. Keep provider/hook ownership
  guards and credential scoping. These protect user settings and delivery
  across matching builds. A v0.0.2 Homebrew hook fingerprint is a separate
  local ownership decision, so drop it only when the clean-install instructions
  cover removing previously installed hooks with the old executable.
  Sources `packages/storage/src/ledger.rs:3304`,
  `packages/protocol/tests/generated.rs:1`,
  `apps/cli/src/hook_settings.rs:30,184`.

## Documentation to reconcile

| Current text | Suggested English wording |
| --- | --- |
| `AGENTS.md:35` and `docs/adr/0005-storage-and-speed.md:32` require readable supported upgrades and a compatible preceding release. | “For v0.0.3, start a new Ledger. For each development-build replacement, declare whether the backed-up Ledger can be retained. Keep migration history and Event versions independent, and reject unsupported Ledger formats before serving.” |
| `docs/adr/0003-protocol-transport-and-auth.md:28,71` assumes additive schemas and negotiable version skew. `docs/adr/0004-delivery-and-state.md:56,74,218` and `docs/adr/0011-seated-run-authority.md:57` describe mixed peers or older readers. | “Use matching builds for coordinated deployments. The handshake rejects unsupported peers. Reconnect and recover durable work within a supported deployment. Decide retained development Ledger support for each replacement.” Record the policy change against the ADRs and preserve their historical decisions. |
| `docs/operations/upgrade-v0-0-3.md:3,77,259,347,365`, `docs/operations/server.md:23,55`, `README.md:99`, and `docs/roadmap/v0-0-3.md:19,105` imply an in-place cutover, shared Ledger, or readable rollback. | “Stop the v0.0.2 deployment and keep a verified backup. Start the matched v0.0.3 components with a separate empty database and enroll Workers there. For rollback to v0.0.2, use the original deployment and its verified Ledger. Keep new records separate.” Preserve backup verification and readiness steps and scope any same-Ledger procedure to accepted development replacements. |
| `docs/release-candidates.md:106,120`, `docs/release/candidate-template.md:17`, and `openspec/changes/publish-release-candidates/specs/release-distribution/spec.md:31` leave a conditional RC-to-v0.0.2 path. `TODO.md:45` still requires mixed-version acceptance. | “Evaluate RC-to-final Ledger reuse for the specific candidate. Use separate Ledgers and matching executables when returning to v0.0.2.” Replace mixed-release acceptance with matched-build and mismatch-refusal checks. |
| `docs/conventions/cli.md:137,318`, `openspec/changes/rename-assignment-to-task/tasks.md:3,13`, `openspec/changes/show-run-member-status/tasks.md:14`, and `openspec/specs/run-ledger/spec.md:88` encode compatibility expectations at individual surfaces. | “Historical test evidence describes the versions tested. Current acceptance covers matching peers and only the development Ledger histories explicitly retained.” Supersede applicable active requirements by change and keep archived evidence intact. |

Suggested line for both CHANGELOG and release notes:

> **Breaking deployment change:** v0.0.3 starts with a fresh Ledger and requires matching CLI, Worker, and server builds. Keep v0.0.2 records in a separate backup.

## Order and size

1. **Small to medium, policy and cutover.** Publish the release boundary and
   fix the operator instructions first. Verify safe separation of the fresh
   and old Ledgers, pairing against the intended deployment, and compatible
   restart or rejection before removing any safety checks.
2. **Medium, mixed-peer paths and release-only fixtures.** Remove the
   tagged fixture suites and clearly obsolete remote-peer alternatives.
   Keep version mismatch rejection, same-build workflow tests, and archives
   as provenance. Split fixture retirement from runtime edits if they affect
   different owners or are easier to verify independently.
3. **Large, stored formats and migration policy.** Decide which backed-up
   development Ledgers remain readable per change. Then consider pruning old
   write shapes, optional replay shims, and live-reader policy in separate
   storage changes. Verify fresh SQLite and PostgreSQL, supported
   development replacements, rejection of unsupported history, and repeat
   commands across restart before shipping that pass.

Verification was source/history inspection and static line counting only.
No automated tests, live database checks, or performance measurements were run.
