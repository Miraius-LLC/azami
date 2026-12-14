# Bug survey B — Worker identity, Delivery evidence, and CLI recovery

Reviewed `16710fc`, the checked-out `origin/develop` snapshot. This was a
source audit. The reported operational incidents guided the review. Prior
observations are attributed to their repository records below. No runtime
reproduction, benchmarks, or new frequency estimates were made. Severity
reflects the effect on users when the stated conditions hold.

## Findings

### B1. Joining the same server again replaces the local Node credential

**Facts.** Pairing allocates a new Node ID and redemption associates the
issued credential with that ID. The join path always enrolls before saving.
The local credential store keys Worker credentials by scope and origin, and
its final rename replaces an existing valid entry. Seats are tied to their
existing Node, pane, and session. A successful join returns the origin-save
result and emits no completion record. (`apps/server/src/workers.rs:246–266,
613–638`, `apps/azami/src/main.rs:755–757,1453–1462`,
`packages/config/src/credentials.rs:70–80,289–308,379–404`,
`apps/server/src/worker_access.rs:120–130`.)

**Impact and inference.** High severity, high confidence in the overwrite.
A subsequent Worker or Member credential exchange can use the new Node,
leaving all seats on the previous Node unusable through that registration.
This matches the supplied incident description. The source shows loss of
access to the seats. Their ledger records are separate from the credential
file. The number of affected seats depends on the old Node's workload.

**Effort and overlap.** Medium. The enrollment, local replacement, and
failure boundaries all matter. A remotely redeemed link can also outlive a
failed local save. B2 can then block Delivery even after intentional
re-enrollment. B8 covers the adjacent diagnostic gaps.

### B2. Managed Worker restart can get stuck on the previous Node's Receipt queue

**Facts.** The Receipt store locks an origin-specific directory, reads a
persisted `node-id`, and loads the selected Node's records. A managed host
rejects a ready child whose authenticated Node differs from the persisted
Node, even if the old queue is empty. That check precedes `Open` and the
initial ready loop discards the error. The child waits for `Open` before
entering its delivery loop. The foreground connection path separately
supports changing the selected Node and loads that Node's queue.
(`apps/worker/src/delivery.rs:3507–3549,3560–3578,3587–3592`,
`apps/worker/src/receipt_host.rs:123–161`,
`apps/azami/src/managed_worker.rs:528–541,1073–1078`,
`apps/worker/src/managed_connection.rs:35–55`,
`apps/worker/src/connection.rs:400–445,804–810`.)

**Impact and inference.** High severity, high confidence in the refusal
path. After an intentional replacement registration at the same origin, a
managed restart can leave the new child unable to deliver and present only
generic status. Receipts saved under the previous Node remain on disk and
outside the new Node's forwarding path. A service-manager reproduction and
the frequency of re-enrollment with a populated queue remain unknown.

**Effort and overlap.** Medium. Verification spans startup, durable
Receipt ownership, and operator status. Related to B1's trigger and B3's
missing evidence. Routing old evidence with the new credential would lose
its provenance.

### B3. A brief observation gap can discard Receipt evidence before durable intake

**Facts.** Managed intake requires exactly one current observation of the
hook's native session before writing the Receipt. It retries an unavailable
observation once within a bounded budget. A successful snapshot with zero
or multiple matching sessions fails immediately. The host discards the
validation error, keeping the failure out of its intake-fault status. The
hook performs one exchange after connecting. For a valid frame that fails
forwarding, it logs a generic acknowledgement failure. The installed Codex
hook also attempts to persist that diagnostic. A recorded single-host
trial observed one Claude Code input and one Result Report without a
matching hook Receipt. (`apps/worker/src/receipt_host.rs:180–193`,
`apps/worker/src/delivery.rs:673–711,3170–3229`,
`apps/azami/src/managed_worker.rs:944–959`,
`apps/azami/src/main.rs:123–147`.) [Single-host acceptance record](../experiments/formation/single-host-acceptance.md)

**Impact and inference.** High severity, high confidence in the code path.
A turn can start while its callback fails validation before the Receipt
reaches durable storage. With no other qualifying outcome, admitted input
remains unresolved and can block Task closure, cancellation, and affected
seat transfers. A missing hook enters the same unresolved state by a
different route. The recorded trial establishes the symptom. The path taken by that trial's callback remains unknown.
(`domain/formation/src/run.rs:189–194,811–833,1018–1036,1232`.)

