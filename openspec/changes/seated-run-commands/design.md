# Design

## Context and evidence

This is a source-based proposal, not implemented CLI syntax. Examples use the
planned noun/verb and Task terminology; current source still says Assignment.

- `packages/application/src/authorization.rs:83` revalidates scope, current
  occupant and binding. Lines 115–141 distinguish Member reads, coordinator
  Task operations, and Operator/coordinator seating/end authority.
- `authorization.rs:169` authorizes a current coordinator's same-Formation
  follow-on. `formation.proto:579–590` already carries `source_run_id`.
  `apps/server/src/run_commands.rs:183–196` checks source Run authority;
  `packages/storage/src/ledger/seating.rs:75–97` repeats source ownership,
  Formation identity and current coordinator checks inside the write transaction.
- `apps/azami/src/main.rs` selects `configured_operator_client()` for Run
  commands. `apps/cli/src/formation.rs:1655` sends StartRunRequest with default
  source_run_id. The CLI cannot request the existing coordinator start path.
- `apps/server/src/run_commands.rs:295–307` restricts the existing picker view
  to seating authority for a specified Run, or Operator without a Run. It
  returns deployment-wide observations. The seating portion includes raw
  session identifiers (`:314–330`), so opening this whole RPC to ordinary
  Members would expose more than a pane list needs.
- `domain/formation/src/run/seating.rs:333–346` rejects unknown or occupied
  Roles. Only start-time definition Roles exist today. `seating.rs:282–365`
  checks per-Run placement conflicts; there is no basis here to promise that
  starting another Run automatically transfers or retires old seats.
- `apps/cli/src/formation.rs:1269–1324` resolves an exact label into current
  Node/pane/session/binding revision. The pane-readiness follow-up owns pending,
  stale and unknown guidance. `packages/application/src/run_commands.rs:627`
  reserves input-abandonment to the Operator.

## Goals / Non-Goals

**Goals:** Let seated callers intentionally use their own authority; let the
coordinator add ready panes without stopping existing Tasks; preserve actor,
retry, binding and concurrency checks.

**Non-Goals:** Distributing Operator tokens, implicit actor fallback, automatic
pane/agent spawning, ordinary-Member seating writes, Task migration between
Runs, or rewriting Formation files/recorded start facts. Stage B follows Stage A under the maintainer direction; Stage A remains independently useful.

## Decisions

### Command and authority matrix

M = verified current ordinary Member; C = current coordinator (also a Member);
O = owning Operator. Every Member permission below requires an active seat.
Ended Runs keep existing exceptional late-receipt access; this proposal does
not broaden it. Worker credentials alone do not grant these CLI permissions.

| Planned command | Current server | Current CLI | Proposed authority and invocation |
| --- | --- | --- | --- |
| `pane list` | O without Run; C/O with Run through picker view; M denied | `run panes` uses Operator client, no Run selector | M/C with explicit Member mode and selected Run can read a minimal pane inventory; O retains deployment listing |
| `run start` first independent Run | O only, no source Run | Operator only, source omitted | O unchanged; M denied |
| `run start` follow-on | C of active source Run, same Formation ID; source owner inherited; O must use independent start without source | No Member path | C via `--as-member [MEMBER_ID]`, actor `--run` maps to source_run_id; no Task migration |
| `run seat` | C/O; ordinary M denied | Operator only | C through explicit Member mode; O unchanged; M denied |
| `member add` (new) | No command; existing seating add supports C/O into vacant defined Roles | Absent | C by default Member-mode intent; explicit `--operator` permits O; M denied. Add-only, no replacement |
| `run end` | C/O; open work and unresolved Delivery rules still apply | Operator only | C through Member mode; O unchanged; M denied |
| `run status` | Active M/C/O, with existing visibility differences | `status` supports explicit Member selectors | Preserve M/C/O and compose verified omission; no broader Delivery visibility |
| `task create`, `task close` | C only | Explicit Member path in `assign` | Preserve C-only semantics; not expanded to O by this change |
| `task cancel` | C/O | Member/Operator paths | Preserve C/O and explicit mode |
| `task reports` | Assigned M, C or O | Existing report-read surface | Preserve existing scope; no cross-Run or unrelated-Member access |
| `report`, `inbox` | Assigned M reports; recipient M reads its inbox | Explicit Member path | Preserve self-scoped access, compose omission |
| `run abandon-input` | O only | Operator only | Remains O-only; this rare irreversible recovery is not general seating authority |
| `worker pairing/revoke` | O only | Operator setup commands | Unchanged; this proposal does not grant enrollment administration |

