# 0011 — Seated Run authority and membership expansion

## Status

Proposed. The authority boundary below is the recommended design for
[seated-run-commands](../../openspec/changes/seated-run-commands/proposal.md).
The maintainer direction is to proceed with Stage B after Stage A. Stage A authority and addition are implemented in the current candidate;
the reviewed fold into Run seating is implemented; Stage B remains a design.

## Context

An agent pane can already hold a verified Member identity. The current
coordinator is authorized by application and storage rules to manage seats,
end its active Run and start a same-Formation follow-on, and the current candidate exposes explicit Member-mode Run commands and
minimal pane inventory. The earlier separate `member add` and `run seat` commands
provided overlapping entry points for changing the same Run membership.

A Role currently exists only in the immutable Formation definition captured
at Run start. Filling vacant Roles is already a supported seating operation;
creating another Run does not move active Tasks, reports or Delivery evidence
into it. Adding colleagues must not disguise a cross-Run work migration.

## Proposed decision

1. The owning Operator and the current coordinator retain Run/seating mutation
   authority. An ordinary active Member gains a minimal read of deployment
   pane inventory, including unseated panes on enrolled Nodes, but no authority
   to change seats, create a follow-on Run, or end the Run. Expose no Task
   contents, other Run seating details, raw sessions or credentials in this
   read. Deployment inventory labels are intentionally visible to its active
   Members; this is not a cross-tenant inventory model. Treat pane labels
   (window names) as visible to everyone in the deployment. Do not put secrets
   or names of work that should remain private in labels. Azami does not
   automatically hide or redact them.
2. Actor mode is chosen before credential lookup. Explicit Member mode uses
   verified seats, not an Operator token copied into agent panes. Missing or
   rejected credentials never change the actor. Commands with an intrinsic
   Member intent may use that intent; dual-authority commands require an
   explicit Member opt-in. Selector omission uses the existing member-current
   resolver and never silently picks one of multiple seats. A caller with
   multiple seats may explicitly supply both Run and Member selectors and
   proceed under normal binding and authority validation.
3. Every mutation retains the verified Member/Role/session actor or explicit
   Operator actor in the Ledger and revalidates current authority in the write
   transaction. A short command does not weaken binding, revision, command
   intent, retry, Delivery uncertainty or Task handover rules. Reads do not
   require new mutation Events merely to record inventory access.
4. Run seating owns addition, replacement and removal. Stage A's automatic-ID
   additions use an explicit add-only mode, mutually exclusive with explicit-ID
   seating, removal and movement. It fills existing vacant Roles in one batch,
   never silently replaces a seat, and preserves recorded-command idempotency.
   All modes share explicit Member opt-in and the Operator default.
   Stage B records explicit additive non-coordinator
   Roles and their seats in that same Run as new versioned facts. It never
   rewrites the original Formation snapshot/digest, renames old Event kinds,
   modifies coordinator authority, or migrates Tasks between Runs.
5. Stage B reuses ADR 0005's existing reader-lease registry and monotonic
   Event kind/version activation. An incompatible live reader prevents new
   Role facts from being activated or written. Check the gate inside the same
   transaction as Role and seat additions: rejection leaves Roles, seats,
   command results and existing work unchanged. After incompatible readers
   retire or expire and compatible readers permit activation, old readers
   cannot be admitted again, even before the first new Event or after all
   readers retire. Protocol capability negotiation does not replace this
   storage gate. Introduce a new mechanism only for a demonstrated
   gap in the existing registry; none is required by this decision.
6. Operator-only Worker enrollment/revocation and input-abandonment remain
   unchanged. Attachment to existing agents remains separate from spawning
   windows or agents.

## Maintainer direction

Proceed with additive non-coordinator Roles in the active Run after Stage A.
The coordinator adds Members, including when all original Roles are occupied.
Stage B must preserve current Tasks and Deliveries; Stage A alone does not
complete the general capacity-expansion goal. This direction is settled;
the detailed ADR and implementation contracts remain under review.

## Alternatives and consequences

Keeping `member add` would preserve a short intrinsic-Member command and a
separate safe-add surface, but duplicates the Run membership entry point and
makes users choose between commands with different authority defaults. One
`run seat` help page with explicit add/replace/remove intents removes that
choice while keeping add-only safety as a parser and transaction boundary.
This decision adopts that trade-off; improved usability remains to be verified.
Detailed flags, examples and recorded-intent cutover belong in OpenSpec.

- Giving every Member mutation authority removes a coordinator bottleneck but
  lets ordinary recipients change team structure, compete over seats or cause
  handovers. Existing coordinator authority satisfies the stated workflow.
- Giving agent panes Operator tokens hides the missing CLI path and loses the
  intended actor boundary. It also grants unrelated setup and recovery powers.
- Automatically switching credentials after rejection makes invocation intent
  and audit identity unpredictable. Explicit selection is a small visible cost.
- Starting another Run is a valid independent operation, but work remains in
  the old Run. Making it behave like live expansion requires cross-Run Task,
  report, delivery and credential migration, which is larger than additive Roles.
- Additive effective Roles require new replay/projection and compatibility work.
  Old Ledgers stay readable; live old readers block activation, and activated
  versions prevent incompatible readers from rejoining.
  Stage A must not be presented as unrestricted expansion before B ships.

## Relationship to existing decisions

- [ADR 0003](0003-protocol-transport-and-auth.md): retains Member credential
  verification and additive capability-gated protocol evolution. Adds an
  explicit authority/intention rule and minimal pane-read permission.
- [ADR 0004](0004-delivery-and-state.md): retains immutable historical facts,
  actor attribution, atomic command replay and Delivery evidence. Stage B adds
  effective Roles through new facts; it does not overwrite Run-start definitions.
- [ADR 0007](0007-phase-1-scope-and-central-server.md): retains one server-owned
  Ledger and attaching to existing supported agent sessions before spawning.
- [ADR 0005](0005-storage-and-speed.md#migrations-and-version-compatibility):
  governs Stage B's explicit storage compatibility policy before new writes.

A new ADR is warranted because the agent-versus-Operator boundary and future
Role expansion outlive a CLI spelling. The older records remain intact.
