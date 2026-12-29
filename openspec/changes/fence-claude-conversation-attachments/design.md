## Context

In the [Claude observation trials](../archive/2026-12-28-observe-claude-session-start/design.md#provider-evidence), `/resume` reported the new UUID in a hook while the foreground PID registration still named the previous UUID. The PID and socket inode stayed the same. The [managed admission probe](../../../docs/research/claude-managed-admission-probe.md#four-orderings) also found that a native envelope for A could be accepted after a return to A. Its UUID did not identify the attachment retired earlier.

The existing hook IPC and foreground resolver verify local provenance and are useful for observation. The Worker reports ordered snapshots. The Server already pins a Worker generation and observation revision in a prepared entry, checks live authority before returning a Task read, and checks placement inside the writer for Result and Delivery admission. These mechanisms can agree on a stale observation when the provider makes a switch visible without delivering usable transition evidence.

## v0.0.3 release decision

On 2026-12-19 the maintainer chose to ship existing stock Claude Code
automatic input in all three tested launch modes with a documented
limitation. Stage 1 found no qualifying attachment evidence in any mode.
Existing route eligibility and Receipt hook requirements still apply. The
release keeps existing checks and requires no new attachment protocol.
Missed input leaves work pending, and the observed late input went to the
original conversation UUID after returning to it. No input reached a
different conversation in these trials. Removing automatic input would
substantially disrupt the coordinator's regular work. The release accepts
the risk of missed or unexpectedly late input and documents how to inspect
and recover the seat. It also leaves the existing read and write race open
as described below. This decision does not qualify stock Claude for the
future attachment fence.

Ask Anthropic for a supported transition contract that can order retirement
before selection takes effect, or for native input that the provider accepts
only on the specified nonreusable attachment. The latter is sufficient
only for the input effect. Qualifying protected reads and writes requires
provider evidence that covers their final Server decision. Keep the shared
Server design below for a follow-up when a provider contract is available.

### Existing read and write checks

The CLI already repeats foreground seat verification after Prepare and
compares the result with its selected binding. A new caller session marker,
when present, must agree. The Server compares its prepared observation
revision again before returning Task reports and checks live authority and
placement in the existing Ledger writer for Result. An observed replacement
is already rejected. When both views still report A and no contradictory
caller marker reaches the CLI, the available inputs are identical to a
live A. Another read of the same snapshot, shorter polling, or waiting for
an observational hook cannot close that case. Requiring a caller marker
would also reject legitimate shell invocations and would leave older
already-running A commands with matching markers. There is no small
correct fix using only the existing observation and comparison. Keep the
checks and leave the future guard pending provider evidence.

## Goals / Non-Goals

- Preserve current stock Claude Code Delivery in v0.0.3 and disclose its session-switch limitations.
- Qualify attachment fencing in a later change once the provider can prove current authority through each protected effect.
- Keep each existing Team placement, credential scope, Command ID and Delivery correlation rule in effect. Give a rejected caller a reason and a recovery path.
- Leave an Azami-owned Claude TUI, automatic seat transfer, and broader provider or platform qualification outside this change.

## Future attachment fence

The following decisions apply only to a route qualified for attachment fencing.

### Qualify the evidence before enabling the route

Reuse the existing local hook IPC and foreground resolver. Route the verified clear and resume lifecycle evidence through that entry. Correlate the caller's kernel peer and ancestry with the pane and foreground process generation. Corroborate the event with a provider source that identifies the current attachment. SessionEnd can request withdrawal before a new UUID is verified, and SessionStart can trigger reobservation. [SessionEnd has no decision control](https://code.claude.com/docs/en/hooks#sessionend). Waiting for a Server reply in that hook does not make Claude wait to switch. A hook response acknowledges local handling. The Server acknowledges retirement only after applying it at its authorization boundary.

For each supported stock launch mode, require a provider guarantee that orders the actual selection change against use of its previous attachment. A verified transition that withdraws or holds old authorization before the switch can take effect is one candidate. A provider-owned proof that can be revalidated and remains valid through the authorization point is another. A one-time read followed by a write or response cannot cover a switch in between. Qualify the source and this ordering for each operation on the exact build and launch mode before implementing enablement. The guarantee covers the interval from current evidence through the protected effect. It ends at completed use, retirement, provider disconnect, loss of ordered continuity, or expiry. Require a bounded validity window. If switching times out, aborts, or loses a notification, evidence stays unusable whenever the source cannot still prove ordering and continuity.

No such guarantee for a silent switch has been established by the existing trials. If PID, socket, registration and Worker projection all still say A, these values alone cannot distinguish a live A from a switch whose notification was lost. The Server must refuse Member operations and new input admission whenever the active mode cannot supply positive current attachment evidence. The same applies to cached, continuity-only or contradictory observations. Do not recover authorization from a timeout, a poll result containing the same UUID, a successful socket probe, or completion of a local hook. Keep the fence disabled for any route that lacks this guarantee. Enabling it later requires passing the qualification gate for each affected operation and launch mode.

### Distinguish attachment generation from the seat, process and UUID

Maintain a nonreusable attachment generation for each qualified attachment to the authorized pane. A verified clear or resume that replaces the attachment retires its generation. Represent the new generation in the current observation binding revision or in one additional scoped value if that revision cannot express the required transitions. Retain the existing Worker connection generation, exact pane, native UUID and Ledger placement checks. Stamp Member preparations, held read scopes and Delivery input attempts when they capture the binding. Compare the same stamp at the final decision. A qualified A→B→A produces three attachment generations. An old A preparation stays unusable when the new A has the original UUID.

Use provider-backed transition order to associate an event with its attachment. Arrival order, wall-clock time and the PID start time alone are insufficient. Ignore a late event only when its generation is known to be retired. Unknown provenance, conflicting order, an observation gap, or disconnect withdraws the usable evidence. Reconnect or restart needs a fresh qualified observation and new authority when continuity cannot be established. Generation retirement leaves the Ledger placement unchanged. Explicit seat recovery and recovery using verified lineage stay on their existing authorized paths. A new observation grants no automatic transfer.

Treat `compact` as a continuation when the source confirms the same UUID and attachment generation. Resume or clear event labels alone do not qualify the next attachment. Keep Receipt handling for verified input distinct from these lifecycle messages.

### Order withdrawal with the Server's final authorization

Reuse the Server's existing observation and admission boundary. Use one ordered gate per enrolled Node in the authoritative Server, shared with the owned Member session routes under [ADR 0012](../../../docs/adr/0012-shared-formation-command-entry.md#conversation-attachment-authorization). Provider-specific evidence is established before reaching the gate. Queue withdrawal so new checks for that attachment cannot overtake it. Withdrawal, observation or connection replacement, and the final check use the same gate. Preserve existing placement, registration, actor and single-use proof checks. Keep registry locks outside SQL and avoid provider or Worker round trips under the gate. During replacement, the previous Server drains its authority before the replacement admits work for a new generation.

**Readers.** Build the payload while it is private and discardable. Under the gate, check the captured generation and revision immediately before the irreversible handoff to the response sender. Release the guard when that handoff takes ownership or the private response is discarded. A client disconnect before handoff can cancel it. After handoff the Server cannot retract it and does not hold the guard awaiting remote delivery. An owned conversation adapter also verifies its local owner before handing buffered content to the provider.

**Writers.** Obtain the existing Ledger writer before the gate. Stage the operation and then compare the captured generation and observation revision inside the writer, before committing. Withdrawal never takes the writer while holding the gate. Keep the guard through COMMIT or definitive rollback. Client cancellation does not cancel Server ownership of in-flight completion. A lost connection or COMMIT reply is an unknown outcome until established otherwise. The guard can also end at a classified unknown outcome once completion is ordered before withdrawal or fenced so the old transaction cannot commit later. Keep old authority closed while an unresolved completion can still commit. Never report rollback or zero writes merely because the reply was lost. Reconcile via the existing authorized path with the original Command ID or Delivery attempt. The withdrawn attachment gains no reconciliation authority.

| Operation | Final authorization |
| --- | --- |
| Task read, Task list, held reader page | Apply the reader boundary on every response or page, including originally authorized readers. |
| Explicit Message read and Command ID lookup | Apply the same reader boundary when acting as a Member. Lookup remains read-only. Separately entitled coordinator or Operator access retains its existing authority. |
| Result and Progress writes | Apply the writer boundary. Withdrawal first leaves no corresponding Event or committed command outcome. |
| New Task or Message input | Apply the writer boundary to Server admission and the reader boundary to any private Message body released when serving the attempt. An offer, Bind, or preflight grants no input authority. Apply the separate provider acceptance boundary below. |
| Current seat credential issuance and use | Issue only for a verified current generation. At every protected use apply the relevant final guard, including for credentials issued before withdrawal. Implicit and explicit seat selection have the same requirements. |
| Standalone and legacy Member routes | Apply the same generation proof and final guard. Reject any route or Member operation that cannot carry and recheck that proof, including any direct credential path that would bypass Prepare or Execute. |

When a protected effect is ordered first, preserve its original outcome. When retirement wins or current evidence is unavailable, refuse the new effect.

### Bind native input through provider acceptance

Server admission is the durable permission for one exact input attempt. Claude acceptance is a separate decision. The provider must condition acceptance on the admitted attachment generation or provide an equivalent guarantee that holds that attachment through consumption. A Worker-side last check of PID, socket or UUID is insufficient, including a last check immediately before sending. If proof expires or the admitted attachment retires before acceptance, the replacement attachment cannot consume the attempt or produce a Receipt for it.

Where rejection before acceptance is known, use the existing deferral and require fresh authority for any later attempt. Preserve the original correlation and reconciliation for accepted input and matching Receipts. If acceptance is uncertain, keep the original attempt and do not resend. Exclude automatic input for any launch mode whose provider contract cannot be proved through actual acceptance, even if its Member operations qualify.

Negotiate any new evidence fields through existing capability handling. When enabling the fence, use matching builds. An older peer or route without the required evidence cannot authorize a fenced attachment through a weaker fallback. Keep this boundary scoped to the affected attachment so other routes on the Node continue normally. The design reuses existing in-memory observations and Ledger boundaries. It does not propose a schema migration. If implementation needs a new durable authority record, review that storage change separately.

### Explain refusal and support recovery

Use typed failures and existing Delivery deferrals. Distinguish a verified replacement from unavailable or ambiguous attachment evidence. Give localized guidance to verify the intended pane with `azami member show` and check the provider connection with `azami node show`. For a different attachment that needs placement recovery, direct the authorized coordinator or owning Operator to the existing preview and recovery path. Reverification can qualify a still-authorized current attachment. It cannot make an old preparation or an old input offer current. Keep raw session IDs, proof values and payloads out of diagnostics.

### Qualification cases

On the exact build and launch mode, run both transition orders at reader handoff and writer COMMIT on SQLite and PostgreSQL. Cover clear, resume, A→B→A, compact, registration lag, missing or late events, timeout, abort, cancellation, disconnect and lost COMMIT acknowledgement for the full authorization table. Verify the provider's actual transition order. For switch-first, require zero protected payloads, writes and admissions under old authority.

Separately pause after committed admission and repeat A→B→A with the original UUID, PID and socket. Require zero replacement input and Receipts. Keep positive controls for current attachments, authorized recovery, compact and operation-first outcomes. Verify unknown-outcome reconciliation without resend and typed recovery guidance. Record qualification for Member operations and provider input separately, and prove excluded routes cannot regain access through old credentials, preparations, weaker observations or legacy peers.

## Risks / Trade-offs

- Stock Claude may expose no source that orders silent changes through the Server decision. Safe refusal can make a launch mode unsuitable for fenced support.
- Extending the final guard must preserve existing writer and reader lock order and bounded waits. Test both orders without holding the guard over remote work.
- The managed input probe reproduced acceptance after UUID reuse. Qualification needs an enforceable provider acceptance condition even when the Server has already admitted the attempt.

## Stage 1 evidence

The 2026-12-19 trial used the installed stock Claude Code 2.1.352 on
macOS 27.3 with Herdr 0.9.5 and Azami source baseline `0bff2724`.
The fixture used a disposable HOME, Claude configuration and named
Herdr server. It limited the Claude client to loopback and Unix-socket
traffic, used a synthetic token and mock Messages responses, and
disabled tools. Each scored launch omitted a prompt argument. Four
accepted synthetic prompts generated eight mock requests, four response
requests and four title requests. Real model requests were zero. An
unscored attempt with the synthetic API key reached the prompt hook
but generated no mock request and was stopped. No live user session,
settings or service participated.

The independent selection control was the Session ID in Claude's
interactive `/status` display, read before any prompt in B and before
sending the pending input after the return to A. Opening and cancelling
the resume picker kept A selected. The samples use explicit UI states
and recorded hook or transcript observations. They establish no timing
threshold or externally usable guard on that selection.

| Stock launch mode | Member authorization evidence | Provider input acceptance evidence | v0.0.3 |
| --- | --- | --- | --- |
| Foreground with the default messaging socket, starting on an explicit fixture UUID | No qualifying evidence. Startup disclosed A before the first prompt. With lifecycle forwarding suppressed, the UI completed clear and resume. On resume, SessionStart already reported the new selection A while the registration still named B. | No generation fence. The original A payload was accepted after A→B→A, on the same PID and socket inode. One matching prompt hook and one transcript user record survived. | Existing route ships with the documented limitation. |
| Foreground with an explicit messaging socket, starting on an explicit fixture UUID | No qualifying evidence. With a timed-out clear handler and a resume handler that exited 2, the UI still completed both changes. The resume hook again saw stale registration. | No generation fence. The existing Worker envelope, prepared for the original A before the switch, reached the new A after return on the same PID and socket inode. It produced one matching prompt hook and one transcript user record. | Existing route ships with the documented limitation. |
| Foreground started with `--resume`, using the default socket and hooks disabled in isolated settings | No qualifying evidence. Clear and return to A changed the UI selection without any hook records or conversation identifier in the queried Herdr pane report. The PID and socket inode stayed fixed. The settled registration caught up. | No separate input attempt in this launch. The unchanged default socket has no demonstrated generation guarantee. | Existing route ships with the documented limitation. |

In both socket trials the fixture committed the old payload to a private
SQLite attempt record before clear, then sent it only after verifying
the return to A in the UI. This puts the delay between a durable fixture
decision and real provider consumption. It did not run Azami's real
admission, Member Execute or Receipt intake. Prompt hooks and
transcripts prove provider acceptance. No product Receipt count or
Server-side safety result follows. For a delayed notification, the
fixture replayed the recorded A startup event after the UI confirmed
the return to A. Its UUID, PID and socket still matched. Those values
cannot distinguish the retired event from a current event without
trusted ordering. The trial did not run a production event consumer.

SessionEnd reported the outgoing conversation and SessionStart
reported the incoming conversation. In the observed resume samples,
registration lagged that report. Neither source established an
independently enforceable pre-switch hold. The hook-free run did not
freeze the on-disk registration or exercise a real Worker reading a
stale projection. The earlier
[delayed-registration trial](../archive/2026-12-28-observe-claude-session-start/design.md#delayed-registration-with-a-running-worker)
covers a real Worker and the different-UUID negative case on 2.1.348.
Neither that case nor the positive startup identity qualifies
same-UUID reuse or proves a provider guarantee through a Server effect.

**Disposition.** None of the tested modes qualifies for the attachment
fence. All three are in the documented v0.0.3 release decision above.
Keep the stricter verification tasks open for future enablement. The
fixture gives no result for the shared Server guard.

The trial exited the disposable Claude panes, stopped and deleted the
named Herdr session, stopped the mock endpoint, removed the isolated
directory and verified that the fixture processes and sockets were
gone.
