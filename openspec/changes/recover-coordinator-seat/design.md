# Design

## Context

An enrolled Worker already mediates `azami member reconnect` from a
verified local caller and uses the shared rebind write. Its original
[same-pane workflow](../archive/2026-12-21-reconnect-member-seat/design.md)
covers a fresh conversation after the old process ends, with retained
launch history for the same live terminal instance. Its Server handler
rejects a source binding equal to the destination, even when only the
window address changed. See
[local caller verification](../../../apps/worker/src/reconnect.rs#L142) and
[Server reconnect](../../../apps/server/src/workers/reconnect.rs#L94).

A terminal host restart can recreate its socket and all of its window
IDs. In Herdr the window ID includes a namespace derived from the
socket's canonical path and filesystem identity. The same conversation
then appears under a new window ID. In a mixed view, native and plugin
evidence may describe that same foreground process. If a previously
verified alias still preserves the old window ID, ordinary delivery can
use it. An absent alias leaves a stale seat that needs reconnect.

## Recover the verified foreground

Make recovery event-driven. Use an existing Worker observation update
that establishes a current, unique foreground attachment at the
replacement window. Run recovery once for the resulting proof after the
Server accepts that observation. A complete Snapshot after reconnect
can establish it. A later delta can also establish it, including when
the last competing launch disappears. Unchanged heartbeats and repeated
published facts do not trigger another attempt. Coalesce native and
plugin reports of the same PID and process start identity, and require
agreement on the UUID. Keep this within the existing observation and
reconnect path without a periodic scan or persistent retry queue.

For a verified local caller, extend `azami member reconnect [--team
TEAM-ID]` to use the same proof and the same writer. It remains the
fallback when the eligible observation transition did not complete a
move. The earlier same-pane fresh-launch case keeps its prior proof
requirements. Automatic recovery covers the same provider conversation
UUID, including reopening it under that identity when an alias is absent.
Explicit reconnect also covers a distinct UUID in the same pane after a
provider restart, under the conditions below.

Protect the old Member's authority over Task reads and writes,
coordinator operations, private Messages and automatic input. Under
[ADR 0018](../../../docs/adr/0018-keep-azami-independent-of-host-plugins.md#rules),
the provider supplies observations and the Worker verifies continuity.
Enrollment is the authorization for that Worker to attest a seat move
on its own Node. The Server can verify the enrollment, the source
placement, and the current destination observation. It cannot
independently establish that two local conversations share a lineage.
The protected enrollment of the same OS account is the trust boundary
for that statement, including for coordinator seats.

For automatic recovery, verify the actual foreground process, its OS
UID and start identity, and its runtime-owned registration and native
route. A manual request also uses the same-user local Worker connection
and verifies the kernel caller's ancestry against that foreground.
Compare raw views by PID and start identity first, then by the verified
UUID. Two live launches claiming a UUID are ambiguous even if they have
the same pane label or transcript. A child agent, background attachment,
or a stale or contradictory observation cannot supply proof. The
current projection must establish that the previous placement's window
is gone. A transient gap or an inaccessible runtime must not count as
absence.

### Join a legacy binding to the local conversation

The old Ledger binding may have no UID, store path or launch history.
Use the authenticated origin and enrolled Node as the scope of the
source lookup. At the Worker, use that enrollment's OS-account-scoped
credential and state, the OS-confirmed UID of the current foreground,
and the canonical Claude store used by that process. Read the live
per-PID Claude registration using the existing
[registration reader](../../../apps/worker/src/claude/mod.rs#L983).
Resolve the exact UUID in the process's effective store using the
existing [store and transcript resolver](../../../apps/worker/src/claude/mod.rs#L854).
Confirm that the registration and active native route identify that
foreground launch, and that the unique transcript is owned by that UID
in the resolved store. A matching environment marker, resume argument
or transcript filename is insufficient on its own.

For a legacy seat with no stored owner or store, qualify only the
regular store of the same enrolled OS account, resolved from the
Worker's account rather than a request-supplied path. Require the live
process to use that store. A custom store qualifies only when existing
local evidence of that source binding also establishes the same store.
Generate the legacy provider binding for the verified UUID with the
existing binding encoder and require an exact match with the old
recorded binding on that Node. Keep provider spelling and local paths
out of new Server policy and output. For a supported seat this works
without a previous PID, provider socket path or saved alias. Different stores without evidence connecting the old seat, a known
change of OS account, unsupported bindings and competing live launches
fall back to the existing recovery behavior.

The Server cannot reconstruct the historical UID or store from such a
legacy binding. This case relies on the approved delegation to the
user-scoped Worker on the recorded Node and the continued use of that
account's protected enrollment. The old binding cannot attest a
credential moved between OS accounts. Qualify the ordinary case with a
real resumed Claude conversation and a legacy binding without UID or
store fields. Verify that a second live process or an alternate store
using the same UUID does not recover the seat.

The Worker submits a claim for its verified caller and source binding.
`--team` narrows selection to one eligible placement and does not supply
a target or a Member. If the selection is ambiguous, return only eligible
Team IDs through the existing reconnect diagnostics. No Operator token
is given to or requested from the caller. If an older peer cannot
express the lineage case, return the existing unsupported diagnostic.

### Show the next action on the first ordinary command

Use the existing Member entry failure path for operations such as
`azami task list` and `azami message read`. When a verified foreground
caller has no current seat, reuse the reconnect candidate selection
as a read-only check for the requested Team. Run it only on that
failure path. When it confirms an eligible stale seat, the localized
diagnostic explains that the caller's seat still refers to an old
window and includes `azami member reconnect --team TEAM-ID` as a next
command. With no Team selected and several eligible Teams, show only
those verified for this caller. For unverified callers, unrelated
Teams, unavailable evidence or an unsupported peer, keep the existing
failure and reveal no recoverable seat. The ordinary command gets no
seat authority from this advice.

Return the same typed reason and `next_commands` in English, Japanese
and JSON. Temporary loss of observation keeps the existing refresh
guidance. The diagnostic commits no placement, reserves no Delivery
and does not replay the failed command. The caller runs reconnect in
the same foreground and can repeat the original command. An idle
window can recover through the observation update, with the waiting
Message delivered through the normal route.

## Commit one placement and wake existing delivery

Reuse the Worker reconnect intent and shared rebind writer. Select the
source from the Ledger rather than from a client-supplied Member ID.
Submit the automatic and manual cases to this one writer. The automatic
case considers only old placements matching the verified source on
that Node and can recover each independently. A Team with an occupied
destination remains unchanged. Bind each write to the authenticated
enrollment and deployment,
current Worker generation, source placement Event and recorded binding,
and destination target, window ID, binding, foreground proof and
observation revision. Hold the existing observation guard through
commit, and recheck the active Team, active enrollment, old placement
and target occupancy under the writer. A target already occupied by a
different Member of the Team cannot take the seat. A replay of the same
Command ID resolves the original outcome. A different command based
on the retired placement cannot advance it again.

### Recover after the pane starts a new conversation

Only the explicit local reconnect may recover a different UUID. Select
old seats by the authenticated Node and matching pane ID. The local peer
check establishes that the caller belongs to the current foreground under
the enrolled OS account. Across a provider restart, that account is the
trust boundary for reusing the same pane ID. In
the writer, check that the recorded old window is absent, the new window
and foreground revision are still current, and the destination is
eligible. Reuse the same placement and delivery commit.

An enrolled Team creation may use its own verified pane when all prior
placements there refer to a different conversation in a known missing
window. Apply that condition in both the picker and the writer. Creating
the new Team leaves those old placements untouched.

### Implementation baseline

Start from the integration line that has the window-bearing
`SeatBinding` and `MemberRebound`, the durable `azami_delivery_seats`
projection and the direct Delivery claim path. Its migration tail is
SQLite 0024 and PostgreSQL 0020. A branch with the older three-field
`SeatBinding` cannot implement an address-only move. On the integration
line, reconnect still constructs a destination without a window and
rejects a source with the same session. Extend that entry point,
placement validation and same-Command-ID lookup to use the exact
window and revision, then qualify the result on SQLite and PostgreSQL.

A runtime branch without the existing reconnect RPC needs the prior
reconnect implementation before it can take this extension. Keep that
port separate from the new behavior and verify its existing same-pane
recovery with the same schema history first. This change adds no
separate migration or placement store.

Advance one placement Event even if only the window ID changes. Within
the writer, compare the committed source placement Event and its
recorded window, then record the destination window and the verified
revision with the new Event. Update the delivery-seat projection in
that transaction. Old Member Prepare, Execute and input admission must
check the current placement and window. An old window that returns with
the same Node, pane and session cannot acquire a fresh Prepare or
input authority.

Lookup by the original Command ID checks the recorded reconnect intent,
its destination window and placement Event, and the current caller
against that exact destination. Hold the caller's freshly verified
revision stable over the lookup. The commit-time revision is evidence
for the write; a restart can issue a new revision for the same recorded
window and placement. A fresh revision for the retired window cannot
reconcile the command.

### Order the old claim and seat move in the shared writer

Preserve the Team, Member, Role, Tasks, Reports and Message endpoints.
For direct delivery, a committed old-placement claim makes input
possible as soon as the offer can enter the subscription, even if the
Worker has written no bytes or reported no outcome. If that claim
commits first and the outcome remains unknown, recovery advances the
seat but emits zero copies of the body to the new window. Any delayed
Receipt stays with the original attempt.

If the seat change commits first, a claim for the old placement must
fail in the writer. The post-commit wake may offer the retained,
unexpired Message to the new window once using the original Delivery
ID and deadline. Readiness changes and reconnect use the existing
dispatch wake if the destination was not ready at commit.

For a legacy notice, the old input admission is the corresponding
decision point. A committed admission prevents handoff when input
might have occurred. An eligible notice with durable evidence of no
admission may advance the same queue row to a linked successor. The
original deadline and capacity slot stay in force. Native delivery
still verifies the destination immediately before input.

Use the existing read-only Command ID lookup from the confirmed
successor after a lost response. It advances neither placement nor
delivery. Diagnostics identify missing or ambiguous evidence without
exposing other Members' private placement details.

## Acceptance

Start both cases with an isolated Team and a retained, unattempted
Message waiting for its coordinator. The seat uses the legacy binding
without UID or store fields. Recreate the terminal host socket and its
window IDs, then resume the same Claude conversation as the same
enrolled OS user, without a saved alias.

1. **Idle window.** Take no action in the resumed window. The accepted
   observation restores the same Member and Role. The original Message
   ID is accepted once, without a resend or old-window copy. Replay the
   observation and verify no extra placement or input.
2. **Guided recovery.** In a separate run, suppress only the automatic
   reconnect invocation after accepting the verified observation. Start
   with `azami task list`; it must explain the old window and show the
   scoped reconnect command. Use that command once, repeat Task list and
   verify the original waiting Message is accepted once. The advice by
   itself must not change either placement or delivery.

Exercise the decisive cases with real Claude Code in isolation. Cover
ordinary Members as well as coordinators, and include a path-only
relocation. Verify a second live launch
and a different Claude store cannot recover the legacy seat. Run the
writer and claim ordering cases for SQLite and PostgreSQL. Production
seats are outside design verification.