Allowing every Member to add/vacate seats would reduce coordinator bottlenecks,
but permits conflicting topology edits, authority changes and unintended Task
handover by ordinary task recipients. Read access plus coordinator mutations
meets the observed workflow with existing authority. Prefer that boundary.
The owner remains a recovery authority; agents never receive its token merely
to work around a missing CLI path.

### Explicit actor intent and selector omission

For dual-authority `pane list` and `run start/seat/end/status`, retain the
existing Operator default. A present `--as-member` opts into Member mode;
an optional value supplies the Member ID. With no value, discovery may fill
it. `--run` identifies the actor's Run; for follow-on start it is the source
Run, not the newly created Run. Reject conflicting mode flags before I/O.

`member add` inherently requests Member mode, so the common command needs no
authority flag. It accepts optional `--run` and `--as-member MEMBER_ID` for
explicit targeting, and an explicit mutually exclusive `--operator` for O.
Its command name establishes intent before credential resolution; this is
not fallback based on missing credentials. Reconcile this parsing contract
with discover-member-identity's shared selector resolver rather than adding
a second discovery path.

Exactly one verified active seat may fill omitted selectors. When either
selector is omitted, apply any supplied selector and require exactly one
matching verified seat. Zero or multiple matches stop dispatch. Fully explicit Run and Member
selectors use normal binding and authority verification even when the caller
has multiple seats. For example, a coordinator seated in two active Runs can
explicitly select either Run and its Member to execute an authorized command.
Supplied mismatches and verification failures always stop dispatch. After a
definitive rejection, show static `azami member current` guidance without retrying with another
actor. The dispatch and storage transaction revalidate current authority;
a coordinator changed after discovery cannot write using an old seat.

### Pane inventory without a seating-authority leak

Add a capability-gated, Run-authorized pane-list read (proposed capability
`formation.member-pane-list`) using normal Member credentials. Return only
Node ID, pane ID, label, freshness, seating eligibility and bounded next-step
codes from the existing observation projection. Allow active M/C to see
available panes in the same deployment, including unseated panes on enrolled
Nodes, because those are the targets they need to name. This explicitly grants
inventory visibility (including labels), not other Runs' seats, Task contents,
raw session identifiers, credentials or full picker state. The deployment is
the inventory trust boundary; do not claim cross-tenant isolation.

Keep coordinator writes on the existing verified picker/seating boundary.
For follow-on start, read the picker using the source Run, then send that Run
as source_run_id. Do not weaken the no-Run picker branch or the Member check
on run-specific mutation preparation just to enable ordinary Member reads.
Old servers lacking the read capability return the established protocol
incompatibility guidance; do not try an Operator request instead.

### Stage A: one-command addition to existing vacant Roles

Proposed short syntax:

```sh
azami member add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d
```

Each positional entry is `ROLE@EXACT_PANE_LABEL`; split at the first `@`,
with shell quoting for labels containing spaces. Generate Member IDs
deterministically from the command ID and ordered Role selection; return the
actual IDs. Reuse existing explicit `--seat ROLE=MEMBER@LABEL` syntax in
`run seat` when the caller needs to choose Member IDs. No new Member-ID prefix
policy is implied. Disallow duplicate Roles/targets and empty selections.

This is an add-only adapter over one seating plan, not a loop of four RPCs.
It cannot vacate or replace a seat. Read the recorded command intent before
resolving current labels on a retry, preserving the existing replay contract.
Record a bounded canonical intent containing actor scope and ordered selectors;
changed Role/label mappings on the same command ID conflict. Fresh discovery
must establish caller authority, but a committed retry must not fail merely
because pane labels later changed. Return Run ID, command ID and all Role,
Member, Node and pane IDs; on uncertain outcomes show an inspection command
and the original command ID/intent, never generate a fresh ID to retry.

A vacant-Role addition does not withdraw any current Member, so existing Tasks,
Deliveries, leases, bindings and reports remain in the same Run unchanged.
Keep existing optimistic seating revisions and transaction preconditions.
Concurrent topology edits or a changed target binding reject the whole plan;
none of the four additions commits partially. Ordinary Task activity on
unaffected Members must not force closure or become a new global lock.

### Compare ways to gain four seats

