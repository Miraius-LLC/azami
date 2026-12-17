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

Use UserPromptSubmit from a verified branch. Normalize only the fields
needed to identify the prompt and validate its final Delivery frame.
An input is Azami delivery when its Delivery ID and correlation digest
match the durable Bind and input admission for the exact native session.
Reuse the existing Receipt correlation, including an older matching
attempt when its hook or Receipt arrives late. A matching admission
suffices before the Receipt commits. Passage through the hook alone
does not prove admission. Check the durable record before classifying
a framed prompt; when that record cannot be read, wait for a definitive
classification rather than treating a failed read as a mismatch.

Everything else counts as use, including direct input, Remote Control,
`claude attach`, app input and a non-Azami peer message from another
Claude session. A fake or mismatched frame counts as use after the
correlation lookup returns a definitive mismatch. This classification
measures conversation use and does not claim to identify a human.
Azami-delivered Tasks, Messages and the coordinator notification cannot
move the seat. Retain event identity and correlation as needed, without
recording prompt text or raw tokens in seat history or diagnostics.

### Verify lineage, caller and ordering

Verify the caller's marker, PID registration, kernel socket peer,
live target and launch generation under the same enrolled Node and OS
user. Corroborate lineage against the original seated conversation.
The background process may use `bg-pty-host` or a claimed spare
without descending from A's launcher. The evidence stays within the
same-user trust boundary. Concurrent same-UUID resume remains
ineligible until the provider can separate the exact input endpoints.

The current branch is the latest verified one with a qualifying prompt.
A→B→A→B is intentional. Each actual move creates a new placement
Event; an event in the current branch updates the order without
creating a move. Use a common monotonically ordered hook-ingress
stream on the enrolled Node. Include the session generation and hook
`prompt_id` in duplicate detection. Use ingress order before any
asynchronous correlation lookup, so delayed processing cannot
overwrite a newer winning event. This is the order of verified
submission evidence at the Worker, independent of transcript
timestamps or time spent classifying it. Do not replay stale or
unorderable evidence after a reconnect or restart. A fresh qualifying
prompt can move the seat after the Worker re-establishes the current
placement and full observation.

### What this means for the reported background fork

A non-Azami app prompt in the verified B is sufficient, regardless
of whether the stock hook can identify its interactive source. The
[background comparison](verification.md#background-use-comparison)
exercised this behavior using unframed native input as an app surrogate.
The fixture verified the input and a model seat transition, not a
product transfer or the historical prompt. The first future verified
qualifying prompt in that B could recover the seat without a separate
command or an Operator. Do not replay older transcript records as
current use evidence.

### Fence the transition with the shared writer

Use a capability-negotiated recovery claim scoped to verified use.
Only this path may satisfy
[`check_rebind`](../../../apps/server/src/workers/registry.rs#L836)
with newer verified use while A is still observable. Retain the
ordinary rebind loss and authorization checks. Under the shared
writer, verify the source placement, latest use and exact replacement
revision. Commit the new placement and retire CLI access, old offers
and reservations for A. Keep the guard until the Ledger decides even
if the request drops. Reject an observed B change before the final
check. An unseen change cannot authorize the newer session in place
of B. Reconcile an unknown result by original Command ID and intent
without performing another write.

### Preserve existing Delivery outcomes

The [shared rebind writer](../../../packages/storage/src/ledger/rebind.rs#L211)
moves only a Task with definitive non-submission for the exact
admission and safe ancestors. Accepted, unknown and started attempts
stay with the original Delivery, as do their genuine late Receipts.
Use the existing Owner notice routine for the scoped claim, without
widening ordinary Coordinator authority. Move only the pending
current notice with retained body, unelapsed deadline and no
admission. Keep its capacity slot, deadline and retry state. A new
Placement on a previously used branch does not reopen its retired
attempts.

Register one coordinator notification per committed move, with no
prompt text. Resolve it against the current coordinator placement, so
if the coordinator is moving it reaches the new branch. Its own
framed input and authenticated Receipt follow the ordinary Delivery
path and are subject to the same exclusion from use.
