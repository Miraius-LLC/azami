## Context

Antigravity CLI supplies `conversation_id` to its [status line command](https://antigravity.google/docs/cli/statusline/) and [terminal title command](https://antigravity.google/docs/cli/title/). Herdr's [Antigravity integration](https://herdr.dev/tui/docs/integrations/#antigravity-cli) learns the ID from `PreInvocation`. That hook can arrive only after the user sends a prompt, which is too late for a Member command that runs after a conversation switch. An unsigned-in disposable profile reached sign-in. It did not establish the ordering or reliability of either command in a live conversation.

## Goals / Non-Goals

- Support Task reads and Reports from a verified Antigravity Member using the existing seated CLI.
- Keep the user's old seat inaccessible when the same pane and process select another conversation.
- Keep automatic Delivery isolated by target on a mixed-runtime Node.
- Limit this phase to manual Member work. Shared Server integration, terminal input, Receipt hooks, setup automation, and a new credential or seat model are outside this change.

## Decisions

### Qualify current conversation evidence before implementation

Use the Windows Worker [manual-phase proof boundary](../support-native-windows-worker/design.md#prove-live-identity-before-enabling-member-commands). The qualification probe is read-only from Azami's perspective. It does not issue a seat claim, Member credential, input permit, or work command. On a separately authorized disposable signed-in profile, collect only the ID and attachment evidence needed to compare the active conversation with Herdr's live pane and process. Test `statusLine` and `title` independently, including the time between the completed switch and the first callback. Start with a local, standalone TUI.

The provider signal must prove the current conversation or invalidate the old binding synchronously enough for each Member operation to reject A once the TUI has switched to B. A callback that eventually reports B leaves a stale A window. A timestamp, freshness TTL, intact PID, terminal title string, historical transcript, or last `PreInvocation` ID cannot close that window. Treat callback data as a lead unless an authoritative current read or ordered invalidation closes it. Capture B without submitting a prompt in B. Probe `/resume`, same-pane process replacement, a second pane, disconnect and delayed callbacks. Also test Agent View switching or exclude that mode if its attachment cannot be verified. Stop the manual stage if the qualification cannot prove the supported mode safe.

### Share seated authorization with the Windows manual phase

Reuse the existing local provider observation, `member_binding_at`, binding-scoped discovery, and Member preparation and exchange. Keep the binding scoped to the authorized pane, live process and current conversation. Use the Worker generation and existing seat revision to detect invalidated evidence. Recheck current evidence at the authorization boundary for reads and mutations. A preparation produced before a switch cannot authorize an operation begun after it. Reject before returning protected Task content or dispatching a Result mutation. Do not fall back to cached seat selection or another credential. For an operation already committed before a switch, retain its existing outcome and recovery semantics.

Share the authorization and negative tests where the existing provider interface already supports both paths. Provider evidence remains provider-specific. Windows uses the same-logon checks from its own design and has no automatic Delivery capability for the manual Worker. Antigravity can coexist with eligible providers on one Node, so its exclusion is per target, not a change to the Worker's connection capabilities.

### Decline automatic handoff before reserving input

Resolve Antigravity as a known runtime with an empty native route list after the live evidence gate passes. Use the existing per-target route selection and deferred Delivery behavior before requesting input admission. A server offer on a mixed Node can still reach the Worker. It is not an input permit. A manual-only target does not call the provider or register a Receipt hook. Retry and recovery use the same restriction. Leave the Worker's offers subscription, input policy for eligible routes, and Receipt path available for Claude Code and Codex. Persisted Tasks and manual Reports keep their existing semantics.

### Keep the existing architectural decision

No new ADR is needed for this phase. [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md#binding-scoped-member-discovery) already owns binding-scoped Member discovery and credential trust. [ADR 0004](../../../docs/adr/0004-delivery-and-state.md) owns Delivery evidence. [ADR 0006](../../../docs/adr/0006-plugins.md) owns the integration boundary, and [ADR 0016](../../../docs/adr/0016-native-windows-worker.md) establishes a manual-first precedent. Revisit the ADR decision if qualification requires a pane-independent seat, a new credential authority, or a different transport contract.

## Risks / Trade-offs

- **An idle switch can race with either callback.** Reject stale or ambiguous evidence and keep the role guide available if the manual phase cannot ship.
- **One runtime has no automatic route on a shared Worker.** Follow existing deferred Delivery behavior for that target and verify that neighboring Members continue receiving Deliveries.
- **A shared server can outlive a pane.** Treat the pane attachment and current runtime session as separate evidence. A detached or ambiguous attachment is unavailable for this phase.
