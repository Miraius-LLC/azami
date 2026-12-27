# Context

Use these terms consistently in Azami's interface, documentation, and code.
The terms under **Avoid** can have other meanings in their own contexts.

## Formation

- **Formation** is a team definition that describes how agents are organized
  to work together.

  **Avoid** team instance, swarm, or crew as names for a Formation.
- **Team** is one execution of a Formation. It tracks the Members and
  Tasks involved in that execution.

  **Avoid** Run, Formation instance, session, or job as public names for a Team.
  Existing storage and protocol fields retain Run names. Team IDs may start
  with `run:`; copy them as returned. Public fields use `team_id`.
- **Operator** is the person who owns a Team. The Operator acts in a
  capacity separate from any Member seat and uses their own client
  credentials in the CLI or [picker](docs/adr/0002-layout-and-boundaries.md#application-surfaces-and-packages).
  The Operator can start a first Team. The current coordinator Member can
  start a follow-on Team of the same Formation for the same Operator.
  Either can change seating or end a Team they control. Events record
  the authenticated actor separately from Team ownership.
- **Role** defines a responsibility in a Formation. A coordinator is a Role
  that assigns work and receives reports.

  **Avoid** commander for the coordinator Role, and lane or slot for a Role.
- **Member** is a participant seated in a Role within a Team. An agent
  session or an automated service can occupy a Role. A different
  participant can take over the Role during the same Team.

  **Avoid** member lane, pane, or worker as names for a Member.
- **Seating plan** is a set of Role occupancy changes applied together to
  an existing Team. The picker edits a draft before confirmation. A submitted
  plan carries the expected seating-plan revision and the affected
  pane-to-session binding revisions. The **seating-plan revision** changes
  when seating changes or the set of open Tasks for an affected
  Member changes.
- **Reseat** moves the same Member to another Role within a Team. **Role
  transfer** gives the same Role to a new Member. **Task handover**
  moves an open Task to the successor while preserving its identity
  and history. A Role transfer records a handover for each affected open
  Task.
- **Task** is a bounded unit of work given to a Member in a Team. Its
  scope limits the work, and its acceptance criteria define what counts as
  complete.

  **Avoid** Assignment, ticket, or job as names for a Task.

  In agent-facing guidance, use **Azami Task** to distinguish this work
  from Codex or Claude Code runtime tasks. Legacy assignment names remain
  only in frozen storage/protocol contracts and historical content; existing
  IDs retain their values, while new Task IDs use `task:`.
- **Message** is a unit of communication sent to a recipient in a Team.

  **Avoid** payload, prompt, or delivery as names for a Message.
- **Node** is a registered Worker identity on a machine. A machine may have
  multiple registrations. `--machine` selects the immutable Node ID.
  Selecting a Node by a readable machine name is planned.

  **Avoid** host, runner, or worker as names for a registered Node.
- **Worker** is the process on a Node that observes agent sessions, delivers
  Messages, and returns receipts and observations to the server.

  **Avoid** member or node as names for a Worker.

## Clients and Workers

- **Server client** is the shared library in `azami-client` that carries
  requests to the central server and preserves the caller's credential.
  The Herdr plugin uses the public plugin host contract for server operations.
- **Client credential** authenticates a caller enrolled as a client.
  A **Member token** is a short-lived credential issued by the server
  after the Worker verifies the Member's live pane-to-session binding
  locally. The token is scoped to the paired Node, Team, Member, and session.
- **Pane-to-session binding** is the observed association between a pane
  and its agent session. Its **binding revision** identifies the binding
  used as a precondition for a command.
- **Worker observation** is a reported fact about a pane or agent session.
  The Worker reports an initial observation snapshot and ordered updates.
  The server serves a revisioned **observation projection** to clients.
- **Command ID** identifies a command across retries. Matching retries
  preserve the original actor and intent and can retrieve a committed result.
  Resolve uncertain writes with the CLI version that first sent the command. See [recovery after replacement](docs/adr/0004-delivery-and-state.md#updates-and-leases).

## Configuration and language

- **Repository policy** is versioned workflow configuration discovered
  at the Git root as either `.config/azami.toml` or `.azami.toml`.
  See [repository policy settings](docs/configuration.md#repository-policy).
  Repositories and their tools own verification and shipping under
  [ADR 0014](docs/adr/0014-keep-checks-and-shipping-outside-core.md).
- **Presentation language** is the viewer's language for human-readable
  interface text. Preferences are resolved by the client.
- **Communication language** governs shared Formation communication.
  The **Team communication tag** records that setting at Team start.
- **Member guidance** is Azami-authored text such as seating acknowledgments
  and Task instructions. The Worker renders the native Task
  header in its presentation language and preserves the submitted Task
  body.
- **Artifact language** is the repository policy for code, comments,
  documentation, and commit messages.

## Delivery and state

- **Delivery** is the server-managed handoff of a Message to its target.
  A direct Delivery is `waiting`, `handed_off` to the window, `started`
  when the agent begins reading it, or `unknown` when the handoff cannot
  be confirmed. The legacy Receipt vocabulary uses `sent` for dispatch
  acceptance, `received` for a confirmed handoff, and `turn_started`
  for agent start evidence. See
  [direct Delivery stages](openspec/changes/archive/2026-12-27-deliver-directly/specs/direct-delivery/spec.md#requirement-show-how-far-each-item-got).

  **Avoid** message or notification as names for a Delivery.
- **Handoff route** is a way for a Worker to submit a Delivery to the
  bound session. The Worker uses a **native route** through the agent
  runtime's own interface. The **guarded host route** is a separate design
  that would use the host's text submission interface with an
  expected-session precondition. A **Delivery deferral** records why an
  offered Delivery is waiting, such as having no eligible route.
- **Receipt** records evidence for one stage of a Delivery and identifies its
  source. The agent-side receipt establishes that the agent accepted the
  input to start a turn.

  **Avoid** ACK, read receipt, or delivered flag as names for a Receipt.
- **Lease** is a temporary claim with a recorded holder and expiry time.
  A **Ledger reader lease** keeps a server in the set of readers that must
  support a new Event version before activation. Readiness also depends on
  a current lease. An **input admission** is a one-time permit for a
  Delivery. Its expiry lets the current coordinator or owning Operator abandon
  unresolved input explicitly. The admission can still require reconciliation after expiry.

  **Avoid** permanent lock or session as names for a Lease.
- **Event** is an immutable record of a fact, such as a Task transition
  or a change in the Member occupying a Role.

  **Avoid** command, message, or log line as names for an Event.
- **Ledger** is the server's durable record of Events and the source of truth
  for work state.

  **Avoid** transcript or current-state table as names for the Ledger.
- **Report** records progress or a result for a Task. The Team
  retains its identity, kind, and author in the Ledger. Report text is
  stored separately. The
  [Ledger retention policy](docs/adr/0004-delivery-and-state.md#phase-1-ledger-data)
  defines when the body expires and which facts remain.
- **Projection** is a view derived from Events, such as the current status of
  a Task. Azami can rebuild a Projection from the Ledger.

  **Avoid** source of truth, event log, or cache as names for a Projection.

## Historical integration design

These terms describe the former integration design. See
[ADR 0014](docs/adr/0014-keep-checks-and-shipping-outside-core.md) for the
current boundary.

- **Candidate** is a reported change identified by a repository and a fixed
  Git revision range.
- **Candidate acceptance** is the Formation decision that authorizes a
  Candidate for Integration into a specified repository ref. The
  `candidate_accepted` Event records that **Integration authorization**.
  The design pinned acceptance policy to the integration base and used a
  server deployment lock to govern automatic acceptance. It assigned the
  Git operation to a Shipper Member.
- **Integration** is the process of verifying and landing an authorized
  Candidate on the configured repository ref, or confirming that the
  Candidate head is already in the ref's history.
- **Integration outcome** is the recorded result of a verified landing or
  of a stop that requires intervention.
- **Shipper Role** is the Formation Role responsible for integrating
  authorized Candidates. A **Shipper Member** is the Member who performs
  that responsibility. The coordinator Role takes it when the Formation
  omits `shipper`.
- **Repository read** obtains Git evidence at explicit revisions through
  an eligible Worker. The server records the evidence and its provenance.
  Ancestry evidence ties the Candidate head to an observed integration
  target tip.

## Extensions and storage

- **Plugin** is an extension that registers actions or filters at named hook
  points exposed by Azami. The `azami-plugin` crate defines the public
  Rust hook contract. The `plugins/` directory contains implementations.

  **Avoid** core patch or storage adapter as names for a Plugin.
- **Plugin host** is the Azami side of the public plugin boundary. The
  Worker uses the public contract to obtain observations, request guarded
  submission, and supply resolved non-secret settings. A **provider**
  implements these services for an external runtime and owns its native I/O.
- **Storage adapter** connects Azami to its chosen database through the common
  storage interface.

  **Avoid** plugin or ledger as names for a Storage adapter.