| Path | Ledger and replay | Delivery and Task consequences | Size and recommendation |
| --- | --- | --- | --- |
| Fill four existing vacant Roles | Existing add-seat batch, actor and intent records | Existing work stays in place; new Members can receive later Tasks | Smallest, Stage A; no new Event kind |
| Start a same-Formation follow-on Run | Existing StartRunRequest/source authority and new Run start facts; edited Formation can name more Roles | Old Tasks remain owned by the old Run. No automatic handover, shared inbox, credential retargeting or retirement. Multiple seats can make discovery ambiguous | Expose the legitimate command in A, but never use it secretly to implement member add |
| Migrate live Tasks into a follow-on | New cross-Run lineage, authority, report routing, retry/cancel reconciliation and migration transaction contract | Must resolve in-flight input, leases, reports, old/new destinations and duplicate delivery; task IDs cannot simply be rewritten | Larger and unnecessary for this goal; excluded |
| Add non-coordinator Roles to this Run | New additive Role facts, effective-Role projection, compatibility policy and atomic Role+seat command | Existing Task/Delivery ownership and bindings stay untouched; no cross-Run migration | Stage B after Stage A, completing capacity expansion |

Starting a follow-on Run is already authorized while its source is active.
It is not necessary or appropriate to end the source first (ended source
coordinators fail current authority checks). Its Formation ID must match,
though the submitted definition may differ. Show both source and new Run IDs
and preserve old selectors; do not silently make the new Run the default.
Reuse the original start command ID and inspect uncertain outcomes before
retrying. Stage A does not change existing start replay semantics.

### Stage B: additive Roles after Stage A

Extend `member add` with repeated `--new-role ROLE` options. A new Role must
also appear in the same command's selections; no implicit Role creation from
misspellings. For example, adding four Roles and seats is one invocation:

```sh
azami member add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d --new-role helper-1 --new-role helper-2 --new-role helper-3 --new-role helper-4
```

Each new Role has the existing Role shape (an ID); this does not create new
coordinator authority. Reject duplicates, existing Roles, or an attempt to
change the coordinator. Preserve original Formation TOML/digest and start
facts; derive effective Roles from the original definition plus additive
Events. The Formation file on disk is not rewritten, so a later independent
Run still uses its submitted definition. Run status/picker output must
identify original versus added Roles without confusing an effective view
with the original digest.

Use one capability-gated additive command for Roles plus seats, rather than
calling separate add-Role and seat APIs. Proposed Event name `run_roles_added`
is new, not a rename of stored events. Its payload records ordered Role IDs,
actor, command identity and the validated seating batch association. Validate
all changes, bindings, command replay and current coordinator authority in the
same storage transaction. Old Runs with no additions replay identically.

Audit every use of start.definition.roles: picker construction, authorization,
seating ordering/revision, Member discovery, and replay must use effective
Roles where appropriate, while original start facts remain immutable. Define
an explicit storage compatibility policy before writing the new Event; do not
invent a generation bump or a second gate when the existing registry suffices.

Reuse ADR 0005's reader leases and `packages/storage/src/ledger/event_registry.rs`:
register the new kind/version in reader advertisements; `activate` enables only
the intersection supported by live readers and persists activation monotonically.
While any incompatible reader has a live lease, reject the Role-plus-seat command
through the existing `EventKindUnavailable` gate inside its write transaction.
No Role fact, effective Role, seat or command result may commit, and existing
Tasks and Deliveries remain unchanged. A protocol capability alone does not
establish storage readiness. After old readers retire or expire, the registry
may activate the version when all remaining live readers support it. Reader
admission checks activated versions and returns `ReaderIncompatible` for an old
reader attempting to return, even before the first new Event or after all prior
readers retire. Never clear activation to enable downgrade.

Verify this lifecycle separately on SQLite and disposable PostgreSQL: overlap
old/new readers, reject a valid addition without partial writes, retire/expire
the old lease, activate and commit, replay after restart, and reject old-reader
readmission both before the first new Event and after writers/readers restart.
Add a new mechanism only if a concrete gap in the existing lease/activation
contract is demonstrated and documented; this proposal identifies none.
Regenerate protocol bindings and gate use on server capability; Stage A
clients remain usable without claiming they can edit Stage B state safely.
No data migration, old Event payload rewrite, or Task handover is justified
merely by adding empty Roles.

### Four-window walkthrough (proposed UI, not current commands)

The user opens four Herdr panes and starts supported agents. The coordinator
has one verified active seat in `run:work`; existing Tasks are still open.
For Stage A the Run was started with vacant helper-1 through helper-4 Roles.
For Stage B, those Roles can instead be created explicitly in the add call.

