# 0011 — Seated Team authority and membership expansion

## Status

[ADR 0013](0013-fresh-ledger-release-cutover.md) governs Ledger reuse and
matching builds for the v0.0.3 cutover. The reader fences below describe how
seated operations are protected.

Proposed. The authority boundary below is the recommended design for
[seated-run-commands](../../openspec/changes/seated-run-commands/proposal.md).
At the time of this decision, verified seat authority and filling vacant Roles
(Stage A) were implemented. The
[Team CLI command table](../../openspec/changes/archive/2026-12-24-rename-run-to-team/design.md#stage-1-authoritative-command-table)
updates their public interface. Creating Roles with their initial seats
(Stage B) was designed as the follow-up.

## Context

An agent pane can already hold a verified Member identity. The current
coordinator is authorized by application and storage rules to manage seats,
end its active Team and start a same-Formation follow-on, and the current candidate exposes Member-authorized Team commands and
minimal pane inventory. The earlier separate addition and seating commands
provided overlapping entry points for changing the same Team membership.

A Role currently exists only in the immutable Formation definition captured
at Team start. Filling vacant Roles is already a supported seating operation;
creating another Team does not move active Tasks, reports or Delivery evidence
into it. Adding colleagues must not disguise a cross-Team work migration.

## Proposed decision

1. The owning Operator and the current coordinator retain Team/seating mutation
   authority. An ordinary active Member gains a minimal read of deployment
   pane inventory, including unseated panes on enrolled Nodes, but no authority
   to change seats, create a follow-on Team, or end the Team. Expose no Task
   contents, other Team seating details, raw sessions or credentials in this
   read. Deployment inventory labels are intentionally visible to its active
   Members; this is not a cross-tenant inventory model. Treat pane labels
   (window names) as visible to everyone in the deployment. Do not put secrets
   or names of work that should remain private in labels. Azami does not
   automatically hide or redact them.
2. Use verified Member authority by default and select Operator authority only
   with explicit --operator. Missing or rejected credentials never change the
   actor. Target selectors do not select an acting Member. Writes require one
   verified seat; --team can narrow it, while own-context reads may return scoped
   results for several seats. These Team CLI rules supersede the earlier opt-in
   Member mode; see ADR 0009 and the authoritative Team CLI command table.
3. Every mutation retains the verified Member/Role/session actor or explicit
   Operator actor in the Ledger and revalidates current authority in the write
   transaction. A short command does not weaken binding, revision, command
   intent, retry, Delivery uncertainty or Task handover rules. Reads do not
   require new mutation Events merely to record inventory access.
4. The Team CLI uses separate member add/delete/move verbs with
   one atomic batch per verb. Add fills existing vacant Roles with automatic
   Member IDs; delete removes explicit Members; move preserves Member/session
   identities. Mixed replacement and Task handover are not exposed. This
   supersedes the earlier folded seating syntax. Future additive-Role work
   uses the same member add verb with explicit Role-and-pane pairs. Commit the
   Roles and initial seats together as versioned facts and preserve the original
   Formation snapshot, coordinator authority and current Tasks. The command
   syntax and acceptance cases are owned by the
   [Role-addition design](../../openspec/changes/seated-run-commands/design.md#create-roles-with-initial-seats). Replaying a
   Role addition requires current write authority and the original actor.
5. Role addition reuses ADR 0005's existing reader-lease registry and monotonic
   Event kind/version activation. An incompatible live reader prevents new
   Role facts from being activated or written. Check the gate inside the same
   transaction as Role and seat additions: rejection leaves Roles, seats,
   command results and existing work unchanged. After incompatible readers
   retire or expire and compatible readers permit activation, old readers
   cannot be admitted again, even before the first new Event or after all
   readers retire. Registration can activate the version at startup before
   any Role addition. After activation, recovery on that Ledger requires a
   compatible reader. Protocol capability negotiation does not replace this
   storage gate. Introduce a new mechanism only for a demonstrated
   gap in the existing registry; none is required by this decision.
6. Worker enrollment and revocation require Operator authority. The current
   coordinator and owning Operator can abandon unresolved input in that Team
   after the lease and grace period. Attachment to existing agents remains
   separate from spawning windows or agents.

## Expand an active Team beyond its original Roles

Adding non-coordinator Roles with initial seats follows support for filling
vacant Roles. This lets the coordinator add Members even when every original
Role is occupied, while preserving current Tasks and Deliveries. That scope is
settled. The detailed ADR and implementation contracts remain under review.

## Alternatives and consequences

The earlier design folded membership into one seating command. The Team
CLI decision supersedes that spelling with add/delete/move so the operation's
intent is explicit. One verb still validates and commits its entire batch;
separate delete/add invocations are not an atomic replacement. No usability
measurement is implied by this decision.

- Giving every Member mutation authority removes a coordinator bottleneck but
  lets ordinary recipients change team structure, compete over seats or cause
  handovers. Existing coordinator authority satisfies the stated workflow.
- Giving agent panes Operator tokens hides the missing CLI path and loses the
  intended actor boundary. It also grants unrelated setup and recovery powers.
- Automatically switching credentials after rejection makes invocation intent
  and audit identity unpredictable. Explicit selection is a small visible cost.
- Starting another Team is a valid independent operation, but work remains in
  the old Team. Making it behave like live expansion requires cross-Team Task,
  report, delivery and credential migration, which is larger than additive Roles.
- Additive effective Roles require new replay/projection and compatibility work.
  Old Ledgers stay readable; live old readers block activation, and activated
  versions prevent incompatible readers from rejoining.
  Filling vacant Roles alone leaves Team capacity capped at its original Roles.

## Relationship to existing decisions

- [ADR 0003](0003-protocol-transport-and-auth.md): retains Member credential
  verification and additive capability-gated protocol evolution. Adds an
  explicit authority/intention rule and minimal pane-read permission.
- [ADR 0004](0004-delivery-and-state.md): retains immutable historical facts,
  actor attribution, atomic command replay and Delivery evidence. Role addition adds
  effective Roles through new facts; it does not overwrite Team-start definitions.
- [ADR 0007](0007-phase-1-scope-and-central-server.md): retains one server-owned
  Ledger and attaching to existing supported agent sessions before spawning.
- [ADR 0005](0005-storage-and-speed.md#migrations-and-version-compatibility):
  governs the explicit storage compatibility policy for Role addition before new writes.

A new ADR is warranted because the agent-versus-Operator boundary and future
Role expansion outlive a CLI spelling. The older records remain intact.
