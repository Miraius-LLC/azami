# Design

## Context

The [isolated Claude trials](../../../docs/research/claude-seat-lineage.md)
showed that both A and its background fork B could receive native input.
In the [submission comparison](verification.md), stock Claude Code
2.1.348 emitted the same UserPromptSubmit fields for interactive attach
input and unframed native input. Only their opaque prompt IDs differed.

## Decisions

### Follow the latest verified human submission

A verified human UserPromptSubmit in branch B may move the seat from A
to B. If the person later submits in A, the seat returns to A with a
new placement Event. The same rule applies to sibling branches with a
verified common ancestor in the original seated lineage. A person does
not issue a separate rebind or ask an Operator. A provider nomination
is not required.

The hook establishes that a concrete prompt was submitted. Require
positive ingress evidence that the submission came from the person's
interactive composer or attach client. Bind it to the exact prompt ID
and verified process generation and session. No Task, Message, agent
turn or programmatic submission qualifies, even without an Azami
Delivery frame. Startup, copied history, foreground status, unframed
text, and last activity time do not establish human input. The first
path stays disabled until a provider supplies the positive evidence
and the isolated real Worker trial proves it. A provider may expose
this provenance directly or a managed interactive entrance may
produce it if it can tie the human submit to the exact accepted prompt.
An unfiltered hook is insufficient.

### Verify lineage, caller and ordering

Verify B's caller marker, PID registration, kernel socket peer, launch
generation and live target under the same enrolled Node and OS user.
Corroborate that B's transcript descends from the seated lineage.
The background process may sit under `bg-pty-host` or a claimed spare.
It need not descend from A's launcher. If multiple live processes reuse
one UUID, withhold the move unless their exact input endpoints can be
distinguished. For the initial qualification, concurrent same-UUID
resume stays ineligible. This evidence is within the same-user trust
boundary and does not identify which person used the account.

Order verified submissions across the lineage with a common monotonic
provider order at acceptance, scoped to the Node and source epoch.
Never order by hook arrival, transcript timestamp or message delivery.
Store the winning order under the placement writer, including a newer
human submit on the current branch that needs no move. An older or
replayed event cannot win after it. If order or provenance cannot be
established across a Worker restart or reconnection, leave the seat at
the committed placement until fresh, comparable evidence is available.
Race two branches and delayed hooks in the acceptance tests.

### What this means for the reported background fork

The reported human use of B while A was idle is exactly the behavior
to follow. If the provider positively identifies the human prompt in B
and verifies B's lineage and native endpoint, the next human turn
would move the seat without extra steps. The stock recorded incident
does not provide that provenance, so this design cannot claim a
retroactive repair. The smallest missing piece is provenance at
interactive submit, correlated to the hook for both the local and
background attach cases. A provider without this evidence keeps the
existing authorized recovery path.

### Fence the transition with the shared writer

Use a capability-negotiated, scoped claim through shared Prepare/Execute.
Only this path may satisfy
[`check_rebind`](../../../apps/server/src/workers/registry.rs#L836)
with a newer verified human submission while A remains observable.
Keep the existing authorization and loss checks on ordinary rebind.
Under the same writer, verify the source placement, exact target and
observation revision, lineage, and the latest ordered submission.
Commit the new placement and fence the old placement's CLI access,
offers and reservations. Retain the commit guard until the Ledger
decides even if the request drops. If B changes before the final
observed check, refuse; an unseen switch cannot grant authority or
input to the unverified session. Reconcile using the original Command
ID and exact committed intent, with no second write.

### Keep existing delivery outcomes and notify the coordinator

The [shared rebind writer](../../../packages/storage/src/ledger/rebind.rs#L211)
moves only a Task with definitive non-submission for the exact
admission and safe ancestors. Admitted, unknown and started attempts
stay in place with their genuine late Receipts. Old admissions that
win before commit remain authoritative for their Deliveries. Use
the same Owner notice routine for the scoped claim, without widening
ordinary Coordinator authority. Move only the pending current notice
with retained body, unelapsed deadline and no admission, once in the
same transaction. Keep the same slot, deadline and retry state.
The current branch receives eligible native input and notices through
ordinary admission and current binding checks. Returning to A never
revives a retired placement or attempt.

Register one coordinator notification per committed move, correlated
to its placement Event and scoped to that Team. It identifies the
Member and new placement without copying prompt text. Resolve the
notification against the committed current coordinator seat, including
the new branch when the moving Member is the coordinator. Replays do
not create extra notices. Apply ordinary notice admission and Receipt
rules. The notice's own turn and other Azami deliveries cannot move a
seat.

## Qualification boundary

The existing background trial shows native reachability. Implement
automatic movement only after qualifying trusted human provenance and
order, with the actual Worker, native hook and both Ledger backends.
Until then the current behavior stays available.
