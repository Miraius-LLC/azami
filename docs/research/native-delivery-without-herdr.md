# Native delivery without Herdr

**Historical design and feasibility record.** The observations below refer to the recorded versions and prototypes. Current work is tracked in the [terminal boundary design](../../openspec/changes/isolate-terminal-host-boundary/design.md). Keep the seat on the same window as its conversation changes.
For a stock agent in an ordinary terminal, the Worker uses the live agent
and its terminal context to follow that window. Claude Code and Codex
receive the whole body through their native routes. A terminal plugin
writes only for an agent kind that has no native route. The direct
delivery contract is the `deliver-directly` change at `d826c0ce`.
[Host plugin boundary](../adr/0018-keep-azami-independent-of-host-plugins.md)

## Dependencies in the current code

The following locations refer to the direct Worker prototype at
`93686c5f`. Its native transport comes after target discovery.

| Dependency | Code |
| --- | --- |
| Each direct offer selects a target from the pane field. A failed native attempt falls through to the host, and retries depend on whether that pane remains in the observation stream. | `apps/worker/src/connection/direct.rs:78–132,135–170` |
| Native delivery first asks the host for identities at the target, then classifies the agent through a Herdr alias. The Claude send resolves a socket through the same target. The default host inventory is empty. | [Worker delivery](../../apps/worker/src/delivery.rs), prototype lines 1063–1147. [Plugin contract](../../packages/plugin/src/worker.rs), prototype lines 219–232. |
| The Worker already owns the Claude process and session verification. Its target lookup still starts with terminal inventory or a foreground process reported for that target. On Unix the Herdr plugin supplies those facts. | [Claude host](../../apps/worker/src/claude/mod.rs), prototype lines 80–125, 194–202 and 983–1077. [Herdr Worker](../../plugins/herdr/src/worker.rs), prototype lines 353–375 and 414–426. [Herdr observation](../../plugins/herdr/src/observation.rs), prototype lines 383–402. |
| A seat binds Node, pane and session. Server observation revisions and input admission looked up that placement by the pane and checked its session. The former Unix owned Codex registration also verified the foreground launcher through the Herdr pane. | [Seat binding](../../domain/formation/src/run/seating.rs), prototype lines 30–40. [Server observations](../../apps/server/src/observations.rs), prototype lines 240–304. [Server registry](../../apps/server/src/workers/registry.rs), prototype lines 664–792 and 1308 onward. [Historical Unix owned launcher registration](https://github.com/Miraius-LLC/azami/blob/c76c90abd2fa8c6d22b955e730c765f830a75f51/apps/azami/src/owned_worker/unix.rs#L250). |

## What the provider evidence establishes

Prior runtime observations, public contracts and the isolated follow-up
below are separate evidence. The complete Herdr-free Azami path remains
unverified.

| Source | Observed or documented | What still needs verification |
| --- | --- | --- |
| Claude per-process registration and messaging peer | In two isolated macOS runs of stock Claude Code 2.1.348 without Herdr, the PID registration identified a session and a socket. The socket peer matched the process and user. Native Task and Message fixtures reached the addressed fork once, with correlated prompt-hook reports. The original conversation remained able to receive input. Earlier plain Claude launches exposed a generated ID and live peer before a prompt, in the same terminal across two launches. | The record identifies a route for the verified process. It does not say which fork took over a window. Worker/Server integration, Linux behavior and other socket layouts remain unverified. [Claude lineage trial](claude-seat-lineage.md#isolated-observations) · [Plain Claude startup](agent-seat-reconnect.md#isolated-claude-restart-follow-up) |
| Claude lifecycle hooks | `SessionStart` gives a session ID and a source such as startup, clear, resume, fork or compact. The recorded resume hook could precede the updated PID registration. In the sampled clear, PID and socket stayed the same while the conversation changed. Returning to A allowed input addressed to A again. | Use the event to refresh the known launch and check the current peer. The event alone proves neither a live destination nor that a different UUID should inherit the seat. The observed ordering does not cover a switch during an input attempt. [Claude hooks reference](https://code.claude.com/docs/en/hooks#sessionstart) · [Observation trials](../../openspec/changes/archive/2026-12-28-observe-claude-session-start/design.md#provider-evidence) |
| Codex App Server | A live thread was addressable through the private App Server queue before its first turn, without a rollout or a Herdr session ID. A separate stdio trial on Linux and macOS exercised `thread/start` and `turn/start` on the exact thread. The API supports explicit start, resume and fork, and lists loaded threads. A root session ID can be shared across forked threads. | The loaded list is process inventory. It does not identify the thread selected in a separate stock TUI. Use the exact thread ID returned to the Azami owner, with one owner connection. The existing installed Azami acceptance runbook still uses Herdr for seating. [Fresh seat trials](codex-fresh-seat.md#observed-behavior) · [App Server frames](codex-app-server-turn-order.md#observed-sequence) · [App Server protocol](https://learn.chatgpt.com/docs/app-server) |
| Codex lifecycle hooks | In idle stock Codex 0.177.4 and 0.178.0, the probe saw no `SessionStart`, `UserPromptSubmit` or rollout before the first prompt. The prompt-started case produced hooks carrying the session ID. | A hook can identify the conversation that ran and correlate a Receipt. It cannot bootstrap an idle stock TUI for its first automatic Task on the tested builds. [Fresh seat trials](codex-fresh-seat.md#observed-behavior) · [Codex hooks](https://learn.chatgpt.com/docs/hooks#sessionstart) |

## Design

Reuse the Worker observation stream and the current opaque target field.
The Server owns the Member placement. The Worker reports the current
native conversation at that target. A plugin can map its pane to the
same target for selection and display. The target identifies the window
or verified live process, while the native destination can change on
each submission. Current evidence can be refreshed outside the Server
write. The Worker also uses the same target for Member commands, so a
known caller can reply or report while the destination observation
refreshes. Keep one placement and one Delivery row per addressed item.

Start with stock Claude Code in an ordinary terminal. Its lifecycle hook
gives the Worker the candidate ID and caller, and the existing process
registration and native peer identify the route. A verified Claude
process instance is enough to represent the window through an in-process
clear or resume. To follow a foreground replacement on a normal terminal,
use the same live controlling terminal and confirmed foreground process.
A plain terminal and a Herdr pane are alternate sources for that same
window relationship. A reused terminal path, PID number or matching
transcript by itself is insufficient to identify that relationship.
[Claude registration trials](claude-seat-lineage.md#what-each-signal-establishes)

Use stock Codex after the first hook once the Worker can associate its
exact thread with the live terminal and find a native queue endpoint.
Start with the existing stock session queue and the provider's available
App Server route. An Azami-owned App Server is an optional source of
earlier and stronger observation. It is not required for ordinary stock
launches that have a verified route.

### Stock Codex profiles

The current Worker selects the App Server using its own `CODEX_HOME`.
It uses the local daemon socket when available and otherwise starts a
stdio App Server in the Worker environment. In the isolated profile
control, the same live thread ID returned `thread_missing` when the
Worker used an empty profile. With the matching profile, the native
queue delivered all 5,900 bytes once, the agent replied, and the unsent
draft stayed in the editor. Both trials used a manually reported thread
ID. A historical Codex transcript separately confirms a 5,945-byte
native queue input by its client ID format. The transcript does not
identify the App Server transport. See experiment record `ebf8a080`
(`docs/experiments/formation/direct-delivery-live-windows.md`).

For the stock Codex phase, have the core hook report the exact thread
ID and either the process's effective `CODEX_HOME` or a provider
endpoint that serves that thread. A hook command can inspect its own
inherited environment, subject to verification with a stock launch.
The Worker verifies that the reported endpoint serves the live thread
before sending. If resolving from the reported home, use that home for
both discovery paths and any supported stdio launch. Keep the route
local to the Worker and replace it when the thread or endpoint changes.
The report requires no pane information. An unavailable endpoint or
unverified association leaves the item waiting.

Verify this with a stock launch under a different `CODEX_HOME` from
the Worker. Require the first user-turn hook to discover the correct
thread and queue automatically, then reproduce the full-body round trip
and draft preservation. Retain the matching-home case and verify that
an unrelated profile cannot receive the item. The first-turn limitation
still applies.

For a plain Codex launch with no first-turn hook, an automatic first
item needs a reachable App Server serving that TUI and a positive
association between the TUI and its exact current thread. A private
App Server connected to one TUI demonstrated the transport in the fresh
seat trial. A shared daemon needs its own client-to-thread evidence.
The loaded-thread list alone cannot supply it. Until a stock launch has
that association, show the window as waiting for its first provider
session and queue its work. An ordinary first user turn can establish
the association via a hook. To deliver that very first turn
automatically with plain `codex`, the provider or a supported startup
integration must publish the association and reachable queue before
the first prompt. A documented connection to a private App Server can
serve as an early-ready option while the ordinary launch path remains
supported. No dummy prompt, terminal write or Azami-only launcher is
required as the general path.
[Fresh Codex seat](codex-fresh-seat.md#observed-behavior)
· The proposed owned-only rule in ADR 0017 would need to be updated
when accepting stock Codex for Member work. Keep the required seat
verification through the current native route.
[Owned Member sessions](../adr/0017-own-member-sessions.md)
· [App Server protocol](https://learn.chatgpt.com/docs/app-server)

### Separate conversation reporting from pane reporting

A separate agent hook owned by the Herdr plugin is acceptable when
it keeps terminal behavior with the plugin. The Azami lifecycle hook
reports the provider, exact conversation ID and lifecycle transition
to the existing local Worker. It reads no Herdr configuration or
environment. A lifecycle report refreshes the provider observation.
Claude's verified native peer and the owned Codex App Server still
supply the live route, including before a Codex first-turn hook. The
existing prompt hook continues to report accepted Delivery evidence.

The plugin owns the optional relation between a conversation and a
pane, including registration, removal and terminal writes for kinds
without a native route. Join reports by provider and exact conversation
ID within the same local Worker and live process or provider owner. In Codex use the exact
thread, since related threads can share a root session ID. Either
observation can arrive first. A missing, conflicting or late pane
report leaves native delivery usable. An old pane report cannot
replace a current association or change the seat. A plugin disable or
removal withdraws its pane associations and removes only the hook
registrations it owns.

Prefer the plugin's existing inventory and observation subscription for
the pane relation. A launch with an already known exact conversation
can be associated there without another provider command hook. Where
the subscription cannot learn the conversation at startup or a switch,
the plugin may install its own hook to update the same observation.
An optional hook reports the relation once at startup or a verified
resume, clear or selected fork. Compaction of the same conversation
needs no new report. Pane removal, loss of observation and plugin
disable clear the relation through the existing lifecycle. An end
event can clear it sooner when available. Where a provider emits no
early switch signal, leave the pane relation unavailable until the
plugin can establish it. It does not need a prompt-by-prompt poll or
a prompt hook.

### Hook execution, trust and cost

- **Claude Code.** The hook reference says distinct matching command
  hooks can run in parallel. Interactive settings hooks are subject
  to workspace trust, so two commands in the same trusted scope do
  not inherently mean two workspace prompts. Enabling a separate
  provider plugin can still be an explicit install action. Order
  the two reports independently.
  [Hooks reference](https://code.claude.com/docs/en/hooks#workspace-trust)
  · [Hook configuration scopes](https://code.claude.com/docs/en/hooks-guide#configure-hook-location)
- **Codex.** Matching command hooks from separate sources can run
  concurrently. Each unmanaged definition has its own trust state,
  including plugin hook review. Two new definitions can require two
  review decisions, even when the UI lists them together. Adding an
  optional hook may therefore require approval after the core hook
  was already approved. Prefer the existing pane observation to avoid
  that extra definition. If a separate hook is needed, use an
  independently owned registration source so plugin enable or removal
  leaves the core hook definition and its trust entry in place.
  Reports never wait for one another. The isolated Codex run below
  confirmed that trust is checked separately for each definition.
  [Codex hooks](https://learn.chatgpt.com/docs/hooks#review-and-trust-hooks)
  · [Codex 0.179.0 hook discovery](https://github.com/openai/codex/blob/rust-v0.179.0/codex-rs/hooks/src/engine/discovery.rs)
- **Cost and evidence.** A second command on every prompt would add
  one handler invocation per matching prompt, plus its launcher
  overhead and any synchronous wait. A lifecycle-only command adds
  invocations only when an association may change. The subscription
  path adds zero hook processes. These are invocation counts.
  Wall time and the exact interactive review sequence were not measured.

### Isolated follow-up on macOS

The fixture ran installed Claude Code 2.1.353 and Codex 0.179.0 in
disposable homes and a temporary working directory. No Herdr or Azami
Server, Worker, Ledger, or real model credential was used. A process
sandbox denied outbound IP connections and protected the ordinary
home. Two distinguishable command hooks recorded just their label,
event, source and conversation ID. For Codex the harness recorded
trust through `hooks/list` and exercised trust for zero, one and
two fixture definitions.

| Arm | Observed | Limits |
| --- | --- | --- |
| Plain Claude, two lifecycle hooks | Both hooks ran once at startup and once after an interactive `/clear`. The local PID registration changed to the new conversation ID on the same process. | Both handlers used the same disposable settings scope. Neither handler depended on which one ran first. |
| Claude with an explicit fixture socket | The same process, registered socket path and inode survived `/clear`. Each of two native writes verified the socket peer PID. The marker before clear and the marker after clear each produced one `UserPromptSubmit` for the respective conversation ID. The two lifecycle hooks each ran once on startup and on clear in this arm too. | This proves addressability in the explicit-socket fixture. The plain-launch arm verified registration and hooks without a native write. No Azami receipt or seat transfer ran. |
| Codex App Server, two lifecycle hooks | Both definitions initially appeared as untrusted. `thread/start` produced an ID found by `thread/loaded/list` and zero hook calls before input in all three arms. On the first turn, trusting only the first definition ran just that handler. Trusting both ran each once and both named the created thread. | Trust entries were set only for the disposable definitions. This readout does not establish the number of interactive dialogs or identify a thread selected by a different TUI. The first turn exercised hooks without completing a model response. |

The first Claude attempts stopped at invalid fixture MCP configuration,
workspace trust and the synthetic key prompt. The successful arms used a disposable trusted fixture directory and
synthetic token. The native arm allowed Unix socket traffic for the
explicit fixture endpoint while IP networking stayed blocked. The
Claude hooks completed in both orders across the runs. Hook order is
deliberately unused. The full Azami delivery and seat transition
remain implementation acceptance cases.

### Replace the five direct pane reads

These locations are from develop at `2f4844bc`. None of the five
reads runs in the provider hook itself. The common hook entry in
[Azami main](../../apps/azami/src/main.rs) at lines 137–204 already
takes the session ID from the provider payload.

| Read | Current responsibility | Where it belongs |
| --- | --- | --- |
| [`main.rs:2328`](../../apps/azami/src/main.rs) | `MemberConfiguration::capture` selects the caller's target for ordinary Member CLI operations, including Prepare and wait. | Resolve the caller through the verified native launch and current Worker placement. A legacy pane association can come from the plugin observation. The CLI selection stays in Azami. |
| [`managed_claude.rs:606`](../../apps/azami/src/managed_claude.rs) | `ManagedTerminal::connect` opens the managed-parent relay after the startup hook has reported the child conversation. The hook itself is the startup report at lines 99–115 and 207–211. | Keep the child/parent and session lifecycle on the existing managed relay. The plugin can learn the optional pane association on start or switch. It does not handle restart claims or acknowledgement. |
| [`owned_mcp.rs:724`](../../apps/azami/src/owned_mcp.rs) | `Launch::for_supported_worker` requires a pane to register the Codex owner and tools. It is launcher setup. | Reuse the owner channel and the exact selected App Server thread. The plugin may separately publish its pane relation. The provider hook is unnecessary for owner readiness. |
| [`worker_service.rs:1060`](../../apps/azami/src/worker_service.rs) | Service plan checks the configured provider and, for an inferred default, the invoking pane. | Let optional plugin setup verify its host endpoint using its existing logic. Worker setup is independent of panes and agent lifecycle hooks. |
| [`worker_service.rs:1577`](../../apps/azami/src/worker_service.rs) | Initial or incomplete service registration repeats that provider check. | Use the same optional plugin setup check. Service installation has no agent hook dependency. |

### Smallest plugin contract

The existing `TerminalHost` and `WorkerHost` observations and
`submit` can carry the optional pane relation and terminal action. An
agent hook installed and maintained by the plugin can update its own
observation source. The Server needs neither another RPC nor a second
Delivery target. The Worker owns the existing native checks and the
plugin supplies only terminal facts.
[Worker host contract](../../packages/plugin/src/worker.rs)

At `2f4844bc`, `Plugin::register` exposes only the Azami
server-start callback. It cannot manage provider hook registrations.
If Azami setup must manage an optional hook, use the plugin setup
registration lifecycle proposed by the terminal-boundary work
(enable, disable and remove) for one plugin-owned registration.
Keep the provider-specific handler and its ownership rules inside
that registration. If that lifecycle is unavailable, the smallest
addition is an optional setup contribution with those three actions.
Bundle or register a provider hook only where the current host
observation cannot supply the relation. There is no need for a generic
agent event bus or a new per-prompt callback.
[Plugin contract](../../packages/plugin/src/lib.rs)
· [Terminal boundary design](../../openspec/changes/isolate-terminal-host-boundary/design.md)

### Follow the window automatically

- **In-process clear or resume.** A new hook can arrive before the
  registration updates. Refresh the same verified process and native
  endpoint until the current ID is confirmed, then update the destination
  of the existing seat and deliver waiting items. The old conversation
  does not keep a separate seat. A compaction with the same current ID
  keeps the route. The Claude trials show why a stable PID and socket
  identify the window anchor and why their UUID still needs refreshing.
- **Replacement in the same terminal or pane.** Follow the process
  that actually becomes the verified foreground agent. The placement
  and waiting queue stay with the window. The next confirmed destination
  picks up delivery and can reply from that seat. Reconnect refreshes
  the route the same way. A disconnected window has no live recipient
  until such a target appears.
- **Fork with both A and B alive.** If B actually becomes the active
  conversation of the same window, follow B. Otherwise deliver to A,
  the verified current conversation, even when B is a live background
  fork or in another terminal. Tell the sender once through the
  existing outcome or status that the item went to the current conversation
  and the fork did not take over. Use actual foreground or
  provider-selected evidence for a subsequent change. If A is gone
  and the same window has a unique live foreground successor, use it.
  A fork elsewhere does not create an eligible window by itself.

This is a destination refresh under the existing seat. It requires
no Member rebind, confirmation or new workflow. Waiting for the current
route to resolve keeps the body available. It does not block the use
of an already verified still-current destination. A→B→A updates the
same seat three times. Send to the current conversation at the next
attempt, with the original Delivery reference. A late valid
turn-started hook for that reference still stops retrying the item.
The Claude runtime evidence does not establish atomic ordering of a
stock switch and an in-flight send. The direct delivery design accepts
that a lost outcome can repeat an input.
[Claude lineage observations](claude-seat-lineage.md#isolated-observations)
· [Claude attachment evidence](../../openspec/changes/archive/2026-12-30-fence-claude-conversation-attachments/design.md#v003-release-decision)

### Submit on one route for the agent kind

Choose the route before attempting input. Claude Code and Codex use
native submission even if the route is temporarily unavailable,
definitively refuses input or produces an uncertain outcome. Keep the
same item and short Delivery reference on retries. The Worker retries
on the native route with the current conversation and existing
backoff. A correlated prompt hook reporting turn start ends retries.
Transport acceptance and turn start stay distinct. If the native route
continues to be unavailable, keep the item waiting and report the reason
once through the existing sender outcome path. Use the same route rule
for Messages, Tasks, cancellations and Reports.

For a kind with no native route, a terminal plugin can write the body
in the current pane with its existing submit operation. Do not move a
Claude or Codex input to that route. Remove the prototype's
Boolean false-to-terminal path at dispatch. A Herdr pane observing a
native conversation changes display and selection only. It cannot
trigger a second Delivery.

### Keep old names at compatibility boundaries

- Move the Herdr alias table and alias interpretation to the plugin.
  Native delivery should use the verified provider and its transport
  directly. Remove core calls to `resolve_herdr_alias` in Worker
  delivery and observation. [Runtime catalog](../../packages/agent-runtime/src/catalog.rs),
  prototype line 47. [Worker delivery](../../apps/worker/src/delivery.rs),
  prototype lines 1081 and 1359. [Worker observation](../../apps/worker/src/host.rs),
  prototype line 690.
- Preserve `different_herdr` where already serialized, including the
  local reconnect reply, existing CLI error code and protocol enum
  names and numbers. Use neutral naming for new core behavior. Retire
  old values through the existing protocol process when applicable.
  [Reconnect reply](../../apps/worker/src/reconnect.rs), prototype lines
  56–76 and 249–266. [CLI code](../../apps/cli/src/member_current.rs),
  prototype line 109. [Formation protocol](../../packages/protocol/proto/azami/v1/formation.proto),
  prototype lines 491 and 517.
- Keep `herdr:claude` and `herdr:codex` readable as existing source
  namespaces in stored bindings and historical observations. Preserve
  the exact binding when an existing client still uses it. New native
  target identity should carry the provider and owned launch directly.
  The historical prefix grants no authority. Claude compatibility codec, `apps/worker/src/claude_binding.rs`,
  prototype lines 5–21. [Herdr observations](../../plugins/herdr/src/observation.rs),
  prototype lines 687 and 1188–1202.

## First step

1. Start one stock `claude` conversation in an ordinary macOS terminal with Herdr disabled.
2. Use its lifecycle hook and verified native peer to publish that terminal as a Worker target.
3. Send one full Message and confirm one input, one turn Receipt and a reply from the same seat.
4. Clear the conversation and repeat without reseating. The Worker should use the new conversation in the same terminal.
5. This proves a pane-independent round trip and automatic following. Extend the same path to Tasks, Reports and stock Codex.
