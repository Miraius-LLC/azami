# Design

## Context

At `b5b8373e`, `azami-plugin-herdr` depends only on `azami-plugin`
among workspace crates. `azami-worker` uses the public contract. The
`azami` executable is allowed to link the bundled adapter, but its
launcher, MCP, managed Worker and Member entry modules also name the
adapter's types. The dependency graph is acyclic. Knowledge of agent
identity and terminal implementation still crosses the boundary in
both directions.

[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md) reserves
bundled plugin wiring for the executable and puts Herdr I/O in the
adapter. [ADR 0006](../../../docs/adr/0006-plugins.md) supplies the public
Rust contract and keeps external plugin compatibility separate. The
existing Claude and owned-launch methods extend the meaning of that
contract beyond terminal services. [ADR 0008](../../../docs/adr/0008-separate-formation-from-integration.md)
separates Formation from Integration. This extraction preserves that
division and introduces no new Formation or Integration policy.
[ADR 0017](../../../docs/adr/0017-own-member-sessions.md) gives Herdr
presentation, the foreground Azami process ownership of the provider and
conversation, the Worker publication of verified launch evidence, and
the Server control of placement. The current Herdr launch registry
implements part of the latter two local responsibilities.

## Goals and scope

Use one terminal contract for observable facts and guarded actions.
Keep agent identity, local ownership verification, and Delivery
decisions in Azami. Only an executable composition module should need
the concrete bundled adapter. Preserve the CLI, wire and Ledger
contracts, platform behavior, runtime support and existing authorization
checks. Keep the existing crate layout, provider protocols, trust model
and plugin installation mechanism.

In this design, core means Azami's native agent and Worker code, plus
the Server for placement and durable Delivery. The hook runtime in
`packages/core` keeps its existing responsibility.

## Responsibility by symbol

| Current code | Destination | Responsibility |
| --- | --- | --- |
| `plugins/herdr/src/worker.rs` `HerdrWorkerProvider`, and `observation.rs` subscription and `verified_foreground` host query | Plugin | Resolve and authenticate the Herdr endpoint, read inventory and ordered deltas, return the pane's foreground process and terminal instance, and translate terminal commands and replies. Split the host query from its agent ownership comparisons. |
| `plugins/herdr/src/windows_owned.rs` `PaneProcessInfo` and the Herdr request/reply part of `Ownership::verify` | Plugin | Speak Herdr's Windows endpoint protocol and correlate its pane response. Keep the terminal endpoint distinct from Azami's private channels. |
| `packages/plugin/src/worker.rs` `TargetId`, `PaneObservation`, `ObservationSubscription`, `ObservationChange`, `ContinuityLost`, `Submission`, `SubmissionOutcome` | Public contract | Define pane identity, observation freshness and a conditional terminal operation with a typed result. Preserve the existing guarded submission semantics. Keep a host session token opaque wherever a host can enforce it. |
| `WorkerHost` `claude_reconnect`, `confirm_claude_reconnect`, `capture_claude_hook_caller`, clear/prompt methods, and provider-specific interpretation in `member_binding_at`, `native_sessions_at`, `native_socket_with_identity`, `receipt_session_match` | Core | Resolve conversation identity, socket ownership, hook lineage and current binding. Expose host facts through the terminal contract. Use the current runtime diagnostics and never turn a display label or an unverified socket path into authority. |
| `observation.rs` `ClaudeLaunches` and `ClaudeReconciliation`; `worker.rs` `resolve_claude`, `verify_claude_registry`, and `matches_claude_session` | Core | Interpret registration, transcript, clear/resume, current foreground and predecessor evidence. Core owns history, ambiguity and recheck policy. Herdr supplies the pane and terminal-instance observations. |
| `owned.rs` `Launches`, `Registration`, `Peers`, `OwnedLaunchVerifier`, `track_owned_codex`; `windows_owned.rs` `Process`, ownership checks, Azami rendezvous/listen/connect, and launch lifetime | Core | Keep private channels, verifier and launch registry together with native owner/MCP supervision. Bind the launch to the verified owner, provider and tool peers. Recheck, revoke, and publish within the exact Worker generation. Use separate platform implementations for the OS operations. |
| `ObservationUpdates::owned_launch`, `continuity_only`, `foreground_claude_launch` and `OwnedLaunch::connection_generation` | Core | Merge verified local evidence into observations before the existing Worker report. The terminal adapter never attaches Worker generation or a seat verdict to a pane. |
| `apps/azami/src/{owned_worker,owned_mcp,owned_codex,managed_worker}.rs` | Core callers | Use the core-owned channel and verifier types plus the public terminal contract. Use the same native ownership policy from the foreground and managed Worker entry points. |
| `apps/azami/src/main.rs` and Herdr-specific picker, setup, and service wiring | Composition | Put the concrete provider activation, platform adapter selection, socket discovery and genuinely Herdr-specific presentation and setup bindings behind one composition module. Pass trait handles and configuration to native Worker and CLI paths. Move Herdr-specific presenter/setup calls under this module or inject callbacks from it. |

