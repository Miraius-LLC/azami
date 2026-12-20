# Design

## Context

Claude Code 2.1.348 can accept native input in a background fork while
its source remains live. The
[submission comparison](verification.md#submission-origin-comparison)
did not distinguish interactive and native prompts through the stock
hook. Azami can instead recognize its own input through the frame and
its durable delivery evidence.

## Decisions

### Count conversation use and exclude Azami delivery

Only qualifying UserPromptSubmit with no Azami marker counts as use. A marked
prompt cannot move any seat, even if its frame is malformed, the
correlation mismatches or the Ledger is unavailable. Genuine marked
input follows the existing Receipt path and must match the durable
Bind and input admission for its original Delivery and native session,
even if its Receipt is late. Qualification must show that the actual
rendering of Tasks, Messages and move notifications preserves the
marker to the hook. The move notification cannot trigger another move.

On an independently verified foreground branch, count explicit unmarked
direct, app, Remote Control and Claude peer input. Claude can emit a
UserPromptSubmit when its own background Bash or agent finishes. Those
notifications matching the known envelope do not count, even when
they carry the current session marker and a prompt ID. Exclude whitespace
and other input starting with `<`. Plain automatic input with the same
version, hook shape and body class as a person's submission can be
indistinguishable. The deployment accepts this risk. A qualifying human
input on the intended branch can return the seat. In the meantime the
new placement can receive Deliveries, issue Member credentials, and
perform operations allowed by that Member's Role. A later move leaves
those effects in place.

### Extend the existing hook entry

The [current hook](../../../../apps/azami/src/main.rs#L137) enters the
Receipt path and exits before connecting to the Worker on unmarked
input. Extend that entry and local relay with a distinct use record
carrying the session ID, prompt ID and origin classification. In the hook,
match Claude 2.1.348's outer `<task-notification>` envelope after stripping
the recognized native wrapper, if present. Treat the notification envelope
as excluded even if its body is malformed. Never promote ambiguous
structured input to explicit use. Gate classification on the verified
Claude version and recognized hook payload shape. An unsupported version,
changed shape or unsupported structured input cannot move a seat,
including when the version cannot be established. Require the
explicit-input and completion controls to pass before qualifying a new
version or payload format.

For 2.1.348, require the observed UserPromptSubmit fields: `cwd`,
`hook_event_name`, `permission_mode`, `prompt`, `prompt_id`,
`session_id`, and `transcript_path`. The hook sends only the two IDs
with the explicit-use report type. The Worker checks the caller's
session marker, its ancestry into the live foreground process, and the
version on that process's corroborated PID registration. Keep receipt
reports on their existing path, including when a provider changes its
hook fields.

Classify the body locally and discard it. Never send or store the body,
its hash or raw tokens in the use path. The Worker verifies peer UID,
PID, process ancestry and caller session, using the same trusted
local entry boundary. The hook cannot nominate a Team or old seat.

### Verify lineage, caller and ordering

Verify the caller's session marker, PID registration, kernel socket
peer, live target and launch generation under the same enrolled Node
and OS user. Corroborate lineage against the trusted seated
conversation. Verify the connection to that binding and launch as
well as shared transcript ancestry. An unrelated process with the
same UID, a copied transcript, or an untrusted ancestry claim alone
cannot establish the relationship.
Require the existing independent foreground attachment check for each
new session. For `/clear`, require a positive provider transition tied to the
previously observed session and the new session in the same live launch.
The Claude hook installer registers `SessionEnd` for `reason: "clear"`
and `SessionStart` for `source: "clear"`. The handlers forward session
identities and the transition phase only. Herdr resolves the ending
session against its previously observed pane and live launch, consumes
that evidence once within two seconds, and verifies the starting
session as the live foreground endpoint of that same launch. A UUID change
in that process alone gives no authority to carry seats.
For a foreground fork or resume, require a verified foreground process
and evidence linking it to the seated lineage. Resolve the named source
from the destination's Claude configuration and require the canonical
path and file identity captured when observing the source. A fork also
has to inherit records from that transcript. Concurrent same-UUID resume remains
ineligible until the provider can separate the exact input endpoints.

A→B→A is intentional. Compare evidence in the order the Worker
received it in its enrolled connection generation, rather than the
person's input time or the time verification completed. Assign the
order at ingress, preserving `prompt_id` and caller generation. Capture
kernel peer identity and caller ancestry while the hook is connected,
so a reused caller PID cannot validate a held event after the hook exits. Hold
an initial hook briefly in a bounded, volatile pending set when
registration, peer or lineage is still missing. Use that same event
if full evidence arrives within the observation window. Cancel it on
Claude process replacement, Worker generation change or expiry. Otherwise wait for a
new unmarked prompt. Never replay transcript history.

Enrolling a Node authorizes its registered Worker to move eligible
seats on that Node through continuation claims. The Worker is the
trusted authority for local foreground attachment, kernel identity,
hook classification and conversation lineage. The Server checks its
recorded observations and Ledger bindings and does not independently
attest local hook origin or lineage. This delegation has no authority
over another Node and leaves ordinary Owner and Coordinator permissions
unchanged.

The Server resolves the proposed anchor against its recorded
foreground pane, launch and session in the authenticated connection
generation. A persisted branch pins both the process launch and a
digest of the open transcript's device, inode and creation timestamp.
A filesystem without creation timestamps cannot qualify an automatic
move. The process launch includes the operating system's boot identity
when process start times are relative to boot. The writer
compares both identifiers for any existing anchor or destination
before using the stored lineage. A reused pane and Claude UUID cannot
attach a fresh process to an earlier branch. A replaced transcript
requires explicit seat recovery. The Worker validates the fork
source's observed identity on the open file and reads ancestry through
that same descriptor. The destination identity is captured on the
descriptor used to read the destination's ancestry.

The shared ledger writer compares and records the highest verified
use order for the conversation lineage within its current Worker
generation. Record it even for use of the current branch with no
placement change. An older or replayed event cannot move seats after
a newer use commits. Reject retired generations under the writer and
use only fresh evidence after reconnect or restart. The Worker carries
the original prompt deadline into Observe and Commit. A claim that
waits past that deadline for the writer or final observation fence
rolls back. The cross-Node timestamp check uses synchronized clocks
and rejects evidence outside the server's freshness window. Lookup
remains read-only after the deadline.

### Detached Claude sessions

Detached runtimes reached through Claude background mode, attach or
bg-spare are outside the first release. Leave their seats, Member
authority and Delivery destinations unchanged and direct operators to
the existing recovery workflow. Sites that need foreground-only
operation can set `disableAgentView` in Claude Code. That setting
does not establish or substitute for foreground attachment evidence.
Revisit detached providers once they can independently verify the
terminal-to-runtime relationship. The background fixture remains
research evidence for input classification and hook timing.

### Fence the transition with the shared writer

Use a capability-negotiated recovery claim scoped to verified use.
Only this path may satisfy
[`check_rebind`](../../../../apps/server/src/workers/registry.rs#L836)
with newer verified use while A is still observable. Retain the
ordinary rebind loss and authorization checks. Under the shared
writer, expand the verified source binding A to every active
placement across Teams on that Node for the initial move. For each
subsequent move, include only current source placements carried by
that same lineage from its original binding. A skipped placement
stays at its original binding and pre-existing seats at a destination
never join the lineage. Compare the full source and
replacement bindings, placement Events, Worker generation, observation
revisions and use order in that transaction. Move all eligible
Members and Roles to B. If B already seats a different Member in a
Team, leave that Team's placement intact without blocking other Teams,
and notify its coordinator. B's unrelated seats do not join A's lineage.

Apply the existing rebind write within one writer transaction for all
affected Teams. Record the per-Team outcomes against the same use event
so reconciliation cannot expand the original scope or move a newly
added seat. Commit replacement placements and retire their old CLI
access, offers and reservations. The legacy Member bearer keeps its
issuance placement Event through authentication and into the Ledger
writer. A return to the same pane and session creates a new placement
Event, so earlier credentials and input permits remain retired. Keep
the guard until the Ledger decides even
if the request drops. Reject an observed B change before the final
check. An unseen change cannot authorize the newer session in place
of B. Reconcile an unknown result by original Command ID and intent
without performing another write.

### Preserve existing Delivery outcomes

The [shared rebind writer](../../../../packages/storage/src/ledger/rebind.rs#L211)
moves only a Task with definitive non-submission for the exact
admission and safe ancestors. Accepted, unknown and started attempts
stay with the original Delivery, as do their genuine late Receipts.
Use the existing Owner notice routine for the scoped claim, without
widening ordinary Coordinator authority. Move only the pending
current notice with retained body, unelapsed deadline and no
admission. Keep its capacity slot, deadline and retry state. A new
Placement on a previously used branch does not reopen its retired
attempts.

Register a coordinator notice per affected Team for its committed move
or conflict, with no prompt text. Resolve it against the current coordinator placement, so
if the coordinator is moving it reaches the new branch. Its own
framed input and authenticated Receipt follow the ordinary Delivery
path and are subject to the same exclusion from use.

### Apply Picker before Continuation on existing Ledgers

Batch 36 can apply batch 37's rebind references at startup. Picker's
notice migration requires an explicit upgrade for an existing Ledger.
A Ledger at the Picker prefix can apply Continuation at startup.
The development candidate that applied Continuation while skipping
Picker, or applied the earlier Continuation SQL with a different
checksum, is outside that upgrade history.
