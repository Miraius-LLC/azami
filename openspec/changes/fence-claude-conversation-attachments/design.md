## Context

In the [Claude observation trials](../observe-claude-session-start/design.md#provider-evidence), `/resume` reported the new UUID in a hook while the foreground PID registration still named the previous UUID. The PID and socket inode stayed the same. The [managed admission probe](../../../docs/research/claude-managed-admission-probe.md#four-orderings) also found that a native envelope for A could be accepted after a return to A. Its UUID did not identify the attachment retired earlier.

The existing hook IPC and foreground resolver verify local provenance and are useful for observation. The Worker reports ordered snapshots. The Server already pins a Worker generation and observation revision in a prepared entry, checks live authority before returning a Task read, and checks placement inside the writer for Result and Delivery admission. These mechanisms can agree on a stale observation when the provider makes a switch visible without delivering usable transition evidence.

## Goals / Non-Goals

- Qualify macOS stock Claude Code for v0.0.3 with a verified conversation attachment through authorization and retirement.
- Keep each existing Team placement, credential scope, Command ID and Delivery correlation rule in effect. Give a rejected caller a reason and a recovery path.
- Leave an Azami-owned Claude TUI, automatic seat transfer, and broader provider or platform qualification outside this change.

## Decisions

### Qualify the evidence before enabling the route

Reuse the existing local hook IPC and foreground resolver. Route the verified clear and resume lifecycle evidence through that entry. Correlate the caller's kernel peer and ancestry with the pane and foreground process generation. Corroborate the event with a provider source that identifies the current attachment. SessionEnd can request withdrawal before a new UUID is verified. SessionStart can trigger reobservation. The hook response acknowledges local handling. The Server acknowledges retirement only after applying it at its authorization boundary.

For each supported stock launch mode, require a provider guarantee that orders the actual selection change against use of its previous attachment. A verified transition that withdraws or holds old authorization before the switch can take effect is one candidate. A provider-owned proof that can be revalidated and remains valid through the authorization point is another. A one-time read followed by a write or response cannot cover a switch in between. Qualify the source and this ordering on the exact build and launch mode before implementing enablement.

No such guarantee for a silent switch has been established by the existing trials. If PID, socket, registration and Worker projection all still say A, these values alone cannot distinguish a live A from a switch whose notification was lost. The Server must refuse Member operations and new input admission whenever the active mode cannot supply positive current attachment evidence. The same applies to cached, continuity-only or contradictory observations. Do not recover authorization from a timeout, a poll result containing the same UUID, a successful socket probe, or completion of a local hook. If the supported source cannot close this gap for a stock launch mode, stop its enablement and ask the maintainer to decide whether to exclude that mode from v0.0.3. Shipping requires passing the qualification gate for the stock routes that remain in scope. An exclusion requires an explicit release decision.

### Distinguish attachment generation from the seat, process and UUID

Maintain a nonreusable attachment generation for each qualified attachment to the authorized pane. A verified clear or resume that replaces the attachment retires its generation. Represent the new generation in the current observation binding revision or in one additional scoped value if that revision cannot express the required transitions. Retain the existing Worker connection generation, exact pane, native UUID and Ledger placement checks. Stamp Member preparations, held read scopes and Delivery input attempts when they capture the binding. Compare the same stamp at the final decision. A qualified A→B→A produces three attachment generations. An old A preparation stays unusable when the new A has the original UUID.

Use provider-backed transition order to associate an event with its attachment. Arrival order, wall-clock time and the PID start time alone are insufficient. Ignore a late event only when its generation is known to be retired. Unknown provenance, conflicting order, an observation gap, or disconnect withdraws the usable evidence. Reconnect or restart needs a fresh qualified observation and new authority when continuity cannot be established. The Ledger placement remains until its existing recovery or withdrawal path changes it. A new observation grants no automatic transfer.

Treat `compact` as a continuation when the source confirms the same UUID and attachment generation. Resume or clear event labels alone do not qualify the next attachment. Keep Receipt handling for verified input distinct from these lifecycle messages.

### Order withdrawal with the Server's final authorization

Use the Server's existing observation and admission boundary as the starting point. Order retirement, connection replacement and the final checks for the same attachment there. Preserve the Ledger writer's registration, placement and single-use proof checks. Reuse the established lock order. Acquire no remote provider response while holding a Server authorization or Ledger writer lock. If a callback only samples live authority and releases it before the operation commits or releases protected data, extend the guard to cover the decision. A local check and an eventually updated Server snapshot leave the race open.

| Operation | Server authorization point |
| --- | --- |
| Task read or held reader page | Stage the payload and validate the exact generation at response release. A revoked generation exposes none of that response. Repeat for each authorized page. |
| Result write | Validate the exact generation and order retirement against that write's Ledger commit using the existing writer transaction. A losing operation produces no Result Event or committed command outcome. |
| New Delivery input | Check the exact generation with the original binding and subscription under the existing admission and Ledger writer. Authorize the input and any private Message body only for that generation. An offer, Bind, or preflight check grants no input. |

If the operation reaches its authorization point first, preserve its original outcome. If retirement wins or current evidence is missing, no new effect is authorized. Resolve an uncertain commit against the original Command ID or Delivery attempt. Reconcile any valid prior admission and matching late Receipt as evidence of that attempt. Neither a new attachment nor a retry recreates spent authority. Keep the existing Worker reobservation and exact UUID check before native socket writes.

Negotiate any new evidence fields through existing capability handling. During v0.0.3 cutover use matching builds. An older peer or route without the required evidence cannot authorize stock Claude through a weaker fallback. Keep this boundary scoped to the affected attachment so other routes on the Node continue normally. The design reuses existing in-memory observations and Ledger boundaries. It does not propose a schema migration. If implementation needs a new durable authority record, review that storage change separately.

### Explain refusal and support recovery

Use typed failures and existing Delivery deferrals. Distinguish a verified replacement from unavailable or ambiguous attachment evidence. Give localized guidance to verify the intended pane with `azami member show` and check the provider connection with `azami worker status`. For a different attachment that needs placement recovery, direct the authorized coordinator or owning Operator to the existing preview and recovery path. Reverification can qualify a still-authorized current attachment. It cannot make an old preparation or an old input offer current. Keep raw session IDs, proof values and payloads out of diagnostics.

## Risks / Trade-offs

- Stock Claude may expose no source that orders silent changes through the Server decision. Safe refusal can make that launch mode unavailable until the maintainer decides its release scope.
- Extending the final guard must preserve existing writer and reader lock order and bounded waits. Test both orders without holding the guard over remote work.
- UUID-level native input handling protects a different conversation in the sampled states. It cannot replace the generation check when the UUID is reused.
