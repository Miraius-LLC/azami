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
routes all read the same verified binding. Integrate at the existing host composition. Start the managed Worker's
local registration and initial observation with no Herdr setting, socket
or initial snapshot. When managed context is present the CLI resolves it
before requiring any Herdr setting or environment variable. Existing targets
continue to use Herdr when configured. An explicitly managed context that fails proof
returns a managed diagnostic. It never triggers a fallback.

### 3. Require provider-owned admission against the current attachment

Use the synchronous `SessionStart` startup event only to prove that the
chosen UUID belongs to the owned launch. Claude's hook contract allows
clear and resume to proceed after a SessionStart failure. Its reporting
order does not order native input or an Azami Ledger write.
[Claude Code hook exit contract](https://code.claude.com/docs/en/hooks#exit-code-2-behavior-per-event)

The required boundary is the same in both paths: a provider-owned
admission for the exact current attachment generation, serialized with
clear and resume inside the runtime. It binds parent, live launch, native
session, and a non-reusable attachment generation. A UUID returning after
a switch never restores the previous generation. The provider can refuse
if it is switching, unavailable, or unable to enforce the order.
Bind the launch's opaque binding to its attachment generation and never
publish that binding again once the attachment is retired.

- **Native input.** Obtain the conditional provider admission at final
  enqueue, after the existing Ledger input admission. If clear or resume
  already won, the runtime refuses before input enters either the old or
  the new session.
  Use the existing definitive non-submission evidence only for proven
  refusal before sending. Any partial or unknown result keeps the old
  attempt and uses existing Receipt reconciliation.
- **Member Execute.** Prepare may mint a proof for that generation, but
  Execute must obtain a current admission again and compare its launch,
  binding and placement under the Ledger writer fence. Hold the provider
  admission through the commit or rollback boundary, or use the runtime's
  equivalent atomic conditional commit. A later session change cannot
  overtake an accepted commit. A session change that won first leaves zero
  Ledger writes for the old proof. If the connection is lost before
  COMMIT is sent, prevent issuance and confirm rollback before claiming
  non-commit. If COMMIT may have been sent, report an unknown outcome
  until authoritative evidence settles it. Allow the switch to proceed
  only when commit or rollback is confirmed, or when the old generation
  is proved incapable of committing in the future. A disconnection or
  deadline alone cannot establish either outcome or release admission.
  Do not hold an admission across Prepare and Execute or wait indefinitely
  on normal user operation. If both properties cannot be met, leave the
  managed path disabled.

These are required runtime semantics, not a claim that stock Claude Code
already exposes the necessary primitives. The prototype must first prove a
supported API supplies this boundary in the real TUI. A separate read of
the current UUID, a socket peer PID and a later hook notification cannot
substitute for it. If a build cannot meet both admissions while preserving
normal manual operation, leave managed seating, Member authority and
Delivery disabled for that build. The parent and PTY experiments can
proceed independently. The user keeps ordinary clear and resume.
The [disposable Claude Code 2.1.348 probe](../../../docs/research/claude-managed-admission-probe.md)
did not establish this admission, so managed authority remains disabled.

Observe child exit or parent loss and withdraw authority on loss of
continuity. Revalidate the same live parent and launch when reconnecting.
Never revive a retired attachment from a delayed hook, stale proof or
return to the previous UUID.

### 4. Store one restart reservation in the Server

`azami member restart MEMBER --fresh` selects the Team from a verified
coordinator seat. Use `--team` only to disambiguate. Its help says it opens
a new conversation after the person has exited Claude. The target is a
different current Member with no open Tasks or unsettled Delivery input.
The command does not repair an externally replaced session or recover
seats after machine reboot. A successful restart places a new Member in
the same Role through existing Transfer with an empty Task handover.

Allocate the Command ID before the first network request and expose it
even when a reply is lost. Persist one Server reservation with that ID,
pinning Team, coordinator placement, target placement, Worker, parent,
exited launch and successor UUID. The reservation, claim, invalidation,
and seating commit use the same writer fence as Task and Delivery
admission. No write or late RPC can recreate a retired reservation.
Enforce uniqueness for the old placement Event, parent and exited launch
under this same fence, in addition to Command ID identity. A competing
request with a different ID must lose before persisting an independent
reservation or hold. One exited launch can authorize at most one spawn.
The parent consumes at most one live authorization for its exact exited
child. A delayed start message must claim the reservation before spawning.

| Server phase | Transition and admission rules |
| --- | --- |
| Reserved | While prerequisites are current, hold new Task and Delivery input for the old placement. A claim rechecks the original coordinator, active Team, Worker enrollment, unchanged target placement and live parent with observed child exit. A competing write that commits before reservation is evaluated as existing work or input. |
| Closed before claim | Coordinator replacement, target placement edit, Team end, Node revocation, parent loss or expiration closes the unclaimed reservation and releases its hold in the writer transaction. A later claim is refused. Only current, normally eligible placements can receive new work. |
| Claimed | Exactly one claim commits before spawn. Keep the hold while the placement is current and the operation is unresolved. The same ID can observe the outcome but cannot grant another spawn. A worker or Server disconnect alone is no proof the child did not start. |
| Closed after claim | Recheck authority and placement at seating. Coordinator replacement cancels authority to transfer, and retains the hold on an otherwise current old placement until definitive no-start, a validated unseated disposition, or its explicit retirement. A target placement edit, Team end or Node revocation closes the pending transfer and retires its hold without re-enabling old input. Parent loss closes permission to transfer and holds any still-current old placement pending inspection or deliberate retirement. Preserve uncertain start evidence in every case. A child known to have started without current authority is shown as unseated and returned to the person. |
| Seated | Compare current coordinator and Worker authority, expected old placement, live startup proof and Task and Delivery predicates before committing the one existing Role transfer. Record result and close the reservation in the same transaction. New Delivery requires the replacement's verified native route. |

If closure wins before claim, send no start. If claim wins, a child may
exist after authority changes; it cannot be seated through that claim.
Do not kill it or start again. If a claimed no-start is definitively
confirmed, close it and remove the hold. The current coordinator can
inspect the pending or terminal outcome for their Team, including after
replacing the original coordinator. An original coordinator who has lost
that authority and a coordinator of a different Team cannot inspect it.
Use `azami member restart MEMBER --command-id ID --team TEAM` for read-only inspection. The parser rejects combining it with
`--fresh` and the explicit inspection cannot dispatch an effect. For a
blocking uncertain outcome, the current coordinator can use existing
seating controls to retire the old placement, after the usual Task and
input checks. That retires the hold without classifying the old start or
Delivery as never sent. There is no new supervisor service or queue.

### 5. Report the last verified phase

Return the exact target, the Command ID sent even when reservation is
unconfirmed, and the last verified phase in text and JSON. Direct an
unconfirmed reservation to read-only inspection of that exact ID.
Use the existing failure classification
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
launcher entry in Herdr. Use the existing Role transfer record and transaction guarantees.
Persist the restart reservation with an explicit migration policy and
preserve the meaning of historical Events and Delivery evidence. When removing a trial build,
finish or inspect pending outcomes first. A previous build cannot infer
authority for a managed launch from its Herdr pane metadata.