**Effort and overlap.** Small for a useful diagnostic, medium to large
for evidence recovery across changing native sessions. B4 concerns what
the coordinator sees afterward. The [native session mismatch investigation](native-session-mismatch.md)
records a separate pre-input failure. Its rejected route protects the seat
boundary.

### B4. Task close drops the unresolved Delivery ID and points to syntax help

**Facts.** The server sends the same `UnresolvedDeliveryInput` detail for
ledger failures in both close and cancel. The client extracts the ID for
cancel only. Close maps the rejection to generic `RunWrite`. Its inspect
command is reserved for other error codes, so this case falls through to
`azami task close --help`. The documented action for unresolved input
requires the Delivery ID and the owning Operator after the lease and grace
period. (`apps/server/src/run_commands.rs:571–597,1052–1060`,
`packages/client/src/lib.rs:157–177,1537–1579`,
`apps/cli/src/formation.rs:1109–1124,1216–1228`,
`apps/cli/src/failure.rs:598–620,703–705,883–893,912–921`.)
[CLI conventions](../conventions/cli.md#failure-codes-and-recovery)

**Impact and inference.** Medium severity, high confidence. A coordinator
with a recorded Result gets syntax help instead of the identifier needed
to investigate a potentially successful handoff. The extra round trip is
especially costly while there is no Receipt and several Tasks are open.

**Effort and overlap.** Small. The server detail, typed cancellation
diagnostic, and read-only Team status path already exist. B3 can trigger
this problem.

### B5. Task wait repeatedly rereads consumed pages and resets idle backoff

**Facts.** Each Task's next request uses its saved page token. An exhausted
page saves an empty token, and the server interprets an empty token as
sequence zero. After visiting older pages again, any nonempty next-page
token makes the CLI reset its delay to zero, even if all the reports on
that page were already consumed. By inspection, a single Task with 101
existing progress reports and no Result repeatedly reads the first 100
reports, then the last one. The terminal page can incur the initial delay
on every sweep.
The server reloads the authorized projection and fetches Report bodies
for every page. (`apps/cli/src/task_wait.rs:106–121,161–179,199–205`,
`apps/server/src/formation_reads.rs:376–397,417–429`,
`packages/application/src/run_reads.rs:359–389`,
`apps/azami/src/main.rs:2413–2427,2445–2459`.) [Documented polling behavior](../task-wait.md)

**Impact and inference.** Medium severity, high confidence in repeated
reads. A long Task history can continuously trigger fast pagination even
with no new reports. Multiple waiters can amplify ledger reads. Actual
load and how often Tasks cross one page are unknown. Returning an already
handled Result for a Task that remains selected is documented behavior.

**Effort and overlap.** Medium. Changes here must preserve report order,
per-Task cursors, and the documented Result behavior. This overlaps B6
only in the general cost of resolving uncertain outcomes.

### B6. A mixed-version oversized Offer can stay pending without its reason

**Facts.** A Worker checks its rendered Codex payload size before binding
the session or requesting input admission. When the server lacks the
specific payload-size capability, that branch logs a local diagnostic
and returns success without reporting deferral. The server's pending
projection remains eligible while the reservation has no recorded
deferral or Receipt. Deferred recovery requires a recorded eligible
deferral and proof. A separately fenced reoffer can recheck an offer under
a later compatible generation. (`apps/worker/src/delivery.rs:973–1024`,
`packages/client/src/lib.rs:1427–1432`,
`domain/formation/src/run.rs:873–884`,
`domain/formation/src/run/recovery.rs:101–127`,
`packages/storage/src/ledger.rs:2910–2938`.)

**Impact and inference.** Medium severity, high confidence in the
conditional reporting gap. During version skew the coordinator may see
only an unexplained pending Delivery. Repeating the same large payload
can leave it pending again. Frequency depends on the supported build
pairings and payload distribution. No mixed-version fixture was run.

**Effort and overlap.** Small for surfacing the condition, medium for
changing cross-version reporting. B7 covers a similar reporting gap when
a native route cannot be selected. Both occur before input.

### B7. Native route selection can lose the actionable cause of a deferral

**Facts.** The Worker maps several native identity mismatches to
`BindingChanged` in a recovery check. A first offer generally records
the broader no-route reason, unless selection runs out of time and
returns without reporting a deferral. The CLI suggests inspecting the
pane for the generic route reason. The archived mismatch case shows
distinct host and runtime session identities and a pane that could appear
ready. (`apps/worker/src/delivery.rs:936–971`,
`apps/cli/src/formation.rs:390–415`.)
[Native session mismatch investigation](native-session-mismatch.md)

**Impact and inference.** Medium severity, high confidence in the reason
mapping. A coordinator can see a ready pane and still be unable to tell
whether the next action is to wait, repair a route, or reseat the Member.
A deadline at selection can leave the Delivery pending with even less
evidence. Operational prevalence remains unknown.

**Effort and overlap.** Small to medium for clearer status, larger for
changing session continuity semantics. B2 also blocks before input, with
a different identity boundary. A session mismatch is a reason to withhold
input. The desired continuity behavior needs separate evidence.

### B8. Enrollment errors blur invalid input and failure after remote redemption

**Facts.** For piped input, an empty line or EOF becomes a generic
authentication failure before contacting the server. A saved credential
file that fails token validation becomes a generic Worker credential-store
failure. That failure also covers a local save failure after the server
has consumed the one-use pairing link. The client represents a lost
enrollment response as `OutcomeUnknown`, and Worker CLI guidance for it
is `azami worker --help`. The same-origin recovery command verifies a
credential already saved locally. (`apps/azami/src/worker_pairing.rs:14–21`,
`apps/azami/src/main.rs:1453–1473,1814–1827,1859–1870`,
`packages/config/src/credentials.rs:275–285,346–350`,
`packages/storage/src/workers.rs:122–150,170–174`,
`packages/client/src/lib.rs:1174–1195`,
`apps/cli/src/failure.rs:497–519`.)
[Enrollment recovery guidance](../conventions/cli.md#setup-and-remote-access)

**Impact and inference.** Medium severity, high confidence in the
classification. A user can retry a consumed link or request a new Node
while the remote result is uncertain. No token value needs to be emitted
to identify the failed stage. B1 covers the silent success and the cost
of unnecessary re-enrollment.

**Effort and overlap.** Small for messages and existing recovery guidance,
larger for recovering a remotely issued credential whose response never
reached disk. B1 and B2 share this enrollment boundary.

## Decisions for triage

| Proposal | Scope and reason |
| --- | --- |
| Do | B1 and B2 together. Address the overwrite and the managed restart path before broadening managed rollout. Check both empty and populated prior queues. |
| Do | B3 diagnostics and B4. Preserve the distinction between failure before saving a Receipt and an unknown response after saving. Surface the existing Delivery identifier in the recovery path. |
| Do | B5. Cover exhausted multi-page history while waiting for additional progress. Retain the existing fast path for genuinely unread pages. |
| Do | B7 visibility and B8. Make the withheld route and enrollment stage understandable through existing output. Use the safe existing recovery path where the outcome can be verified. |
| Defer | B6 protocol changes. Check the published-version compatibility matrix first. Revisit if a supported pairing leaves an oversized offer unexplained or the issue persists after the coordinated upgrade. |
| Defer | Automatic Receipt recovery in B3 and session continuity in B7. Revisit with a sanitized trace or isolated fixture that separates failed callback intake, provider observation, and an actual session change. |
| Reject | Blindly resend when a Receipt or RPC response is absent, treat an expired input lease as proof of non-submission, or accept a historical Node or pane identity as current authority. The domain fences input by generation and binding, and applies a separate explicit abandonment transition. (`domain/formation/src/run.rs:1046–1076,1117–1142`.) |
| Reject | Treat all missing historical Report bodies as data loss. Thirty-day expiry of Report bodies with retained metadata is documented policy. Investigate a missing body within the retention window separately. [Ledger data policy](../adr/0004-delivery-and-state.md#phase-1-ledger-data) |

## Verification limits

The authorization paths read for this audit require the current seat
binding and the appropriate Operator or coordinator for the operation
(`apps/server/src/workers.rs:375–421`,
`apps/server/src/worker_access.rs:138–179`,
`packages/application/src/authorization.rs:78–155`). The audit found no
confirmed cross-Operator authorization bypass or duplicate native input
on the same admitted Delivery. Creating a fresh Task after an ambiguous
create response uses a different command ID and can create separate work.
The existing uncertain-write diagnostic identifies the original command
and points to Team status (`apps/cli/src/formation.rs:882–900`,
`apps/cli/src/failure.rs:598–615,813–822`).

No tests, live commands against a Worker, or load trials were run for this
survey. The prior observation and measurement records cited above keep
their own verification scope.
