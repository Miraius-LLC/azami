# Verifying the actor of a historical Team retry

Source inspection at `16343da`. Shared-entry references are to its design
and ADR 0012 as read at `b4d5de1` (descendant of `b9bfab0`). This is a
design draft for the historical-seat retry item (`TODO.md:62–63`). The
initial case is a seated coordinator retrying a follow-on `team create`
after the source Team ends.

## What the current path does

| Step | Evidence |
| --- | --- |
| Select and verify an acting seat | `apps/azami/src/main.rs:235–266,343–348` resolves missing Member selectors from discovered seats, even when a Command ID was supplied. Discovery pins and rechecks the locally observed origin, pane and session, and uses the enrolled Worker credential (`main.rs:1201–1242,1282–1326,1339–1360,1828–1841`). Storage checks durable registration and excludes ended Teams (`packages/storage/src/ledger.rs:941–965,3509–3529`). Explicit actor selectors can bypass discovery but still require the credential exchange (`main.rs:1201–1216,1791–1825`). |
| Exchange and authenticate | The Server checks the Worker Node, pending proof, current binding and observation revision (`apps/server/src/workers.rs:911–956`, `apps/server/src/worker_access.rs:119–157`). Mutations authenticate with `allow_ended_coordinator = false` (`apps/server/src/lib.rs:118–129`, `apps/server/src/workers.rs:375–421`). The ended-coordinator read scope is for late receipts (`packages/application/src/authorization.rs:110–112,139–154`). |
| Dispatch a follow-on create | The CLI resolves new seat labels against the picker before sending the request with Command ID and source Team (`apps/cli/src/formation.rs:2617–2644`). The Server authenticates and authorizes the source before loading the destination derived from the Command ID; the source must be active and in the same Formation for a Member create (`apps/server/src/run_commands.rs:190–263`, `packages/application/src/authorization.rs:131–147,164–179`). The write transaction rechecks the source coordinator and session (`packages/storage/src/ledger/seating.rs:62–103`, `domain/formation/src/run/seating.rs:167–185`). |
| Match the recorded command | Storage looks up Command ID to find the destination Team and event range, with an older single-event fallback (`packages/storage/src/ledger.rs:2030–2066,2372–2409`). Replay checks the range, route-specific intent or recorded events and actor, including Report body digests where applicable (`ledger.rs:3054–3118,3191–3209`). Member seating retry equality compares Member and Role without the session (`packages/storage/src/ledger/seating.rs:188–203`); this is a comparison after authorization. Some active Task create retries can reoffer an unadmitted Delivery (`ledger.rs:2401–2408`). |

The follow-on event records the source Team and actor attribution. Its new
seat events place Members in the destination Team. They do not place the
source actor or store that actor's source placement Event ID
(`packages/application/src/lib.rs:107–130,218–248`). The existing CLI
fixture expects exit 2, `member_selection_no_match`, and an explicit owning
Operator inspection hint after source end
(`apps/azami/tests/cli_smoke.rs:6036–6058`). The earlier
[historical-seat research](historical-seat-retry.md) has no production
frequency measurement.

## What placement identity establishes

Shared-entry `design.md:76–92` and ADR 0012:33–39 derive the placement
identity from the committed Event that placed the Member in the Team.
Unrelated Events leave it unchanged. Withdrawal or a move away and back
ends the placement even if the Node, pane, session, Member and Role later
match. The implementation uses ordered replay and compares the Event ID
along with live binding facts
(`packages/storage/src/ledger/member_entry.rs:44–98,200–225` at `b4d5de1`).
Use that same definition for the historical prefix and the final source
state. Keep generation and observation revision as fresh liveness checks.
The Command ID and placement Event ID identify records. Authority comes
from independently verified evidence. Shared-entry proof is issuer-local,
expiring and single-use; a fresh, scoped reconciliation must establish
authority again (ADR 0012:56–77; shared-entry `design.md:94–125`).
The current shared-entry route set omits `team create`
(shared-entry `design.md:23–31`). A follow-on change would add the
reconciliation scope while leaving ordinary create on its current route.

