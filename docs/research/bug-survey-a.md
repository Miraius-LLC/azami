# Bug survey A

Independent source review of `16710fc` (`origin/develop` at review start).
The incident descriptions were leads. The evidence below comes from the
checkout. No incident was reproduced, and no deployment, database, or
performance trial was run. Impact and effort are estimates. Confidence
describes the code path separately from the frequency of its trigger.

## Findings

### A1. Enrolling again can replace the local Worker identity

**Evidence.** `worker join` redeems pairing before saving the returned
credential under the Worker scope and server origin, then saves the
selected origin (apps/azami/src/main.rs:1453–1462). The protected file
writer validates the existing file and renames over it
(packages/config/src/credentials.rs:379–404). Pairing redemption consumes
the pairing and returns its registered Node
(packages/storage/src/workers.rs:122–150,171–174). None of those checks
establish that the previous and newly issued Node are the same.
`worker recover` uses the already saved identity instead
(apps/azami/src/main.rs:1464–1473).

**Assessment.** High severity, high confidence in replacement. Joining
again at the same origin with pairing for a different Node can leave all
old seats attached to a Node the local Worker no longer uses. This does
not establish that the stored seats were deleted. Medium effort across
local enrollment and recovery. Overlaps A7's guidance and A8's separate
failure window.

### A2. Native route selection can time out without recording a deferral

**Evidence.** Codex route lookup returns an optional executable under the
offer deadline (apps/worker/src/delivery.rs:929–931). A missing route
at that deadline can return `Ok(())` before the deferral and diagnostic
branches (same file:936–971). The deferred candidate scan requires a
recorded recoverable deferral (domain/formation/src/run/recovery.rs:102–120).
Fenced reoffer excludes a generation that already held the Delivery
(domain/formation/src/run.rs:931–946).

**Assessment.** High severity, high confidence in the branch. A lookup
that exhausts its budget before input can leave a Delivery pending,
with neither a reason nor automatic retry while the connection stays
up. Scope the case to pre-admission route selection. Unknown outcomes
after admission still need the existing fence. Small to medium effort.
Overlaps A4 in recovery classification and A9 in the cost of finding
pending work.

### A3. An obsolete offer can veto Worker retirement

**Evidence.** `delivery_is_pending` excludes cancellation, recorded
deferral, abandonment and receipts, but does not exclude a normally
closed Task, an obsolete Task generation or a changed seat
(domain/formation/src/run.rs:875–885). Retirement requires every pending
offer of that generation to be reofferable (same file:891–898).
Reoffer in turn requires an eligible Task and unchanged generation and
binding (same file:911–928, domain/formation/src/run/cancellation.rs:112–140).
The retirement RPC returns `worker_retirement_pending` if this audit
returns false (apps/server/src/workers.rs:734–759).

**Assessment.** High impact on cutover, high confidence in the predicate
mismatch. For example, a Task may receive a result through its assigned
Member's inbox and close while its undelivered reservation remains. That
obsolete offer can keep repeat installation from switching the Worker on
the same generation. Medium effort to distinguish obsolete offers from
unresolved input and cover both. A2 creates a similar pending reservation.
A9 shares the retirement audit but is about its cost.

### A4. A transient foreground mismatch can permanently block safe recovery

**Evidence.** Readiness maps `ForegroundChanged` to `BindingChanged`
alongside actual identity and binding mismatches
(apps/worker/src/delivery.rs:935–949). The domain classifies that outcome
as blocked and excludes it from later readiness checks, even when the head
already has non-submission proof
(domain/formation/src/run/recovery.rs:19–28,102–120).

**Assessment.** High impact on an affected Task, medium confidence in
the workload trigger. A temporary foreground change that resolves to the
same bound session can make an otherwise safe deferred Delivery stay
blocked. Actual changes of recipient still require refusal. Medium effort
to verify the adapter's classification against observations. Overlaps A2
in selection handling but requires a distinct recovery regression case.

### A5. A missing Receipt can leave completed work impossible to close

**Evidence.** An admission without deferral, abandonment or Receipt is
unresolved (domain/formation/src/run.rs:189–194). Task close and cancel
test for unresolved input before closing (same file:811–828,1022–1036).
A result report therefore does not by itself clear this condition. Hook
forwarding has a 900 ms budget (apps/worker/src/delivery.rs:3047), and the
managed host acknowledges after session observation and save
(apps/worker/src/receipt_host.rs:180–193). Intake failure and the absence
of a hook are separate cases.

