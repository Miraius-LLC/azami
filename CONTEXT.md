# Context

Use these terms consistently in azami's interface, documentation, and code.
The terms under **Avoid** can have other meanings in their own contexts.

## Formation

- **Formation** is a team definition that describes how agents are organized
  to work together.

  **Avoid** team instance, swarm, or crew as names for a Formation.
- **Run** is one execution of a Formation. It tracks the Members and
  Assignments involved in that execution.

  **Avoid** Formation instance, session, or job as names for a Run.
- **Operator** is the person who owns a Run. The Operator acts in a
  capacity separate from any Member seat and uses their own client
  credentials in the CLI or [picker](docs/adr/0002-layout-and-boundaries.md#application-surfaces-and-packages).
  The Operator and the current
  coordinator Member can start or end the Run and manage its seating.
  Events for those actions record who acted.
- **Role** defines a responsibility in a Formation. A coordinator is a Role
  that assigns work and receives reports.

  **Avoid** commander for the coordinator Role, and lane or slot for a Role.
- **Member** is a participant seated in a Role within a Run. An agent
  session or an automated service can occupy a Role. A different
  participant can take over the Role during the same Run. An agent Member
  acts with a short-lived Member token issued by its Worker after the
  Worker verifies the pane and session association.

  **Avoid** member lane, pane, or worker as names for a Member.
- **Operator** is the person who owns a Run and controls it through an
  authenticated client, such as the CLI or a picker. Their actions use
  their own client credentials.

- **Assignment** is a bounded unit of work given to a Member in a Run. Its
  scope limits the work, and its acceptance criteria define what counts as
  complete.

  **Avoid** task, ticket, or job as names for an Assignment.
- **Message** is a unit of communication sent to a recipient in a Run.

  **Avoid** payload, prompt, or delivery as names for a Message.
- **Node** is a computer that runs an azami Worker.

  **Avoid** host, runner, or worker as names for a registered Node.
- **Worker** is the process on a Node that observes agent sessions, delivers
  Messages, and returns receipts and observations to the server.

  **Avoid** member or node as names for a Worker.

## Delivery and state

- **Delivery** is the server-managed handoff of a Message to its target.
  Its recorded stages distinguish server acceptance for dispatch (`sent`),
  worker handoff to the target pane (`received`), and agent acceptance to
  start a turn (`turn_started`).

  **Avoid** message or notification as names for a Delivery.
- **Receipt** records evidence for one stage of a Delivery and identifies its
  source. The agent-side receipt establishes that the agent accepted the
  input to start a turn.

  **Avoid** ACK, read receipt, or delivered flag as names for a Receipt.
- **Lease** is a temporary claim with a recorded holder and expiry time.
  azami automatically releases an expired lease.

  **Avoid** permanent lock or session as names for a Lease.
- **Event** is an immutable record of a fact, such as an Assignment transition
  or a change in the Member occupying a Role.

  **Avoid** command, message, or log line as names for an Event.
- **Ledger** is the server's durable record of Events and the source of truth
  for work state.

  **Avoid** transcript or current-state table as names for the Ledger.
- **Projection** is a view derived from Events, such as the current status of
  an Assignment. azami can rebuild a Projection from the Ledger.

  **Avoid** source of truth, event log, or cache as names for a Projection.

## Integration

- **Candidate** is a reported change identified by a repository and a fixed
  Git revision range.
- **Candidate acceptance** is the Formation decision that authorizes a
  Candidate for Integration into a specified repository ref.
- **Integration** is the process of verifying and landing an authorized
  Candidate on the configured repository ref, or confirming that the
  Candidate head is already in the ref's history.
- **Integration outcome** is the recorded result of a verified landing or
  of a stop that requires intervention.
- **Shipper Role** is the Formation Role responsible for integrating
  authorized Candidates.

## Extensions and storage

- **Plugin** is an extension that registers actions or filters at named hook
  points exposed by azami. The `azami-plugin` crate defines the public
  Rust hook contract. The `plugins/` directory contains implementations.

  **Avoid** core patch or storage adapter as names for a Plugin.
- **Storage adapter** connects azami to its chosen database through the common
  storage interface.

  **Avoid** plugin or ledger as names for a Storage adapter.