## Options and trade-offs

### A. Reconstruct the original placement and verify continuity

Add a reconciliation-only mode to shared entry, initially for follow-on
Team creation with explicit source Team, original Command ID and pinned
intent. Authenticate the Worker at the configured origin. In one
authoritative storage snapshot, locate the committed batch internally,
check its route, source and original actor, and reconstruct the source
placement just before that batch. For supported histories, use the source
prefix before the first batch sequence. SQLite and PostgreSQL use a
database-wide event sequence, and the normal write path serializes source
validation and append under the writer fence
(`packages/storage/migrations/sqlite/0002_ledger_events.sql:1–19`,
`packages/storage/migrations/postgres/0003_formation_ledger.sql:1–29`,
`packages/storage/src/ledger.rs:120–142`,
`packages/storage/src/ledger/seating.rs:79–97`). Establish this ordering
for each supported writer or import path before enabling recovery for its
records. Decline if the batch, ordered prefix or bound actor is incomplete
or ambiguous. Wall-clock timestamps and the latest event for a Member ID
are insufficient.

Require the same placement Event ID in the source Team's final occupancy
and the same recorded Member, Role, Node, pane and session. Recheck the
authenticated registration and fresh Worker observation at disclosure.
This proves continuity under Azami's existing Worker and OS-user trust
boundary (`docs/adr/0003-protocol-transport-and-auth.md:116–129`). A
conversation resumed with the same verified binding can qualify, subject
to those checks. A replaced session, revoked Node, or a seat moved away
and back cannot qualify. This adds a narrow read path with no Event or
schema change, and can help with records already written. It cannot
independently identify the original process or cover every legacy history.

### B. Persist a command-scoped proof of possession

Before dispatch, have the invoking CLI retain a protected, high-entropy
recovery secret scoped to that invocation. Bind a verifier to the
confirmed source placement Event ID, authority mode, normalized intent
and Command ID, and commit it atomically with the command result. On
retry, require proof of possession and current enrolled-Worker authority
at the origin. A policy that accepts a replaced session then relies on
custody of the secret in place of live session continuity. Keep the
recovery scope read-only, with explicit retention and revocation rules.
This can survive Server replacement and, if the secret survives, loss
of the original session. It does not recover pre-feature results or prove
process identity when agents share access to the secret. It adds client
secret storage, new durable metadata and compatibility work, and needs
tests for leakage, loss and backup or rollback behavior.

For both options, return only the original receipt after proof and exact
intent matching. Keep route, source Team, resolved targets and input
bytes pinned; do not rerun the live picker or infer a replacement target.
For follow-on create, the original concrete destination seat bindings
must be available to the matcher, or recoverable unambiguously from the
authorized batch while still matching the supplied intent. Missing proof,
an absent result or a mismatch must produce no write or Delivery action.
Unverified callers receive a common unavailable outcome with no command
existence signal, result ID or body. Negotiate the mode by capability;
older peers keep their current behavior. Denial cannot trigger Operator
fallback. The owning Operator's existing inspection remains a separate
authorized read.

## Suggested first scope and acceptance

Start with A for an unchanged historical source placement. Keep the
current guidance for other cases. Consider B only if operational evidence
shows that loss of the original binding blocks recovery often enough to
justify durable credentials. Leave the TODO open until an end-to-end
fixture proves the original actor after source end.

Verify on SQLite and PostgreSQL by committing a follow-on, losing its
reply, ending the source and restarting the Server, then retrying from
the same verified binding. Assert that the original receipt is returned
with no new events in either Team. Repeat with a move away and back,
another Node or session, a revoked registration, different intent under
the same ID, missing result, ambiguous historical evidence and an older
peer. Also check a post-authentication observation change, unrelated
Events that leave placement intact, and that normal ended-Team mutation
remains denied.

Verification for this note was source inspection. The cited fixture,
workspace check and database trials were not executed.
