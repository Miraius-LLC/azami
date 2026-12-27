# Design

## User workflow

1. Open `azami agent create codex` in a dedicated Herdr pane. Wait for the
   owned conversation to become ready. It already has a thread ID.
2. From a separate coordinator seat, select the ready pane in Picker and
   assign its Member Role. The coordinator creates a Task normally.
3. When the pane is idle, the Task Delivery starts a turn on that thread.
   The pane shows the turn and any normal provider approval requests. No
   initial prompt or per-Task nudge is needed.
4. Codex reads its assigned Task and writes a Result through the existing
   owned tools. The coordinator reads and closes it as usual. A
   turn-start Receipt establishes acceptance of the Delivery. The Result
   establishes the work outcome.

## Existing boundaries

[Owned Member sessions](../2026-12-27-own-member-sessions/design.md#release-choice-and-mixed-nodes)
defines the seat and the release choice. The
[fresh-seat trial](../../../../docs/research/codex-fresh-seat.md) proved a
different first-turn route through a private App Server queue and a
separate TUI. Here the owner already holds the one stdio connection and
the exact thread ID. It uses the same `turn/start` method as its local
prompt path. A blank launch remains eligible without a rollout file,
prompt hook or previous turn. Keep the lifecycle in
[ADR 0004](../../../../docs/adr/0004-delivery-and-state.md) and the ownership
boundary in [ADR 0017](../../../../docs/adr/0017-own-member-sessions.md).
[Codex App Server protocol](https://learn.chatgpt.com/docs/app-server).

## Decisions

### Use one input boundary

Route only the existing Task Delivery through this first version. Use
the admitted Task reference and the existing owned Task list and Result
tools. Render a bounded prompt asking Codex to read that assigned Task
and report its Result. Leave task text under the existing authorization
and avoid giving the provider a bearer, a launch reference, arbitrary
command execution or a selection outside its pinned seat. An automatic
turn keeps the launch's ordinary provider permissions and approval policy.

Use the existing verified owner lifetime channel with a typed exchange
for readiness, one admitted attempt, and its outcome. The Worker
continues to own the outbound Server connection and the owner remains
the only writer to provider stdin. The MCP adapter continues to serve
only the two Member tools. An owner without the qualified exchange
continues to work manually.

The owner uses the selected console mode below to determine whether local
input is busy. A draft, paste, pending human prompt, starting or running
turn, or outstanding approval or question blocks automatic input. Preserve
the interaction and defer through existing CheckRecovery and readiness
rules. Keep one request in flight. There is no separate prompt queue.

### Console input mode

Use an explicit typing mode in the installed client. A single key enters
typing mode. Show the active mode and how to enter or leave it. Pause
automatic Delivery before handing the terminal to the OS line editor.
Preserve the draft during editing, paste, and provider output. Submitting
the line hands the human prompt to the owner before automatic work can
resume. Explicit cancellation discards the line and returns to automatic
mode. Leave the current guidance visible when a key has no action. Treat
forward Delete as an exit only while the console has no active editor or
pending prompt. Some terminal input paths send forward Delete for Control-D.
Account for keys already received during the handoff so they are neither
lost nor hidden in an untracked draft.

Order terminal mode changes and automatic input in the existing owner
loop. Handle a ready mode-entry event before the first provider write,
and block that write throughout typing mode and the handoff. If a frame
has already started, finish only that frame within its permit or close
the stream on loss or expiry. Keep a single reader for terminal input
during the handoff. The current complete-line reader cannot observe the
mode-entry key or an in-progress draft. The installed client needs an
explicit terminal event and coordinated transfer to OS line editing.

Keep the dedicated automatic pane fixture without human prompt entry for
the first Delivery slice. Implement and qualify typing mode separately
before installed acceptance. Revisit a built-in editor if entering
typing mode adds friction in routine use.

### Carry the existing permit to the write

Require two positive signals: the current Worker generation negotiated
owned Delivery, and the exact typed launch observation and revision prove
that the live owner negotiated the local Delivery exchange. The second
signal is local evidence from the verified channel, not a runtime label
or a Node-wide default. Use one predicate for reservation and
CheckRecovery. At Begin, recheck it and the exact open Task, placement,
launch, pane and generation inside the existing writer fence. Missing
support leaves that pane manual without retaining capacity. No new
readiness push channel or durable readiness flag is needed.

Reuse reservation, Bind and Begin with the original Delivery ID and one
input admission. When cancellation, reassignment or withdrawal is ordered
before Begin, refuse the old attempt. Begin ordered first grants the
original bounded permit. A remote change or disconnect that the owner has
not observed cannot retroactively withdraw it. A locally observed loss
before the first write prevents submission. Keep the provider thread ID
inside the owner and use the opaque owned session identity on the wire.
Use additive route, evidence and capability fields on existing RPCs.

Pass the original permit identity and conservative absolute expiry on the
host's suspend-aware clock over the verified channel. While waiting for
the first write to become possible, keep the owner loop available for
keys, paste, approvals, provider events and disconnects. Process actionable
events already ready at that boundary before the first write attempt.
Recheck idle state, live ownership, the original generation and absolute
expiry after waking or gaining write readiness. A blocking write-all or a
buffer that continues after expiry cannot serve as the admission boundary.

Consume each admission once in the owner, immediately before the first
write attempt. Duplicate permit frames or lost acknowledgements neither
reopen it nor start a new frame. A definitive non-submission closes that
admission without trying to write and prevents any late copy from using
it. Keep the closed/consumed decision for as long as the admission can
be presented on that launch; the original expiry and lifetime bound the
state. Once a write has been attempted, only finish that one frame while
the permitted stream remains live within its deadline. Close the provider
stream on expiry or loss after possible bytes, and record the outcome
as unknown. Never start a second frame to recover it. A missing owner
reply, expired lease or lost Begin response alone provides no evidence
of non-submission. The permit deadline governs submission of the frame.

### Confirm the turn and reconcile loss

Bind the matching `turn/start` response and `turn/started` notification to
the same request, provider turn ID and owned thread. Keep the request ID
and the notification candidate independently of interactive turn state
through display, completion or interruption until the correlation
deadline. Once the full frame has been written within the permit, keep
the stream and normal human controls available through the separate
correlation deadline, even if the permit expires first. Expiry cannot
authorize another write. If proof is still incomplete at the correlation
deadline, retain the unknown outcome without replay. Accept either frame
order. Contradictory IDs, stale and foreign
frames, and missing evidence cannot produce a turn-start Receipt. The
sole outstanding start is scoped to the one owned connection.

Display and route matching provider requests through the ordinary
interactive turn controls while evidence is pending. A same-thread
approval that arrives before its turn identity can be verified waits in
the existing bounded interaction path. Release it to the normal human
approval UI when its thread and turn are confirmed. Preserve explicit
denial and interruption, and close on lifetime loss. Receipt correlation
cannot swallow a valid approval or convert it into automatic consent.

Relay the evidence over the verified owner exchange. Persist it in the
existing Receipt spool before acknowledging it to the owner. The spool
keeps the original Delivery, Bind, admission ID and generation,
placement, route, evidence, and Receipt Command ID. Authenticate the
upload on the current Worker generation. The current transport only
carries evidence for the old admission. Match it against the stored
owned Bind/admission and its original placement; never revive a seat.
Separate the typed owned-provider provenance from agent-hook provenance.
Each route rejects the other's evidence. Verify Event payload versioning
and reader compatibility when the stored representation changes.

After spool persistence, replay the original Receipt across a Worker
replacement or lost upload acknowledgement, recording it once. Loss
before persistence without surviving proof leaves the outcome unknown.
A lost offer before admission follows the existing replacement fence.
Only a positively closed, non-submitted admission qualifies for an
existing successor when the Task and destination still qualify. Missing
responses, ambiguous provider errors, partial writes and lost launches
after possible input remain unknown. A late valid Receipt reconciles
only its original admission on its original Ledger.

### Keep native and owned binding evidence distinct

Formation models the evidence of a recorded Delivery Bind as
`NativeHook { session_id, token_digest, native_session_id }` or
`Owned { session_id, revision_digest }`. A legacy native Bind can lack a
native session ID and replay as native evidence. It cannot authorize a new
hook Receipt or Begin without the native proof required for that operation.
Formation matches Begin and Receipt evidence against the recorded type,
the original destination, and the admission. It treats the session ID as
opaque. Provider names and external ID syntax stay outside Formation.

The shared protocol adapter owns the construction and interpretation of
external owned session IDs. It distinguishes a native session, a known
owned identity, and an invalid reserved owned identity. Unknown providers
and malformed reserved IDs stay ineligible. A valid owned ID only selects
a candidate, and the current typed launch must still match it. The client
re-exports that contract for the Worker and CLI. The terminal plugin
supplies process and pane facts. Server checks use the current Worker
generation, Member binding, placement event and observation revision.

Before a Bind exists, the Server derives the route from the verified
observation and the existing offer. It passes a typed route into the
existing writer for pre-admission deferral, Worker Receipts and rebind
eligibility. The writer rechecks the original destination before using
that decision. Formation uses a provider-neutral owned route. Wire
and Ledger codecs retain the existing `owned_codex` representation.

Keep the wire fields and stored Event payloads unchanged. The Ledger
codec maps Bind versions 1 and 2 to native evidence, and maps version 3 to
owned evidence. Version 3 reads and writes the existing revision digest
in the same stored field. The old field name exists only in the codec.
New and replayed transitions use the typed evidence in both directions.
A source mismatch, missing required evidence, or mismatched original
admission remains invalid. Stage 3.1 interprets stored stock identifiers
at its compatibility boundary and passes the classification into the
writer for the same placement and eligibility checks. Its rejection
before rebind and its late Receipt after rebind are separate cases. An old
stock Receipt can reconcile only its recorded native Bind and admission.
Storage does not depend on the protocol adapter. The Event Registry keeps
all advertised versions.

Verification covers replay of native Bind v1 with rejection of a new
Begin, native Bind v2, owned Bind v3, and legacy Workers that continue to
receive native offers only. Product code interprets the reserved owned
prefix at the shared external ID boundary.

### Share behavior and qualify platform prerequisites

Linux and macOS can use the existing suspend-aware clock and Unix owner
transport. Windows uses the verified same-logon named pipe and the
existing Job Object lifetime. The Windows Worker currently lacks a
suspend-aware permit clock and uses the manual path. For the shared
route, qualify a safe binding for a host-wide, sleep-inclusive Windows
clock, such as `GetTickCount64` with a conservative allowance for its
resolution. Retain the no-unsafe workspace rule. Enable the existing
Delivery subscription and input capability only for the qualified mode,
while retaining a positive generation-only or manual negotiation as
appropriate. If the clock, transport, console or provider checks fail on
a platform, leave that route manual and hold its automatic claim.
[Windows time documentation](https://learn.microsoft.com/en-us/windows/win32/sysinfo/windows-time).

## Rollout and scope

### Stage A: automatic Task Delivery

Qualify the first Task on an already seated owned launch on Linux,
macOS and Windows while keeping stock routes available. The smallest
implementation slice is one idle, empty-thread owned Codex on Linux,
with a scripted stdio provider, ordinary Picker seating, the existing
Worker permit, one correlated Receipt and a Result. Use the existing
Linux clock first. Extend the same contract to the installed provider,
macOS and Windows before calling Stage A complete.

Share only the typed ownership checks and valid late-Receipt tests from
owned Member stage 3.1 before rollout. Its current registry and
observation changes can exclude stock outright and start rejecting old
Workers at negotiation. Split that behavior out and land the
stock-rejecting delta last, after Stage B. The new Delivery negotiation
does not activate any retirement behavior. This needs no temporary
activation command or configuration.

### Stage B: deliver ordinary Messages to the owned window

**Reuse the existing paths.** Keep the Message row, direct offer, withdrawal,
expiry, short reference and reconciliation. Route the existing Message offer
through the same authenticated lifetime stream, destination lookup and
`Ready` / `Submit` exchange that Task Delivery uses. Add a typed Message
payload to that exchange. Its body and reference come from the existing
Message renderer. Preserve the current Message size limit, including a
bounded body frame on the owner stream. A Task still carries only its
identifier and keeps its existing input policy. Use the existing Worker
subscription and outcome RPC, with no new queue or migration.

**Select the same window and the same conversation.** Offer Messages only
when the current Worker and verified owner both advertise Message support.
Use the verified terminal identity as `window_id`, including the TTY
identity for an ordinary Unix terminal and the verified terminal generation
for the existing Windows host. Neither a reused pane number nor an owned
launch ID alone establishes a window. Fill an empty seat window ID only
when the observed owned session matches the stored one. The offer and the
pre-write check must agree on the live window, exact owned launch/session,
placement and Worker generation. Use the existing owned binding revision
to fence the launch and the direct offer reference to fence the attempt.
Keep the provider thread ID local to the owner. A window match by itself
cannot authorize delivery to a replacement conversation. Workers and
owners that only know Task Delivery keep their existing path.

**Order input on the owner stream.** Use one serialized provider writer.
For an idle owner, submit the rendered Message as a `turn/start` input and
reuse start correlation. For a steerable active turn, choose and recheck
the current turn immediately before writing `turn/steer` with its exact
`expectedTurnId`. Preserve the human draft, console interaction and pending
approval. A definite refusal or turn change before any possible acceptance
may leave the same Message pending for the same verified conversation.
A closed or replaced owner never redirects the body to the successor,
generic App Server or terminal input.

**Confirm the Message once.** Match provider replies to the submitted request
and the original conversation. A steer acknowledgment alone can precede
consumption. Require evidence of the short reference in that thread and
original turn before marking the Message received. Reuse direct
reconciliation to check the same attempt without writing its body again.
Loss after a possibly accepted write remains unknown. An already recorded
Receipt stays idempotent across a lost acknowledgment. Task Receipt
correlation and provenance retain their existing rules.

**Windows uses the same exchange.** Move the request/reply dispatcher and
owner console bridge onto the existing cross-platform owned stream, keeping
the same-logon named pipe, the current owner/provider/terminal verification
and Job Object lifetime on Windows. The Windows owner loop currently
dispatches only tools, and the shared deadline clock returns no reading
there. Qualify a Windows suspend-inclusive, boot-relative clock before
advertising automatic Message input. The pinned `winsafe` exposes a safe
`GetTickCount64` wrapper. Use Microsoft's
[resolution and time base guidance](https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-gettickcount64)
and test two processes, sleep/resume and a conservative deadline cutoff
on standard-user Windows 11. Share the admission checks and Message
command handling across transports. Enable the new Windows Message
capability only after qualification. Windows Task qualification remains
its own gate.

### Related workflow qualification before stock retirement

- **Questions and answers.** Keep one Task open. The Member asks the
  coordinator a question and the coordinator replies through existing
  two-way Message delivery and authorized read/write. Extend the scoped
  owned tools only for the needed operations and return the original
  Task's Result after the reply wakes the idle conversation. Preserve
  the Progress-based workflow or document the equivalent Message path.
  Reuse the current Message type and notification lifecycle. There is
  no new Q&A record and no Task created for the answer.
- **Cancellation.** Use the existing Task cancellation reason and notice.
  An idle owner can receive it through the qualified route. A running
  turn or unresolved approval keeps the reason pending. When the same
  destination becomes eligible, deliver that reason without user input
  if non-submission is proven and the notice and placement are current.
  Wire this notice to the existing readiness and recovery path, since
  cancellation deferral does not currently resume automatically. Leave
  uncertain submissions in reconciliation. Show pending, deferred or
  unknown delivery to the coordinator and keep the reason available in
  the authorized Task view. Receiving a notice does not prove that work stopped. Keep
  interruption and approval under human control.
- **Restart.** Routine Worker replacement keeps the live owner, provider
  and thread through [verified reattachment](../2026-12-27-own-member-sessions/design.md#keep-a-live-codex-owner-through-worker-replacement).
  A fresh Codex launch can use the existing verified same-window rebind.
  Other placements require existing authorized seating. Identify the
  original open Task and retained Messages on the same Ledger. Continue
  unsent work only after the existing fences or
  definitive non-submission prove that it can safely be offered at the
  authorized destination. If rebind requires a follow-on recovery
  change, qualify it before retirement. Keep unknown effects in
  reconciliation. A fresh-Ledger cutover first reconciles on the old
  Ledger and explicitly hands over unfinished work. Resuming an old
  provider conversation is outside this version.
- **Service replacement.** Reference the existing
  [owned Member stage 3.2](../2026-12-27-own-member-sessions/tasks.md#3-retire-the-stock-codex-path-and-qualify-the-release)
  and [release replacement check](../../../../docs/roadmap/v0-0-3.md#completion-criteria)
  for verified Worker and Server continuity without intervention. Run
  that common acceptance once, with in-flight owned Delivery included.
  Stage A covers fail-closed launch loss and original-admission
  reconciliation. It does not provide a continuity transfer.

Keep Stage B and the coordinator migration decision as gates before
retiring stock seats. Active-turn steering here is scoped to ordinary
Messages for the exact owned conversation. Detached sessions, Antigravity
automatic Delivery and old thread resumption remain outside this scope.

### Codex coordinator migration (decision pending)

The current quickstart starts a stock Codex coordinator. The owned
client qualifies as a Member only in Stage A. Compare the following
options before merging stock retirement.

| Option | Cost and trade-off |
| --- | --- |
| Retain the existing Codex coordinator workflow | Lowest immediate user disruption. Keep the full legacy coordinator flow and its supporting code wherever it is qualified. Carry its support and compatibility burden, including creation and role-bound authorization, past retirement of other stock paths. |
| Build a successor before retiring stock | Largest. Qualify owned coordinator authority and the full command workflow, or qualify a supported alternative and obtain explicit acceptance of a provider change. This delays retirement and requires its own authorization and migration work. |
| Limit retirement to stock Codex Members (recommended for review) | Keep the existing qualified coordinator path explicitly restricted to that role, including the vacancy-to-coordinator entry. It needs a role-specific gate at seating, discovery, credential issuance and use, command admission and Delivery, plus regressions preventing Member access through that exception. If the role or live binding cannot be proved, keep retirement blocked. |

The third option avoids requiring a provider change while narrowing
the legacy surface. It is a recommendation, pending maintainer decision.
Before retiring any affected path, prove Team creation, seating, Task
creation, bidirectional Messages, cancellation, Result read and close
from the chosen coordinator workflow. Keep upgrades and runtime help
aligned with the selected option.

## Stage A estimate

The following counts cover Stage A only, including generated bindings
and targeted tests. They exclude Stage B, common service continuity
qualification, and stock retirement. Count a shared file once.

| Area | Expected files |
| --- | ---: |
| Owner, relay and focused fixtures | 4–6 |
| Worker, permit clock and Receipt forwarding | 4–6 |
| Server, protocol bindings and Ledger evidence | 6–8 |
| Qualification records and user documentation | 1–2 |

Estimate 15–22 files for the delivery contract and dedicated-mode
fixture. The installed typing mode may add 1–3 files, depending on
existing terminal reuse.
Stage 3.1 overlaps include `apps/server/src/workers.rs`,
`apps/server/src/workers/registry.rs`,
`apps/server/src/observations.rs`, the Server owned tests,
`packages/protocol/src/lib.rs` and `packages/storage/src/ledger.rs`.
