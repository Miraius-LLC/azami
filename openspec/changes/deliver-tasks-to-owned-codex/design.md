# Design

## User workflow

1. Open `azami agent run codex` in a dedicated Herdr pane. Wait for the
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

[Owned Member sessions](../own-member-sessions/design.md#release-choice-and-mixed-nodes)
defines the seat and the release choice. The
[fresh-seat trial](../../../docs/research/codex-fresh-seat.md) proved a
different first-turn route through a private App Server queue and a
separate TUI. Here the owner already holds the one stdio connection and
the exact thread ID. It uses the same `turn/start` method as its local
prompt path. A blank launch remains eligible without a rollout file,
prompt hook or previous turn. Keep the lifecycle in
[ADR 0004](../../../docs/adr/0004-delivery-and-state.md) and the ownership
boundary in [ADR 0017](../../../docs/adr/0017-own-member-sessions.md).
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

The current console reader hands the owner complete lines. It cannot
distinguish idle from an unsubmitted draft. Read editing events and own
the draft in the existing foreground loop, including paste, edit and
cancel. Qualify the same behavior on each terminal before advertising
the route. While a draft is nonempty, a paste or edit is in progress, a
human line is pending, a turn is starting or running, or an approval or
question is outstanding, defer the Delivery through the existing
pre-input deferral and readiness recovery. Preserve the draft and
interaction. The first key or paste observed before final admission to
stdio wins over the automatic input. A human action after an automatic
turn has begun uses the normal turn controls. Never steer a running turn
or answer an approval as a side effect of Delivery.

The readiness reply is a hint. Process input events, provider events and
lifetime cancellation in the same owner loop and repeat the idle and
identity checks immediately before the first provider write. A last-moment
change is a definitive non-submission only if no provider bytes were
attempted. Keep one request in flight and use the existing Server recovery
budget for deferred work. There is no separate prompt queue.

### Carry the existing permit to the write

The Server selects this route only for current typed owned Codex
evidence, an eligible open Task and its exact placement, and positive
support from the current Worker generation. Add one negotiated owned
Delivery capability so an observation-only Worker, old owner or manual
route cannot receive a reservation it cannot handle. Preserve the
existing routes for other panes on the same Node, and keep the stock
Codex route available until its separate retirement.

Reuse reservation, Bind and Begin with the original Delivery ID and one
input admission. Check the exact launch, pane, placement and generation
at the existing Server input admission fence. A replacement or
withdrawal ordered first prevents admission. Keep the provider thread ID
inside the owner and use the opaque owned session identity on the wire.
Add an explicit owned route and typed evidence only where needed to
validate admission, non-submission and Receipt provenance, using the
existing RPCs and additive protocol evolution.

The Worker passes only the original permit's identity and the
conservative expiry on the host's suspend-aware time base over the
verified channel. The owner checks the same live launch and Worker
generation, and the original expiry at the write boundary, including
after a wake or a write-readiness wait. There is no reset of the budget
at the local hop. EOF, withdrawal, a newer launch, lease expiry or a
missing clock rejects pending input. An input that may already have
crossed the boundary before loss remains an admitted attempt. A remote
disconnect that has not yet been observed cannot retroactively cancel
that attempt. Keep the existing lease as the bound on an unobserved
transport failure. A partial frame or an uncertain write is never
retried and the owner stops further provider writes on that stream.

### Confirm the turn and reconcile loss

Use the successful `turn/start` response for the exact JSON-RPC request
to bind its provider turn ID. Match `turn/started` for that turn ID and
owned thread on the same stdio connection. Accept either arrival order,
within the sole outstanding start, and ignore stale, foreign or
duplicate frames. Require both pieces in the first version. A write
success, a start response alone, terminal output and a hook from outside
this owner do not establish an owned turn-start Receipt. Qualify the
exact provider version and orderings before enabling the route.

Have the verified owner relay bounded accepted-turn evidence to the
Worker. Persist it in the existing Receipt spool before acknowledging
it locally, then use the existing Receipt upload and retry with its
original Command ID. Extend the existing provenance to distinguish the
owned route from a native hook. Bind evidence to the admitted Delivery
ID, generation, opaque session and admission event. Store only the
correlation and supported provenance needed for reconciliation. Check
Event version compatibility and old-reader refusal explicitly if stored
payloads change. Late valid evidence can settle that exact admission
only. It never revives a seat or crosses onto a replacement Ledger.

A lost offer without admission uses existing recovery, subject to the
replacement-generation fence. A permitted attempt with positively
established non-submission uses the existing definitive non-submission
report and successor rules when the same current Task and placement
qualify. Missing replies or Receipts, ambiguous provider errors, and
launch loss after a possible write are unknown outcomes. Do not repeat
them, even for the same provider ID on a new launch. Reconcile with saved
evidence for the original attempt or retain the existing manual
reconciliation path. Keep delivery status separate from Task completion.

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

Deliver the idle Task path, non-submission and unknown recovery, and
matched turn-start evidence first. Leave automatic general Messages and
cancellation notices, active-turn steering, detached sessions,
Antigravity delivery, and restoration of a lost launch for later.

The stock Codex retirement change in owned Member stage 3.1 affects
Server admission and the registry, picker observations, rebind and
placement recovery, Prepare/Execute and the capability declaration.
Review its positive retirement negotiation (`worker.owned-codex`) and
late-Receipt fence together with this design. The new Delivery capability
does not activate retirement. Keep retirement disabled while building
and qualifying this route. After qualification, apply the separate
retirement gate, finish the admitted legacy work on its original Ledger
and verify mixed Nodes before switching. Keep the existing fresh-Ledger
cutover and qualifications for other providers.

| Area | Expected files |
| --- | ---: |
| Owner interaction, verified relay and platform qualification fixtures | 6–9 |
| Worker routing, clock and shared permit/Receipt recovery | 4–7 |
| Server target and admission gates, protocol bindings and Ledger evidence | 6–9 |
| Release and operator documentation | 2–3 |

Estimate 18–28 distinct files including tests and generated bindings,
counting shared files once. Likely overlaps with stage 3.1 include
`apps/server/src/workers.rs`, `apps/server/src/workers/registry.rs`,
`apps/server/src/observations.rs`, the Server owned tests,
`packages/protocol/src/lib.rs` and `packages/storage/src/ledger.rs`.
Keep the shared predicate and legacy late-Receipt tests in one place.
The installed console, suspend and provider evidence trials can change
this estimate before implementation.