**Assessment.** High impact when an agent worked without a Receipt,
high confidence in the closure guard. The guard protects against duplicate
input. The gap is distinguishing missing or failing hooks from active input
and explaining the existing resolution path. Medium effort to verify
visibility and recovery at the user boundary. Overlaps A2 when the UI
shows pending work. Their evidence states differ.

### A6. A historical Member ID can change the meaning of self

**Evidence.** `member show` first substitutes the caller's literal ID for
`self`, then tests that substituted string for `coordinator`
(apps/cli/src/member_current.rs:193–215). A non-coordinator's overview is
filtered to their own row (packages/application/src/member_status.rs:55–74).
A literal Member ID of `coordinator` can exist in stored data. The existing
audit records the legacy admission and replay paths
(docs/research/reserved-member-ids.md).

**Assessment.** Medium severity, high confidence. A historical
non-coordinator with that ID can get a credential rejection for their
own status, despite valid credentials. Server-side row filtering still
applies. Small effort. Shares historical ID coverage with the reserved-ID
work, which only addresses new placements.

### A7. Worker enrollment feedback conflates several different outcomes

**Evidence.** Empty redirected and terminal pairing input returns the
generic authentication failure (apps/azami/src/main.rs:1859–1869,
apps/azami/src/worker_pairing.rs:165–172). Worker errors classified as
restore-enrollment point at `azami worker join --help`
(apps/cli/src/failure.rs:497–512). Successful join and recover return after
save with no human success message
(apps/azami/src/main.rs:1453–1473,207–215). JSON has a success envelope.

**Assessment.** Medium severity, high confidence. A user can confuse a
blank input, an enrollment failure and a successful quiet operation,
then repeat an identity-changing command. Small effort to separate
guidance and success states. Overlaps A1 and A8. Empty input is detected
by the implementation.

### A8. Pairing can be consumed before the user has a usable credential

**Evidence.** The server consumes pairing and commits the digest change
before returning the only copy of the new credential to this caller
(packages/storage/src/workers.rs:134–150,171–174,
apps/server/src/workers.rs:613–638). The terminal join can be interrupted
while the enrollment request is outstanding
(apps/azami/src/worker_pairing.rs:25–35). Its error suggests recover
(apps/cli/src/failure.rs:527–532). Recover requires an already saved
credential (apps/azami/src/main.rs:1464–1473).

**Assessment.** Medium severity, high confidence in the boundaries.
After a lost response or local write failure, the pairing can be unusable
and recovery can only reuse a prior credential if one exists. Live
frequency is unknown. Small effort to assess and correct the next action.
Potential protocol work would be larger. Overlaps A1 at credential save
and A7 in error guidance.

### A9. Candidate scans repeatedly replay old histories

**Evidence.** Deferred candidate queries page by registration, with no
terminal-Team filter in the query, and read and replay the entire Team
once per matching registration, including repeated registrations for the
same Team (packages/storage/src/ledger/recovery.rs:69–99). The cursor
returns to zero after reaching the end. Retirement separately reads every
Team with a reservation for the Node and replays them under the write fence
(packages/storage/src/ledger.rs:1502–1550).

**Assessment.** Potentially medium impact, high confidence in repeated
work and low confidence in user-visible latency without measurements.
Long histories may delay eligible recovery or retirement. Medium effort
to measure and locate where the cost matters under a representative
workload. Overlaps A2–A4 in user-visible delay. It cannot explain an
individual Delivery disappearing from the scheduling criteria.

## Triage proposals

- **Do:** A1–A5 affect identity, Delivery progress or the ability to finish
  work. Treat them as separate failure cases and keep the input fence.
  Include A6 with historical ID coverage and A7 with enrollment work so
  the user sees the correct outcome through existing commands.
- **Defer:** For A8, consider changing the enrollment protocol only after
  confirming the frequency and whether clearer recovery guidance suffices.
  A reproducible lost-response incident without usable recovery is a
  trigger. For A9, queue a disposable long-history trial if recovery or
  cutover misses its expected time or the Ledger grows materially.
- **Reject:** Treating a timeout, disconnect, missing Receipt or successful
  result report as proof of non-input would allow duplicate input. Treating
  the selector names as invalid during historical replay would make
  existing records unreadable. A new command for each symptom would add
  operational choices where existing read and failure surfaces already exist.