```text
$ azami member current
Run       Member       Role
run:work  member:lead  lead

$ azami run status --as-member
Run: run:work
Seated Roles: 4
Open Tasks: 3

$ azami pane list --as-member
Node    Pane   Label   State     Next action
node:a  p10    work-a  ready     —
node:a  p11    work-b  pending   Complete a first agent turn; list again
node:a  p12    work-c  ready     —
node:b  p07    work-c  ready     Rename one pane label; list again
node:a  p13    work-d  ready     —
```

These readiness labels and next-action codes are owned by expose-formation-cli.
Only advise a first turn when the observation evidence supports that remedy;
unknown/stale state instead requests renewed observations/Worker recovery.
Azami does not send an arbitrary first prompt or guess an agent session.
The user completes the first turn in work-b and gives the unrelated duplicate
a distinct label in Herdr. The coordinator lists again; all four desired
labels are unique and ready. Then:

```text
$ azami member add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d
Run: run:work
Command: seat:add-four-example
Added 4 Members
Role      Member             Node    Pane
helper-1  member:example-1   node:a  p10
helper-2  member:example-2   node:a  p11
helper-3  member:example-3   node:a  p12
helper-4  member:example-4   node:a  p13

$ azami run status --as-member
Run: run:work
Seated Roles: 8
Open Tasks: 3
```

IDs are illustrative, not caller-generated IDs to copy. The final status still
shows the three original Tasks with the same IDs, assignees and Delivery
state; addition did not close or cancel them. In each added pane, verify
`azami member current` resolves its own seat. The coordinator then creates a
new Task for an added Member. From that Member's own pane, run `inbox`, verify
the assigned Task is present, and submit a `report`; verify the report is
retained under the correct Member and Task in the same Run. Continue an
original Task and submit a report from its original Member as well, confirming
unchanged Task IDs, assignees and Delivery ownership. No Operator token is
used by any agent pane.

Repeat inbox/report attempts for the added Member from a different Node and
from a different pane on its Node: both must fail binding verification without
inbox disclosure, a recorded report or actor fallback. In a separate ended-Run
fixture, the same Member's inbox/report must fail active-seat authorization;
existing exceptional late-Receipt rules do not authorize normal work. These
are Stage A acceptance tests, not a claim that runtime trials have run.

If the four Roles do not exist in Stage A, member add instead rejects the
whole request, names the missing Roles in authorized output, and explains
that it can only fill defined vacant Roles. It does not suggest stopping
Tasks or silently start another Run. After Stage B is shipped,
the coordinator repeats the one command with explicit --new-role entries
as above. A pending/ambiguous target likewise prevents all four writes;
retry only after refreshing observations and preserving command identity
when the outcome was uncertain. JSON exposes the same bounded results and
next actions without secrets; terminal prose is localized.

## ADR and compatibility

[Proposed ADR 0011](../../../docs/adr/0011-seated-run-authority.md) owns the
durable actor/inventory boundary. ADR 0003 remains the transport, token and
capability contract; 0004 remains actor-attributed, atomic, replayable Ledger
state; 0007 remains attachment to existing agents, not spawning. Stage B's
additive effective Roles refine 0004 without rewriting historical decisions.
An authority change deserves a new ADR rather than silently changing those
records. Number 0010 is reserved for automatic Worker startup.

## Risks / Trade-offs

- Inventory labels may reveal workspace names → explicitly grant minimal
  deployment inventory visibility and redact sessions/Task bodies; preserve
  authenticated Run scope rather than treating any Worker as a Member.
- Coordinator changes between lookup and dispatch → transaction revalidation.
- Two commands choose the same vacant Role → existing revision/conflict rules,
  no partial success and no blind replay under a new command ID.
- Stage A cannot add undefined Roles → state that limitation clearly and track
  Stage B separately; do not claim follow-on Runs preserve active work context.
- Stage B adds persistent semantics → compatibility policy, old-ledger replay
  fixtures and a distinct reviewable stage before enabling writes.

## Delivery order

A1: explicit Member Run paths and minimal pane read after the noun/Task changes
and member-identity resolver. A2: add-only member add plus the four-window
vacant-Role exercise. Both preserve current Ledger formats. B: after Stage A, add effective-Role replay/protocol/storage
support, then enable the explicit --new-role path with its acceptance exercise.
Each intermediate develop build remains usable; no advertised command precedes
its complete authorization and recovery path. Do not archive the full goal as
complete merely because A is useful.
