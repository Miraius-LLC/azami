# Compatibility cleanup Stage 2 implementation plan

Baseline `db96359f` from freshly fetched `origin/develop`. This plan follows
the Stage 2 item in [release scope](../roadmap/v0-0-3.md#remaining-release-work), the two need
reviews (commits `241f6f91` and `78c75d13`), and the fresh-Ledger decision
in the Stage 1 candidate (`f4e8f9e8`). The public target is a fresh v0.0.3
Ledger with matching components. Development-Ledger reuse remains a separate
decision for each replacement. The implementation must follow the Stage 1
admission guard before any change that would make an existing Ledger unreadable.

## Sequence and overlap

**Shared** marks a file also changed by the shared Formation entry candidate.
The comparison used its committed branch at `1abfccc0` against its merge
base and the read-only status of its in-progress integration. **Integration**
marks a file seen in that integration's pending changes, without attributing
them to shared entry alone. Recompute both sets on the landed integration
commit before starting the follow-up. Shared-entry-only paths below use
line numbers from that candidate, while other paths use `db96359f`.

1. **Independent first change.** Retire the frozen protocol integration
   test and four fixtures in the first row. Keep the current protocol tests
   and check that no active check references the retired files. If needed,
   establish a current schema round trip before deleting the frozen one.
   This is five paths, 1,129 text lines and 31,462 fixture bytes, including
   three binary fixtures. It removes three release-specific test cases.
   Reconcile the references in `packages/protocol/src/lib.rs` and the
   retained Ledger fixture README, including its checksum. No wall-clock
   savings were measured.
2. **After shared entry.** Meet the
   [Ledger fixture removal gate](#ledger-fixture-removal-gate) before
   retiring the frozen Ledger fixtures and their module registration.
   Then remove the previous-CLI opt-in case and its
   ignored-test registration. The Ledger group is seven affected paths,
   about 643 existing lines including the module registration and reference,
   and 175,734 fixture bytes. Remove only the mixed invocation and its arms
   from the shared smoke helper. Split fixture cleanup from runtime changes
   so each change is reviewable on its own.
3. **After shared entry, with the refusal in the same change as each removed
   runtime fallback.** Start with shared-entry and Member/Team reads, then
   Worker negotiation and delivery. Check the final supported peer boundary
   before deleting any features advertised by the landed build. Keep the
   current same-build routes covered. Split Worker work by admission,
   recovery and cancellation if their focused tests span separate fixtures.
   Update affected active OpenSpec requirements before changing externally
   visible behavior. Keep the prior acceptance records in history.
4. **Stage 3 or a separate local-state change.** The retain rows explain
   what is outside Stage 2. Confirm actual retained development formats
   before pruning stored codecs, receipt lookup, or migration policy.

## Remove

| Item and source | Implementation and coverage |
| --- | --- |
| Frozen protocol contracts in `packages/protocol/tests/release_contract.rs:6,42,80`. Inputs in `packages/protocol/tests/fixtures/v0.0.2/create.bin`, `created.bin`, `report.bin` (whole binary files), and `formation.proto:1–999`. | Remove the three old-wire assertions and inputs. Keep the current schema, reserved field numbers, current encoding exercises, and `packages/protocol/tests/generated.rs:15–34`. Update the release-fixture reference in **Shared** `packages/protocol/src/lib.rs:9–10` in the early change. |
| Frozen Ledger contracts in `packages/storage/src/ledger/release_contract.rs:14,133`. Inputs in `packages/storage/tests/fixtures/v0.0.2/README.md:1–191`, `SHA256SUMS:1–8`, `capture.patch:1–152`, `events.jsonl:1–34`, and `ledger.sql:1–35`. **Shared** `packages/storage/src/ledger.rs:16,5463` references and registers the tests. | Meet the Ledger fixture removal gate before removing the two release-specific checks and fixtures together. Preserve current SQLite and PostgreSQL replay, migrations, receipt range and idempotence coverage in `packages/storage/tests/ledger.rs`. Refer historical descriptions to their original revision, including `docs/research/reserved-member-ids.md:34` if a live path would otherwise go stale. |
| Pre-Stage-B binary case in **Shared** `apps/azami/tests/cli_smoke.rs:3791–3802,3885–3889,4107–4124,4671,6392` and **Shared** `xtask/src/main.rs:271`. | Remove the opt-in invocation, environment lookup, old-binary-only helper/branches and its exception. Preserve the same-build Role addition, current CLI output and authorized report assertions. `docs/reviews/stage-b-seated-team-acceptance.md:45–49,74` remains historical evidence. |
| Successful empty compatibility handshake in `packages/protocol/tests/worker_connection.rs:36–46`. **Shared** `apps/azami/tests/cli_smoke.rs:3221,3256–3261` includes a no-observation case. | Remove a standalone assertion only if it exists solely to validate old release interoperation. Keep current minimal/no-provider capability decoding, no-observation behavior where supported, and malformed or absent required capability rejection. This small test can stay with the peer change so its replacement is visible. |
| Frozen pre-overview JSON in `apps/cli/tests/fixtures/run-status-legacy.json:1` and `README.md:3–12` in the same directory, exercised by **Shared** `apps/cli/src/formation.rs:3855–3970`. | The fixture is synthetic pre-overview output, not a tagged v0.0.2 binary. Retire the old-peer expectation after moving its field-shape checks to a current response with non-null deferral, abandonment and late-receipt values. Keep exact JSON coverage of current fields, historical opaque IDs on a retained development Ledger, and ordinary Member scope. |

## Replace successful fallback with typed refusal

| Item and source | Required behavior and test changes |
| --- | --- |
| **Shared** `packages/client/src/lib.rs:1386–1417` repeats negotiation after a Worker-auth rejection to identify an older server. **Integration** `packages/client/src/tests.rs:333` covers both outcomes; `:793,1757,1887,2029` already test pre-dispatch refusal for other capabilities. | Remove the compatibility-only second handshake once supported-peer rejection is explicit. A definite authentication rejection remains an authentication error. Keep the tests proving no command dispatch after rejected capability, identity, or auth checks. |
| **Shared** `packages/client/src/lib.rs:1860–1900,2742–2812` clears the overview for a peer lacking its capability. `apps/cli/src/run_member_status.rs:37–40,462` renders and tests that compatibility-only absence. **Shared** `apps/server/src/formation_reads.rs:130` provides the current projection. | Require the current overview for supported status calls. Missing required capability or missing mandatory response is typed incompatibility. Keep a current response that explicitly reports no observation, stale observation, ended Team, or restricted scope. Those are meaningful current states. |
| **Shared** `packages/client/src/formation_entry.rs:41–105`, `apps/azami/src/formation_entry.rs:264` and the entry selection in `apps/azami/src/main.rs:312,883,981,2552` introduce confirmed legacy fallback from shared preparation. **Shared** `openspec/changes/share-formation-command-entry/specs/formation-command-entry/spec.md:163–177` specifies that contract. | For commands assigned to shared entry, a missing route/capability yields typed refusal before mutation. Keep still-current RPCs used by supported paths, including any Operator/Worker uses, and retain fresh authority plus same-ID reconciliation after possible dispatch. Keep stdin/body reuse needed for the current command and no blind retry after uncertain writes. Update active shared-entry scenarios to match the cutover policy. |
| **Shared** `apps/azami/tests/shared_entry_compat.rs:445–451,859–889` adds a Homebrew-release process case plus two pinned development matrix cases; **Shared** `xtask/src/main.rs:270–278` tracks their exclusions in that candidate. | Remove the release-binary dependency and its exception. Retain the matched-build command, authority, no duplicate effects and rollback assertions. Replace mixed-success cases with refusal or explicitly approved development-Ledger verification as appropriate. The SQLite/PostgreSQL matrix is a separate preceding-development artifact test, so preserve its applicable recovery evidence and scope its execution to the supported migration. Keep same-build wrong-seat checks. |
| **Shared** `packages/client/src/lib.rs:1434–1555` negotiates Worker modes and optional caps. **Integration** `apps/worker/src/connection.rs:406,584,633` may omit observations/receipt forwarding/input; **Integration** `apps/worker/src/delivery.rs:1024–1064` silently leaves oversized work pending when a peer cannot record the reason. **Shared** `apps/server/src/workers.rs:469–499,1045–1058,1168–1194` gates the corresponding peer capabilities. | When configured for current native delivery, reject missing required peer features before admission or return an explicit typed failure for the operation. Report payload-too-large on the matched path. Preserve no-provider and clock-unavailable outcomes, backend prerequisites, Worker enrollment and origin checks, and reasoned pre-input deferrals. Prove malformed offers and absent admission support still cannot send input. |
| **Integration** `apps/server/src/workers/registry.rs:365–367,424–479,1140–1148` and `apps/server/src/workers/registry/cancellation.rs:23–56` skip or defer some work for unsupported Workers. **Shared** `apps/server/src/workers/tests.rs:3813–3830,3908` checks successful old-worker subscription with limited work or cancellation deferral. Registry denial test at `:1333` and **Shared** `apps/cli/src/formation.rs:3229` cancellation guidance cover adjacent behavior. | Replace old-peer-only success with a refusal scoped to the selected mode. Keep rejection of unsafe input and visibility of previously recorded deferrals. If a matched build can legitimately lack a capability, preserve its explicit limits and observable deferral. Keep current recovery/deferred/cancellation tests and the blocked-authority variant. Do not turn historical deferral kinds into unreadable history. |
| **Shared** `apps/server/src/run_commands.rs:727,834,1646` handles optional/legacy seating intent. **Shared** `apps/azami/tests/cli_smoke.rs:3755,4567–4647` exercises a mismatch with no duplicate Members. | Treat an unsupported incoming intent as a typed refusal before a write once current callers are verified. Keep the mismatch/no-duplicate test with current intents and keep versioned historical reads, including replay of an approved development Ledger. Defer changes to accepted historical storage writes and Event codec selection to Stage 3. |

Reuse `client_protocol_incompatible` and the existing exit classification
when a required version, route or capability is missing. Keep the typed
`Unimplemented` mappings in **Shared** `packages/client/src/lib.rs:717,2295`
and the handshake at `:2135–2183,2347`. If a structured reason is needed,
use a known operation or capability label. An example message is
“Team status requires a matching Azami server build. Check the CLI with
`azami --version` and confirm the running server and Worker builds before
retrying.” The Worker counterpart should identify its missing mode, leave
input closed, and point to the existing Worker status/build guidance.
Keep a detected credential or seat rejection distinct from incompatibility.
Missing support must never trigger a write with another credential or
another Command ID. Compatibility checks should rely on the selected
operation's supported contract. The current wire number alone cannot
distinguish every old peer. Message catalogs `locales/en.ftl:266` and
`locales/ja.ftl:266` are **Shared / Integration**.

## Retain and why

- Stored-state policy and current data paths: **Shared / Integration**
  `packages/storage/src/compatibility.rs:230–353`, **Shared**
  `packages/storage/src/ledger.rs:2089,2274,2551,3443` and
  `packages/storage/src/ledger/event_registry.rs:450,546,592`; **Integration**
  `packages/storage/src/ledger/seating.rs:12–41`,
  `packages/storage/src/ledger/v1.rs`, and `packages/storage/tests/ledger.rs:635,995,1794,2041,2480`.
  Keep migration transactions, reader admission, versioned codecs, historical
  command ranges, same-ID replay, and safety checks on old delivery evidence
  for development Ledgers that are approved for reuse. This includes the
  fallback after definitive reader-gate rejection in **Integration**
  `apps/worker/src/delivery.rs:79–110,2095–2126` until Stage 3 resolves that
  storage policy. The unconfirmed admission/reoffer fences serve same-build
  failures. Keep both adapters' current migration, rollback and malformed
  schema coverage, and preserve the ability to refuse an unsupported Ledger.
- Current connections and host facts: keep authentication, transport errors,
  current pairing/revocation HTTP operations and negotiation. A Rust
  `hyper_util::client::legacy` namespace in **Shared**
  `packages/client/src/lib.rs:77,2333` is the current HTTP adapter.
  **Shared** `apps/server/src/workers.rs:1237–1255` consumes the additive
  waiting-detail field on current requests. The old-peer comment can be
  updated while retaining the current classification. Keep the optional waiting
  detail and base reason asserted at **Shared**
  `apps/server/src/formation_reads.rs:475–530` and the current renderer at
  **Shared** `apps/cli/src/formation.rs:389,626,3270`. Rename the test to
  describe current output rather than older clients. Server recovery for
  missing capabilities must never authorize an unverified session.
- Local installed state: **Integration** `apps/cli/src/hook_settings.rs:29–45,190–244,747,803,899`
  contains v0.0.2 executable fingerprints and tests using synthetic keg paths;
  `apps/worker/src/receipt_host.rs:176` accepts a local legacy hook.
  Keep ownership, removal/refusal and already-persisted Hook Receipt validation.
  An old executable footprint is a separate local lifecycle question.
  If it is retired later, make the supported transition remove the old hook
  with its owning installation and preserve the no-clobber tests. Tests of
  protected settings and refusals in **Shared** `apps/azami/tests/cli_smoke.rs:7488,7719,7812,8297`
  use current binaries. Their legacy data exercises diagnostics and safety.
  Likewise unversioned configuration in **Shared** `packages/config/src/lib.rs:192,218,308`
  and local service definitions in **Integration** `apps/azami/src/worker_service/tests.rs:802`
  and `worker_service/systemd.rs:486` remain separate decisions.
- Release-version test inputs such as `xtask/tests/release_version_guard.rs:143,288,320,428,454`
  and `xtask/src/release_version.rs:206` exercise publishing/package selection
  with synthetic tags and metadata. They require no old binary or Ledger.
  Keep these checks and historical release/experiment records.
- Protocol messages and SQL names that still say Run or Assignment are
  current contracts. Keep their tags and identifiers, generated-bindings
  verification, and coverage for auth, scope, failure and replay on the
  currently shipped entry points.

## Implementation verification

### Ledger fixture removal gate

Before deleting the stored fixtures or their tests, record a
coverage mapping from each behavior below to an exact surviving or
replacement test and its passing result. Add missing checks while the
frozen tests are still present. Use only development Ledger formats that
the candidate explicitly approves for reuse.

| Existing coverage | Required evidence before removal |
| --- | --- |
| `release_contract.rs:14` and the populated-field audit in the fixture README | Decode retained versions with populated optional fields and assert their values. Cover source timestamps, attribution and receipt evidence, prior/current generations, admission IDs and follow-on metadata where the retained formats use them. Compare the behavior to the populated samples before deletion. |
| `release_contract.rs:133` and its stored command ranges and report content | Open an approved development Ledger, replay its history and retry the same Command IDs with the original actor and intent. Verify the saved responses and report body, unchanged Event count, and refusal of changed actor or intent. Cover both SQLite and PostgreSQL through the retained or replacement tests. |

Keep the coverage mapping with the removal change. The public cutover
still starts with a fresh Ledger.

### Checks for each slice

### Evidence from the separate cleanup branch

The v0.0.2 capture and its two tests ran alongside the replacements on
SQLite before removal. The focused comparison passed all ten tests.
The complete storage suite passed 147 tests with SQLite and PostgreSQL 19
after the removal and 148 after extending the PostgreSQL coverage. The
current Ledger uses SQLite baseline 0020 or PostgreSQL baseline 0016.

| Retired coverage | Baseline coverage |
| --- | --- |
| Populated optional fields, source timestamps, attribution, and delivery metadata | `sqlite_baseline_event_encodings_preserve_populated_fields` and `postgres_baseline_event_encodings_preserve_populated_fields` check committed versions and values for communication and source Team, native session and its evidence, previous and current generation, admission ID, no-input details, late Receipt, and deferral. It reads the stored rows back and compares the decoded Events and actor. `native_bind_v2_waits_for_all_readers_to_support_the_new_version` and `seating_intent_replays_only_the_recorded_actor_run_and_selection` keep the reader gate and actor/intent boundaries. `reads_and_writes_frozen_v1_payloads` keeps the current v1 byte fixtures. |
| Populated Ledger reopen, exact Command IDs, and Report contents | `sqlite_admission_resumes_active_team_from_baseline` and `postgres_admission_resumes_active_team_from_baseline` replay a current Team and preserve its Task reference and scope. They match the original seating and Task projections and command ranges across connections, reject a changed actor or changed intent, read the entire 64 KiB Report body, and check the Event history before and after retries. `report_content_keeps_legacy_reports_readable_and_retries_the_original_body` and its PostgreSQL counterpart keep cross-Team scope, retention, and content rollback coverage. |
| Old Ledger admission | `baseline_matches_the_previous_schema_and_rejects_it_unchanged` and `postgres_guard_refuses_unknown_and_old_ledgers_without_writes` retain the refusal and no-write checks. The PostgreSQL case compares the full migration history, Event, Command range, and Report body after each refusal. The public cutover starts with a fresh Ledger. |

### Checks for each slice

Retire the pinned previous CLI release check for v0.0.3. The release starts on a fresh Ledger with matching Server, Worker, and CLI builds.
The [historical Stage B record](stage-b-seated-team-acceptance.md#reproduce-the-focused-checks) keeps its original reproduction steps.

After every slice, check the diff and references, and run the focused
current protocol, CLI/client/server or storage assertions for the touched
boundary. Prove unsupported peer refusal before dispatch or input,
a matching peer's success, and unchanged failure behavior after a lost
response or credential rejection. Cover both storage backends for changes
to persisted behavior. If a source proto changes, regenerate and verify
the checked-in bindings. Verify that active tests, ignored-test selectors,
and CI no longer require an actual v0.0.2 executable or Ledger. Preserve
coverage of current behavior when removing a combined fixture. Run the
full suite through `mise run check:shared` for the implementation candidate.
This plan was checked by source and diff inspection, with no build or test run.