## Decisions

### Public terminal facts and actions

Keep the public contract in `packages/plugin`. Evolve the existing
`WorkerHost` and its observation types in place. The following is a
shape for the boundary, using illustrative names for the new fields.
It does not require a separate trait for each operation.

```rust
struct ForegroundProcess {
    terminal: TerminalInstance,
    pane: TargetId,
    process: ProcessInstance,
}

struct ProcessInstance {
    pid: u32,
    birth: ProcessBirth,
}

trait WorkerHost: Send + Sync {
    fn observe(&self) -> HostFuture<'_, Result<ObservationSubscription, HostUnavailable>>;
    fn foreground<'a>(
        &'a self,
        pane: &'a TargetId,
    ) -> HostFuture<'a, Result<Option<ForegroundProcess>, HostUnavailable>>;
    fn submit<'a>(&'a self, request: Submission<'a>) -> HostFuture<'a, SubmissionOutcome>;
}
```

`TerminalInstance` identifies the observed live terminal incarnation.
It changes on replacement even when the path and pane ID are reused.
`ProcessBirth` is an opaque equality key from an OS process observation.
A PID by itself cannot establish continuity. Preserve pane upserts,
removals and the subscription's explicit gap/disconnect outcome. A
terminal without a positive observation for a required check returns
unsupported, missing or unavailable through the existing typed
diagnostic path. A label, a cached snapshot or an absent capability
cannot satisfy the check. `submit` retains its host-enforced
precondition across both typing and submission. When a terminal action
can run but its effect cannot be determined, the Worker handles
reconciliation using the existing uncertain outcome. The native resolver
keeps producing the existing binding IDs and normalization byte for byte.
A terminal operation token stays local to its adapter and does not
become a Formation binding or a persisted provider identity.

Keep separate evidence at each boundary. The native Worker derives
verified local observation and launch evidence. The Server keeps
`MemberBinding`, `BindingRevision`, the placement event and the Node
authorization gate. The [seat reconnect design](../reconnect-member-seat/design.md)
retains its predecessor proof and recovery rules.

The companion [owned Delivery design](../deliver-tasks-to-owned-codex/design.md)
places opaque recorded Bind evidence in Formation as
`NativeHook { session_id, token_digest, native_session_id }` or
`Owned { session_id, revision_digest }`. It places construction and
interpretation of external owned session IDs in `packages/protocol`,
re-exported by the client for the Worker and CLI. The Server adapts the
existing Bind fields after live placement is verified. The Ledger codec
preserves the existing fields and versions. Reuse those types at those
boundaries. The plugin deals only in terminal facts and its own opaque
operation tokens. This extraction needs neither another evidence enum
nor another wire representation.

### OS process and channel ownership

The adapter authenticates its own terminal endpoint and observes which
process is foreground in a pane. Azami verifies that this process
matches its pinned OS process or fresh native observation, including
the terminal incarnation, before it derives seat or ownership evidence.
Keep the existing trust for enabled in-process adapters. An adapter
observation alone grants no Server authority.

- On Linux, keep Unix peer credentials, UID, process start/ancestry and
  executable identity checks in Azami's native implementation. On
  macOS, keep the corresponding peer PID/UID and BSD process-start
  observation and image checks. The adapter's OS code can authenticate
  the Herdr socket peer for its own terminal observations. Correlate
  both sides using the verified process incarnation before publishing.
- On Windows, keep Azami's local named pipe, peer PID, pinned process
  handle, birth time, image, SID and logon authentication comparison in
  the native implementation. Herdr still authenticates the terminal
  endpoint and supplies fresh `pane.process_info` facts. Preserve the
  current liveness, ancestry, deadline, reply correlation and local pipe
  access restrictions.
- Keep the owned relay ACK boundary, stream ownership, cancellation and
  EOF handling in the core-owned supervisor. Preserve the fresh
  handshake, current provider image and same-process checks before
  publication, the registry's no-reuse rule, and the rechecks before
  Prepare/Execute and response release. Withdrawal cancels local work
  and closes the tool stream. Worker reconnection cannot republish the
  old launch in a new generation. Keep the Server's existing
  ordering of withdrawal, protected response release and commit.
  Claude clear/resume, repeated IDs and same-ID compaction continue to
  follow their own verified lifecycle and existing delayed Receipt rules.

