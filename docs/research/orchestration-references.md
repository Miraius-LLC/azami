# Orchestration references

This survey compares public implementations against the boundaries Azami needs
for Formation, session lifecycle, extensions, and remote clients. Commit dates
are the committer dates recorded by Git. Each license identifier comes from
the root license file at that revision. Implementation and test observations
come from reading the pinned source. No upstream builds, tests, or services
were run. A test observation describes what the test asserts.

The dispositions refer to design ideas. **Adopt** means use the idea in
Azami's own design. **Adapt** means change the idea to fit Azami's contracts.
**Reference only** identifies a comparison point. **Reject** excludes a
specific design from the proposed scope.

## Formation Engine

### ccswarm

[ccswarm repository](https://github.com/nwiizo/ccswarm) · [`2d4f7c7434e1ac1280a8dfb808ae32885803759a`](https://github.com/nwiizo/ccswarm/commit/2d4f7c7434e1ac1280a8dfb808ae32885803759a) (2026-11-07) · [`MIT`](https://github.com/nwiizo/ccswarm/blob/2d4f7c7434e1ac1280a8dfb808ae32885803759a/LICENSE).

**README.** The default workflow proceeds through planning, a review quorum,
implementation, review, and fixes. The README describes evidence-bound
acceptance and checkpoint recovery as future work. [`README.md`](https://github.com/nwiizo/ccswarm/blob/2d4f7c7434e1ac1280a8dfb808ae32885803759a/README.md)

**Implementation and tests.** The flow model declares stages and
conditional transitions. The runner enforces a total stage budget and
a per-stage visit budget. In-file tests cover a cyclic route bounded by
its visit count. [`crates/ccswarm/src/workflow/flow.rs`](https://github.com/nwiizo/ccswarm/blob/2d4f7c7434e1ac1280a8dfb808ae32885803759a/crates/ccswarm/src/workflow/flow.rs)
[`crates/ccswarm/src/workflow/cycle.rs`](https://github.com/nwiizo/ccswarm/blob/2d4f7c7434e1ac1280a8dfb808ae32885803759a/crates/ccswarm/src/workflow/cycle.rs)

**Reusable pattern and limit.** Explicit stage outcomes and bounded review/fix
loops make escalation predictable. A stage visit count describes workflow
execution. Formation also needs durable membership, assignment and acceptance
identities, and recovery across interactive sessions.

**Azami application — adapt.** Bound automatic retries and review/fix loops at
the application boundary. Keep authority to accept an assignment in the
Formation domain.

### Overstory

[Overstory repository](https://github.com/jayminwest/overstory) · [`ff38f3f76f084abcc34f519bcaa69580f6e53cf1`](https://github.com/jayminwest/overstory/commit/ff38f3f76f084abcc34f519bcaa69580f6e53cf1) (2026-05-28) · [`MIT`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/LICENSE).

**README.** Overstory describes Git worktrees, a persistent coordinator,
SQLite mail, and optional interactive terminal attachment. The repository is
archived according to GitHub metadata and its README, which points to
[Warren](https://github.com/jayminwest/warren) as a successor project.
[`README.md`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/README.md)

**Implementation and tests.** The spawn command creates a worktree, prepares the
worker, and records session information. An error path rolls back the worktree.
The lifecycle module implements handoff and resume. The initialization test
exercises the configuration, agent manifest, and overlay preparation.
[`src/commands/sling.ts`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/src/commands/sling.ts) [`src/agents/lifecycle.ts`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/src/agents/lifecycle.ts)
[`src/e2e/init-sling-lifecycle.test.ts`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/src/e2e/init-sling-lifecycle.test.ts)

**Reusable pattern and limit.** Workspace provisioning, worker startup, and
handoff are identifiable steps with separate failure modes. The implementation
is tied to its local runtime and the archived project has no active maintenance.

**Azami application — adapt.** Provision an isolated worktree through a worker
port and record resource identity and handoff state before advancing the
assignment. Keep cleanup scoped to resources created by that attempt.

## Lifecycle and State Machine

### Aether

[Aether repository](https://github.com/sirius-zuo/aether) · [`8ac16c7d1875f43a14250017ca0f4d227de59191`](https://github.com/sirius-zuo/aether/commit/8ac16c7d1875f43a14250017ca0f4d227de59191) (2026-12-02) · [`MIT`](https://github.com/sirius-zuo/aether/blob/8ac16c7d1875f43a14250017ca0f4d227de59191/LICENSE).

**README.** Aether accepts a goal or programmatic DAG, dispatches nodes through
A2A, and describes durable tracking of local nodes, remote tasks, and human
input gates. [`README.md`](https://github.com/sirius-zuo/aether/blob/8ac16c7d1875f43a14250017ca0f4d227de59191/README.md)

**Implementation and tests.** The execution store has distinct workflow, node,
attempt, and gate records. The orchestrator reloads accepted work from the
store and separates a known outcome from uncertain dispatch. Tests assert
that a cyclic plan runs no workers and that an uncertain exchange remains
visible without automatic retry. [`aether-core/src/execution_store.rs`](https://github.com/sirius-zuo/aether/blob/8ac16c7d1875f43a14250017ca0f4d227de59191/aether-core/src/execution_store.rs)
[`aether-core/src/orchestrator.rs`](https://github.com/sirius-zuo/aether/blob/8ac16c7d1875f43a14250017ca0f4d227de59191/aether-core/src/orchestrator.rs) [`aether-core/tests/orchestrator.rs`](https://github.com/sirius-zuo/aether/blob/8ac16c7d1875f43a14250017ca0f4d227de59191/aether-core/tests/orchestrator.rs)

**Reusable pattern and limit.** A local attempt, a remote reference, and a
human input gate have different lifecycles. Aether applies that split to
DAG execution and A2A tasks. Formation includes work and authority linked
to long-lived human-operated terminal sessions.

**Azami application — adapt.** Separate the assignment, delivery attempt,
recipient session generation, and decision gate. Reconcile uncertain
delivery from evidence before allowing another send.

### Symphony

[Symphony repository](https://github.com/openai/symphony) · [`be10a1b79df723d6d7612b5651c8522704dafb2e`](https://github.com/openai/symphony/commit/be10a1b79df723d6d7612b5651c8522704dafb2e) (2026-09-15) · [`Apache-2.0`](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/LICENSE).

**README and specification.** The README presents isolated project work and
labels the Elixir service an experimental reference implementation.
The service specification defines issue claims, running and retry states,
polling, reconciliation, and per-issue workspace policy.
[`README.md`](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/README.md) [`SPEC.md`](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/SPEC.md)

**Implementation and tests.** The Elixir orchestrator dispatches work, handles
worker exits and retries, and reconciles current issue state. The workspace
module implements workspace creation and removal and runs lifecycle hooks.
Tests exercise retry backoff after a stalled worker and blocking when further
input is required. [`elixir/lib/symphony_elixir/orchestrator.ex`](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir/orchestrator.ex)
[`elixir/lib/symphony_elixir/workspace.ex`](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/lib/symphony_elixir/workspace.ex)
[`elixir/test/symphony_elixir/orchestrator_status_test.exs`](https://github.com/openai/symphony/blob/be10a1b79df723d6d7612b5651c8522704dafb2e/elixir/test/symphony_elixir/orchestrator_status_test.exs)

**Reusable pattern and limit.** A reconciliation loop compares scheduling
state with an authoritative issue tracker before taking effects. Issue claim
state and tracker status are distinct. Azami requires an additional layer
for lane attachment, candidate review, and commander acknowledgement.

**Azami application — adopt.** Reconcile observed sessions with persisted
claim and assignment state. Keep work ownership, worker health, and completion
criteria separately observable.

## Plugin Registry and Hooks

### Agent Orchestrator

[Agent Orchestrator repository](https://github.com/OrchestratorInc/agent-orchestrator) · [`55784ac5b64d48e68f5a865f8b90020a9a491502`](https://github.com/OrchestratorInc/agent-orchestrator/commit/55784ac5b64d48e68f5a865f8b90020a9a491502) (2026-12-06) · [`Apache-2.0`](https://github.com/OrchestratorInc/agent-orchestrator/blob/55784ac5b64d48e68f5a865f8b90020a9a491502/LICENSE).

**README and documentation.** The README describes a fleet workspace with
multiple coding agents and review tracking. The current adapter authoring
page says the Go rewrite removed the legacy third-party npm plugin API and
compiles new adapters into the product. [`README.md`](https://github.com/OrchestratorInc/agent-orchestrator/blob/55784ac5b64d48e68f5a865f8b90020a9a491502/README.md)
[`frontend/src/docs/content/plugins/authoring.mdx`](https://github.com/OrchestratorInc/agent-orchestrator/blob/55784ac5b64d48e68f5a865f8b90020a9a491502/frontend/src/docs/content/plugins/authoring.mdx)

**Implementation and tests.** The adapter registry accepts manifests carrying
IDs and capabilities, rejects empty or duplicate IDs, and returns a sorted
view. The registration contract expects daemon startup. An agent-specific
dispatcher translates external runner callbacks into activity state. Registry
tests check that supported harnesses can be selected.
[`backend/internal/adapters/registry.go`](https://github.com/OrchestratorInc/agent-orchestrator/blob/55784ac5b64d48e68f5a865f8b90020a9a491502/backend/internal/adapters/registry.go)
[`backend/internal/adapters/agent/activitydispatch/dispatch.go`](https://github.com/OrchestratorInc/agent-orchestrator/blob/55784ac5b64d48e68f5a865f8b90020a9a491502/backend/internal/adapters/agent/activitydispatch/dispatch.go)
[`backend/internal/adapters/agent/registry/registry_test.go`](https://github.com/OrchestratorInc/agent-orchestrator/blob/55784ac5b64d48e68f5a865f8b90020a9a491502/backend/internal/adapters/agent/registry/registry_test.go)

**Reusable pattern and limit.** A boot-time capability registry can expose
availability without invoking effects. The current built-in registry is a
reference for static binding. The legacy dynamic plugin design is absent
from the pinned implementation.

**Azami application — adapt.** Bind built-in adapters at startup through typed
capabilities with unique IDs. Translate runner callbacks at each adapter.
Keep extension hooks and transport ports independently typed.

### Extism

[Extism repository](https://github.com/extism/extism) · [`1a5bde176874640d111e4047baa8087438a1917e`](https://github.com/extism/extism/commit/1a5bde176874640d111e4047baa8087438a1917e) (2026-12-05) · [`BSD-3-Clause`](https://github.com/extism/extism/blob/1a5bde176874640d111e4047baa8087438a1917e/LICENSE).

**README.** Extism presents a WebAssembly runtime for embedding extensions.
[`README.md`](https://github.com/extism/extism/blob/1a5bde176874640d111e4047baa8087438a1917e/README.md)

**Implementation and tests.** A plugin manifest carries memory, timeout,
host and path permissions. The builder injects chosen host functions and
supports execution fuel. Runtime tests assert that an infinite guest loop
can end in a timeout or fuel exhaustion under the corresponding limit.
[`manifest/src/lib.rs`](https://github.com/extism/extism/blob/1a5bde176874640d111e4047baa8087438a1917e/manifest/src/lib.rs) [`runtime/src/plugin_builder.rs`](https://github.com/extism/extism/blob/1a5bde176874640d111e4047baa8087438a1917e/runtime/src/plugin_builder.rs)
[`runtime/src/tests/runtime.rs`](https://github.com/extism/extism/blob/1a5bde176874640d111e4047baa8087438a1917e/runtime/src/tests/runtime.rs)

**Reusable pattern and limit.** Explicit host capabilities and execution
budgets provide an extension boundary. The guest runtime does not supply
Formation authorization, hook ordering, or delivery semantics. Each host
function exposes the authority of its implementation.

**Azami application — reference only.** Keep typed in-process hooks for the
first deployment. Revisit a restricted guest ABI if independent or untrusted
plugins become a requirement.

## Central Server and Protocol

### Paseo

[Paseo repository](https://github.com/getpaseo/paseo) · [`3572c4023207fc14f1ad8059ff12722c9e532642`](https://github.com/getpaseo/paseo/commit/3572c4023207fc14f1ad8059ff12722c9e532642) (2026-12-06) · [`Apache-2.0`](https://github.com/getpaseo/paseo/blob/3572c4023207fc14f1ad8059ff12722c9e532642/LICENSE) for Paseo's own code.

**README.** Paseo describes a daemon that manages coding agents for desktop,
mobile, web, and CLI clients over direct or relayed connections.
[`README.md`](https://github.com/getpaseo/paseo/blob/3572c4023207fc14f1ad8059ff12722c9e532642/README.md)

**Implementation and tests.** The public protocol module defines message
schemas. The daemon client correlates responses and errors with request IDs
and consumes subscriptions. Server tests assert that an eligible relay
reconnection within the grace period preserves its session. They also check
that resumable sessions are isolated by principal.
[`packages/protocol/src/messages.ts`](https://github.com/getpaseo/paseo/blob/3572c4023207fc14f1ad8059ff12722c9e532642/packages/protocol/src/messages.ts)
[`packages/client/src/daemon-client-core.ts`](https://github.com/getpaseo/paseo/blob/3572c4023207fc14f1ad8059ff12722c9e532642/packages/client/src/daemon-client-core.ts)
[`packages/server/src/server/websocket-server.relay-reconnect.test.ts`](https://github.com/getpaseo/paseo/blob/3572c4023207fc14f1ad8059ff12722c9e532642/packages/server/src/server/websocket-server.relay-reconnect.test.ts)

**Reusable pattern and limit.** A typed protocol can share a control plane
across several clients. Connection recovery and connection identity address
transport state. Formation still needs durable command deduplication and
authorization through reconnection and process restart.

**Azami application — adapt.** Define shared request, response, and event
envelopes for the central server. Bind event subscriptions to an authenticated
principal and let clients recover from an explicit persisted revision.

### AetherFlow

[AetherFlow repository](https://github.com/pooya-labs/aetherflow) · [`94ed30cb2f1457802191339829e178f5522c141e`](https://github.com/pooya-labs/aetherflow/commit/94ed30cb2f1457802191339829e178f5522c141e) (2026-11-15) · [`Apache-2.0`](https://github.com/pooya-labs/aetherflow/blob/94ed30cb2f1457802191339829e178f5522c141e/LICENSE).

**README.** AetherFlow describes a Rust workflow runtime with durable
workers, a standalone HTTP API, PostgreSQL, and optional broker integration.
The README describes production engineering work as ongoing.
[`README.md`](https://github.com/pooya-labs/aetherflow/blob/94ed30cb2f1457802191339829e178f5522c141e/README.md)

**Implementation and tests.** The PostgreSQL worker configures a bounded claim
lease and a shorter heartbeat interval. The outbox publishes a committed
event outside the transaction and provides a stable event identity for
deduplication. JetStream tests cover broker confirmation, stable-ID
deduplication, and a process exit between broker storage and outbox
acknowledgement.
[`crates/aetherflow-storage-postgres/src/worker.rs`](https://github.com/pooya-labs/aetherflow/blob/94ed30cb2f1457802191339829e178f5522c141e/crates/aetherflow-storage-postgres/src/worker.rs)
[`crates/aetherflow-storage-postgres/src/outbox.rs`](https://github.com/pooya-labs/aetherflow/blob/94ed30cb2f1457802191339829e178f5522c141e/crates/aetherflow-storage-postgres/src/outbox.rs)
[`crates/aetherflow-transport-nats/tests/jetstream_outbox.rs`](https://github.com/pooya-labs/aetherflow/blob/94ed30cb2f1457802191339829e178f5522c141e/crates/aetherflow-transport-nats/tests/jetstream_outbox.rs)

**Reusable pattern and limit.** Lease identity fences stale workers. The
outbox records intent durably and allows duplicate delivery at the
transport boundary. A broker acknowledgement does not establish that a
human or agent accepted a Formation action.

**Azami application — adapt.** Persist effects alongside command state and
claim them with fenced leases. Design consumers around idempotent message
identities. Keep a separate broker optional until cross-process requirements
justify it.

## Plugin candidates

### Herdr integration — ccswarm

The ccswarm revision and license above also apply to its Herdr integration.
The README describes per-stage background tabs and a run board, recent runs,
and diagnostics. The manifest maps Herdr actions to ccswarm CLI commands.
The session adapter has a scoped tab handle with cleanup on drop. An in-file
test asserts that a headless run collects output, reports state, and closes
its tab. [`README.md`](https://github.com/nwiizo/ccswarm/blob/2d4f7c7434e1ac1280a8dfb808ae32885803759a/README.md) [`herdr-plugin/herdr-plugin.toml`](https://github.com/nwiizo/ccswarm/blob/2d4f7c7434e1ac1280a8dfb808ae32885803759a/herdr-plugin/herdr-plugin.toml)
[`crates/ccswarm/src/session/herdr.rs`](https://github.com/nwiizo/ccswarm/blob/2d4f7c7434e1ac1280a8dfb808ae32885803759a/crates/ccswarm/src/session/herdr.rs)

**Azami application — adapt.** Use a thin Herdr manifest and typed adapter for
panes Azami creates. Bind delivery to the current attachment. Keep an
interactive pane's lifecycle separate from a transient stage tab and require
explicit ownership before closing it.

### Bot — Orca

[Orca repository](https://github.com/stablyai/orca) · [`02b8e5b9efad016d5aa69288b18cb571e3849710`](https://github.com/stablyai/orca/commit/02b8e5b9efad016d5aa69288b18cb571e3849710) (2026-12-05) · [`MIT`](https://github.com/stablyai/orca/blob/02b8e5b9efad016d5aa69288b18cb571e3849710/LICENSE).

**README and product documentation.** The project at
[orca.dev](https://orca.dev/) describes agents that can receive requests from
Slack, Linear, and GitHub and hand off the work for inspection in Orca.
[`README.md`](https://github.com/stablyai/orca/blob/02b8e5b9efad016d5aa69288b18cb571e3849710/README.md) [Bots quickstart](https://orca.dev/docs/bots).

**Implementation and tests.** Trigger handling resolves actor identities in
the context of a connector and rejects unsupported restrictions. Tests
check missing trigger capability and source-scoped reuse of saved identities.
Bot dispatch projections associate workers with worktree IDs.
[`src/main/automations/bot-trigger-people.ts`](https://github.com/stablyai/orca/blob/02b8e5b9efad016d5aa69288b18cb571e3849710/src/main/automations/bot-trigger-people.ts)
[`src/main/automations/bot-trigger-people.test.ts`](https://github.com/stablyai/orca/blob/02b8e5b9efad016d5aa69288b18cb571e3849710/src/main/automations/bot-trigger-people.test.ts)
[`src/main/bots/bot-chat-dispatches.ts`](https://github.com/stablyai/orca/blob/02b8e5b9efad016d5aa69288b18cb571e3849710/src/main/bots/bot-chat-dispatches.ts)

**Reusable pattern and limit.** A connector can carry source, actor, event
scope, and work identity through a handoff. The implementation reads
capabilities from Orca's connector service. Static inspection of the public
code establishes the local contract. Hosted connector behavior requires
separate verification.

**Azami application — adapt.** Authenticate a connector event, normalize its
identity within that connector, and check an explicit permission before
requesting work. Persist the dispatch identity and give operators a link
back to the same assignment.

### Watchdog — Overstory

The Overstory revision and license above also apply to its watchdog.
The README describes tiered supervision. The health evaluator combines
liveness, prior session state, and activity age. The daemon stages escalation,
including configurable triage. Tests distinguish a recent worker disappearance
from a stale completion candidate. They expect investigation when a session
recorded as a zombie is still observed alive. The stale-completion heuristic
is specific to Overstory. [`README.md`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/README.md) [`src/watchdog/health.ts`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/src/watchdog/health.ts)
[`src/watchdog/daemon.ts`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/src/watchdog/daemon.ts) [`src/watchdog/health.test.ts`](https://github.com/jayminwest/overstory/blob/ff38f3f76f084abcc34f519bcaa69580f6e53cf1/src/watchdog/health.test.ts)

**Azami application — adapt.** Emit typed health observations with their
evidence and age. Start with notification and escalation. Require a current
attachment, authority, and proof of the applicable business transition before
any recovery action. Missing liveness evidence alone cannot establish completion.

## Summary by component

| Component | Reference | Disposition | Azami application |
| --- | --- | --- | --- |
| Formation Engine | ccswarm | Adapt | Conditional stages and bounded review/fix loops |
| Formation Engine | Overstory | Adapt | Worktree provisioning, recorded resources, and handoff |
| Lifecycle and State Machine | Aether | Adapt | Separate attempts, remote identity, and decision gates |
| Lifecycle and State Machine | Symphony | Adopt | Reconcile observed sessions with persisted work state |
| Plugin Registry and Hooks | Agent Orchestrator | Adapt | Boot-time capability registry and adapter-owned callbacks |
| Plugin Registry and Hooks | Extism | Reference only | Optional future sandbox and host capability contract |
| Central Server and Protocol | Paseo | Adapt | Shared envelopes and principal-scoped session recovery |
| Central Server and Protocol | AetherFlow | Adapt | Fenced worker leases and durable effect intents |
| Herdr plugin | ccswarm | Adapt | Thin pane UI and explicit terminal lifecycle ownership |
| Bot plugin | Orca | Adapt | Connector-scoped actors and durable dispatch identity |
| Watchdog plugin | Overstory | Adapt | Evidence-based health classification and escalation |
