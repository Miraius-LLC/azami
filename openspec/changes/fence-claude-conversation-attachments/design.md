## Context

In the [Claude observation trials](../observe-claude-session-start/design.md#provider-evidence), `/resume` reported the new UUID in a hook while the foreground PID registration still named the previous UUID. The PID and socket inode stayed the same. The [managed admission probe](../../../docs/research/claude-managed-admission-probe.md#four-orderings) also found that a native envelope for A could be accepted after a return to A. Its UUID did not identify the attachment retired earlier.

The existing hook IPC and foreground resolver verify local provenance and are useful for observation. The Worker reports ordered snapshots. The Server already pins a Worker generation and observation revision in a prepared entry, checks live authority before returning a Task read, and checks placement inside the writer for Result and Delivery admission. These mechanisms can agree on a stale observation when the provider makes a switch visible without delivering usable transition evidence.

## Goals / Non-Goals

- Qualify macOS stock Claude Code for v0.0.3 with a verified conversation attachment through authorization and retirement.
- Keep each existing Team placement, credential scope, Command ID and Delivery correlation rule in effect. Give a rejected caller a reason and a recovery path.
- Leave an Azami-owned Claude TUI, automatic seat transfer, and broader provider or platform qualification outside this change.

## Decisions

### Qualify the evidence before enabling the route

Reuse the existing local hook IPC and foreground resolver. Route the verified clear and resume lifecycle evidence through that entry. Correlate the caller's kernel peer and ancestry with the pane and foreground process generation. Corroborate the event with a provider source that identifies the current attachment. SessionEnd can request withdrawal before a new UUID is verified, and SessionStart can trigger reobservation. [SessionEnd has no decision control](https://code.claude.com/docs/en/hooks#sessionend). Waiting for a Server reply in that hook does not make Claude wait to switch. A hook response acknowledges local handling. The Server acknowledges retirement only after applying it at its authorization boundary.

For each supported stock launch mode, require a provider guarantee that orders the actual selection change against use of its previous attachment. A verified transition that withdraws or holds old authorization before the switch can take effect is one candidate. A provider-owned proof that can be revalidated and remains valid through the authorization point is another. A one-time read followed by a write or response cannot cover a switch in between. Qualify the source and this ordering for each operation on the exact build and launch mode before implementing enablement. The guarantee covers the interval from current evidence through the protected effect. It ends at completed use, retirement, provider disconnect, loss of ordered continuity, or expiry. Require a bounded validity window. If switching times out, aborts, or loses a notification, evidence stays unusable whenever the source cannot still prove ordering and continuity.

No such guarantee for a silent switch has been established by the existing trials. If PID, socket, registration and Worker projection all still say A, these values alone cannot distinguish a live A from a switch whose notification was lost. The Server must refuse Member operations and new input admission whenever the active mode cannot supply positive current attachment evidence. The same applies to cached, continuity-only or contradictory observations. Do not recover authorization from a timeout, a poll result containing the same UUID, a successful socket probe, or completion of a local hook. If the supported source cannot close this gap for a stock launch mode, stop its enablement and ask the maintainer to decide whether to exclude that mode from v0.0.3. Shipping requires passing the qualification gate for the stock routes that remain in scope. An exclusion requires an explicit release decision.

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

Negotiate any new evidence fields through existing capability handling. During v0.0.3 cutover use matching builds. An older peer or route without the required evidence cannot authorize stock Claude through a weaker fallback. Keep this boundary scoped to the affected attachment so other routes on the Node continue normally. The design reuses existing in-memory observations and Ledger boundaries. It does not propose a schema migration. If implementation needs a new durable authority record, review that storage change separately.

### Explain refusal and support recovery

Use typed failures and existing Delivery deferrals. Distinguish a verified replacement from unavailable or ambiguous attachment evidence. Give localized guidance to verify the intended pane with `azami member show` and check the provider connection with `azami worker status`. For a different attachment that needs placement recovery, direct the authorized coordinator or owning Operator to the existing preview and recovery path. Reverification can qualify a still-authorized current attachment. It cannot make an old preparation or an old input offer current. Keep raw session IDs, proof values and payloads out of diagnostics.

## Risks / Trade-offs

- Stock Claude may expose no source that orders silent changes through the Server decision. Safe refusal can make that launch mode unavailable until the maintainer decides its release scope.
- Extending the final guard must preserve existing writer and reader lock order and bounded waits. Test both orders without holding the guard over remote work.
- The managed input probe reproduced acceptance after UUID reuse. Qualification needs an enforceable provider acceptance condition even when the Server has already admitted the attempt.