Use the executable's existing native launcher/relay modules for
private channels and local supervision, and the existing
`apps/worker` native modules for observation and Delivery policy.
Move shared predicates into the existing native owner that can serve
both consumers through their current dependency. Keeping the verifier
inside Herdr behind an ownership-shaped trait would reduce the first
diff, but would leave terminal adapters responsible for agent semantics
and make a second adapter reimplement them. Use the terminal-facts
boundary. No additional crate or service is needed.

## Migration and verification

Transfer existing tests with their behavior. Compare the same
observable outcome before and after each move. In particular, use the
existing Worker observation and reconnect fixtures as the initial parity
checks, then exercise the normal launch and Delivery entry points.
Compare typed refusals, absence of input on refused paths, and unchanged
Ledger state where the operation is rejected. This proposal records future verification.

| Order | Change | Verification |
| --- | --- | --- |
| 1. Before connecting automatic Task Delivery | Extract the common foreground query and move owned rendezvous, OS verification, launch registry and verifier out of Herdr. Inject the host through composition. Attach verified launches to the existing Worker report inside Azami. Move only the owned launcher, MCP and Worker call sites needed for this connection. Preserve stock Codex rollout policy. | Existing Linux and macOS foreground and managed fixtures and the Windows standard-user foreground/pipe fixture. Check initial handshake and MCP tools, wrong peer or image, mismatched pane or logon, PID reuse, dead owner/tool channel, old generation in the first reconnect snapshot, Prepare/Execute and response release after loss. Check cancellation of the relay and unchanged Server gate outcomes on SQLite and PostgreSQL. Keep a no-op fake host case that cannot publish a valid launch. |
| 2. Connect Delivery through the qualified owned route | Land the owned boundary alongside current Delivery work before enabling the route. Keep the new Delivery policy on the core-owned provider connection. Order console/model turns, authorization, admission and the correlated turn-start Receipt there. Terminal presentation continues through its host contract. Follow the [automatic Delivery design](../deliver-tasks-to-owned-codex/design.md) for capability negotiation, qualification and stock retirement. | Verify no input before admission, no duplicate input on lost reply, refusal on withdrawal, expired lease or ineligible owner, reconciliation using the original identity, and the existing eligible routes on a mixed Node. Run that change's platform and workflow gates before retirement. |
| 3. After the owned route is connected | Move Claude-specific observation, clear history, reconnect, native socket resolution and hook verification into the native Worker. Remove the provider-specific public methods once their consumers have moved. Keep the currently shipping CLI and Worker generation behavior while making this move. | Reuse reconnect and Claude attachment fixtures for clear/resume, duplicate or delayed hooks, A-to-B-to-A, compact, ambiguous panes and unknown proof. Check old Member authority invalidation, current-matching delayed Receipt recording once, exact-target guarded submission, typed failures and explicit manual recovery on both applicable backends. |
| 4. Finish composition cleanup | Move remaining Herdr naming, picker actions, setup and service-specific configuration to composition. Remove transitional helpers and the provider-neutral callers' concrete imports. | Exercise setup and manifest lookup, picker actions and shutdown for Herdr. Build the native path with a terminal fixture that uses only the public trait and verify that unavailable actions stay unavailable. |

Move each data producer with its consumer or keep a one-step private
conversion at composition during migration. Do not add a second source
of live authority. Leave existing time budgets, ordering and wire IDs
in place. A fallback to display text would change security and release
behavior.

## Dependency checks and replacement

Keep the existing `DEPENDENCY_RULES` checks for all target, optional
and development edges. They already enforce the Herdr-to-plugin and
Worker-to-public-contract direction. The executable has an unrestricted
row and the checker cannot see module-level imports or domain knowledge
embedded in a public trait. After conversion, add a narrow check in the
existing workspace checks for concrete `azami_plugin_herdr` paths in
non-composition production modules of the executable. Include qualified
paths and re-exports in the check. Keep the composition exports typed as
public terminal handles or callbacks. Review public contract changes for
agent, Server and Ledger semantics. The terminal fixture in stage 4
checks substitution at the actual native workflow entry point.

To replace Herdr, implement pane inventory, foreground and incarnation
queries, guarded terminal operations, and installation/presentation hooks
for the other terminal. Select that implementation in composition and
qualify the required evidence and input capabilities on each OS. The
existing native provider, MCP, Worker observation publisher, seat and
Delivery code remain reusable. A terminal that cannot prove foreground
ownership or enforce a guarded action offers only the capabilities it
can verify. Durable Team, seat, Result and Receipt formats remain
terminal-independent.
