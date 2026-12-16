# Design

## Context

The CLI currently reads `HERDR_PANE_ID` for local Member context, and the
bundled Worker activates the Herdr provider
(`apps/azami/src/main.rs:1905–1918,2322–2338` at `cab8bced`). The Worker
host contract already supplies target observations and native identities
and sockets (`packages/plugin/src/worker.rs:49–93`). Seat bindings
already carry Node, opaque target and session IDs
(`domain/formation/src/run/seating.rs:30–60`).

Research at `3356ea34:docs/research/agent-exit-clear.md` verified actual
child exit, fresh startup and Claude's pre-turn startup hook. It did not
establish a safe stop for a live interactive child, automatic registration
in a Herdr plugin split, or end-to-end seating. The need reviews at
`c7ead6b6` and `137f6b2f` converge on an opt-in Azami parent and a
terminal adapter boundary.

## Goals / Non-Goals

**Goals:** Keep direct interactive input and the same terminal across a
local exit and an explicit fresh restart. Use one current launch
identity for seating, seated CLI calls and native Delivery.

**Non-Goals:** Exit by remote signal, process adoption, a terminal proxy,
automatic Task handover, transcript deletion, native clear of a live
process, resume, Codex, and compact.

## Decisions

### 1. Run the same parent in every host

Use `azami agent run claude` as the opt-in local launcher. It owns one
child at a time, waits on that child, and provides its controlling TTY and
foreground job control. It preserves the user's cwd and normal Claude
configuration. The child takes the foreground while running; the parent
restores the terminal and reports that it is waiting after exit. The
parent emits state and never reads the composer's contents. Startup uses
a fixed Claude invocation with the selected UUID and a launch-scoped
reporting hook supplied at invocation. Leave the person's existing hook
files and settings intact. No new background service or terminal library
is part of the design.

Herdr's manifest opens the parent as the command of an ordinary split or
tab. It can show the left-open terminal or the current state. Herdr IDs,
labels, and process observations are presentation details for this path.
`agent start` writes shell input, `pane close` destroys the terminal, and
`release-agent` releases lifecycle metadata. The managed path does not
need those operations. A `report-agent-session` display update cannot
make a launch eligible.

### 2. Verify a launch in one place

The parent registers on a private local control channel with the enrolled
Worker. It publishes an opaque target ID for that parent's lifetime and
an opaque binding unique to each child launch. Use the existing target
and session fields for the two values. Never derive either from a TTY
path, Herdr ID, native UUID alone or reusable PID. The observation
projection can display a label but selectors resolve to the observed
target. Advertise a ready first launch through existing seating choices,
and suppress a successor awaiting its restart transfer from ordinary
seat selection until the operation is settled.

The Worker verifies local peer ownership and live process identity. Use
the owned child and a one-use, launch-scoped private exchange to check the
synchronous Claude `SessionStart` report: the provider must be Claude,
the source must be `startup`, the session must equal the chosen UUID,
and the report must come from that child launch. Match OS process
generation as well as PID. Bind the native socket to the same launch and
verify its peer; a socket path or UUID alone proves neither. Discard stale
reports. The existing local trust boundary is the enrolled user's machine,
so proof must distinguish unrelated local processes and copied selectors;
it makes no claim against a compromised OS account.

The CLI can use a local managed context hint from the child environment to
ask the Worker to resolve its own launch. Verify the actual caller as a
process in that live child context before using the existing seat lookup.
The hint is not a credential. Worker observations, Member entry and native
routes all read the same verified binding. Integrate at the existing host
composition: managed targets use the parent source, and existing targets
can continue using Herdr. An explicitly managed context that fails proof
returns a managed diagnostic. It never triggers a fallback.

### 3. Keep startup proof and current admission distinct

Observe child exit and connection loss immediately. Publish removal of the
verified binding on loss of proof or continuity. A Worker reconnect can
reuse a live binding only after verifying uninterrupted parent and launch
continuity. If continuity is unknown, require a new placement from a
verified launch. An old ID cannot restore it after a clear, resume, or an
observed session change even if Claude returns to the same ID.

A valid startup report does not prove the current in-process session at
the moment of native input. Reuse the existing native socket, before-write
checks and input admission. Require a session-aware admission at the local
provider boundary. The initial adapter should verify that its pinned
Claude build enforces the expected session on the socket or that its
synchronous session-transition hook withdraws old admission before
Claude can accept input for the changed session. In the hook case, the
transition must exclude old input through submission and cannot proceed
on a missing or timed-out fence. Test both orderings around manual
`/clear` and `/resume`, including an old ID returning, and race a Member
command in the same gap. A socket peer match and a post-hoc Receipt
cannot replace that check. If the installed provider cannot enforce it,
the managed path stays ineligible for that input or Member authority.
The first end-to-end release requires a provider build that passes both
checks. The existing native routes for other targets remain independent.

### 4. Use one authorized restart and the existing Role transfer

`azami member restart MEMBER --fresh [--team TEAM]` is the sole
coordinator lifecycle command for this slice. Use the current verified
coordinator seat to select the Team. Require a different Member by ID and
the explicit `--fresh` opt-in. No Operator form. The new conversation gets
a successor Member ID in the same Role through the existing `Transfer`
operation with zero Tasks; `member move` currently changes the Role of
the same Member and requires its original binding. Preserve the historical
Member and its records.

On admission, record a Command ID and pin Team, coordinator placement,
target Member and placement, target Node, parent ID, exited launch and
the intended successor UUID. Validate the existing seating preconditions
and reserve the original placement in the same writer transaction, against
another restart and new Task or Delivery admission to that placement.
Permit existing reports, Receipts and read-only checks during that gap.
The target Worker receives one typed, authorized request on the existing
authenticated Worker connection. The parent compares the exact old launch,
its own child-exit observation, and the request ID before claiming the right
to start once. The request carries intent, never arbitrary argv or text.

After startup the Worker reports current proof and native route readiness
separately. At the seating write use the current coordinator authority,
Worker enrollment, old placement and existing work and input predicates.
Commit a transfer only against the selected old placement and a still
verified replacement. Current observations never select a different parent
or session on retry. During the gap, attempts and late Receipts stay bound
to the old input admission. A permitted late Receipt can settle that
attempt; it cannot grant the new Member work. No fresh native input goes
to the successor until the transfer and route verification both succeeded.

Use the existing Command ID result for the completed transfer. To inspect
an uncertain result, `azami member restart MEMBER --command-id ID --team TEAM`
is lookup only, with no `--fresh` and no dispatch side effect. Inspect with
the original actor and Team and recheck current authority before returning
any result. The only additional outcome state is the pending restart pinned to the placement,
with one start claim in the parent for the duration of its lifetime.
Keep enough reservation and outcome evidence to reconcile Server or
Worker reconnects. No durable queue or generic jobs API is needed. Treat
an absent parent or uncertain start as no permission to send a new
start. A different ID cannot start again from a consumed exit. Never
infer non-submission from process exit, expiry, or an RPC timeout. If
the old operation cannot complete, the coordinator can use existing
seating controls to retire that placement and explicitly seat a
different verified target subject to the ordinary work and input rules.
Keep the old reservation from authorizing a delayed start or transfer.

### 5. Report the last verified phase

Return the exact target, the operation ID once reserved, and the last
verified phase in text and JSON. Use the existing failure classification
and the concrete next action. Keep startup secrets, argv and draft
contents out of CLI output and logs.

| Situation | Diagnosis and next action |
| --- | --- |
| Child remains alive | “Claude Code is still running in this Member's terminal. Save or finish your work and exit Claude Code, then request fresh restart again.” |
| Parent or launch proof unavailable | “Azami cannot verify this managed terminal. Inspect the terminal and check `azami worker status` before changing its seat.” |
| Work or input unresolved | “The previous seat still has work or unresolved input. Inspect the Team and resolve that work or Delivery before restarting.” |
| Replacement started, seat unchanged | “Claude Code started, but Azami could not verify the replacement seat. Check `azami team show` for the selected Team and inspect the terminal.” |
| Outcome unknown | Report the same Command ID and provide an authorized observation-only check of it. A retry cannot send another launch or Delivery. |
| Transfer committed | Return Team, old and new Member IDs and Role, and whether native Delivery is ready. |

## Risks / Trade-offs

- A parent has to hand the foreground to its child and reclaim it correctly.
  Verify exit status, Ctrl-C, resize, terminal restoration and cleanup against
  a real host. Publish support only for hosts tested.
- Claude lifecycle hooks and its messaging socket have different contracts.
  Treat the admission and clear/resume test as an implementation gate, not
  as an assumption borrowed from the startup fixture.
- A child may remain visible after authorization or the parent disappears.
  Leave this terminal under local human control. Keep pending or uncertain
  outcome evidence and never adopt the surviving process.

## Migration Plan

The launcher is opt-in. Existing seats and Worker's Herdr integration keep
their path. Roll out the Server and Worker support before enabling the
launcher entry in Herdr. Use the existing Role transfer record and
transaction guarantees. If persisting a pending restart requires a storage
change, give it an explicit migration policy; do not overload a Delivery
or change a historical Event's meaning. When removing a trial build,
finish or inspect pending outcomes first. A previous build cannot infer
authority for a managed launch from its Herdr pane metadata.
