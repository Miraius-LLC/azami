# Design

## Context and evidence

### Verified source baseline

At `cdc3d4a`, explicit seated Run commands and add-only `member add` are
implemented. `apps/cli/src/formation.rs` contains `MemberAddArgs`, deterministic
`added_member_id`, canonical intent lookup and one `apply_seating_plan` call.
`RunSubcommand::Seat` separately accepts explicit `--seat ROLE=MEMBER@LABEL`,
`--vacate ROLE`, and `--reseat SOURCE=DESTINATION`. `apps/azami/src/main.rs`
retains explicit actor selection and pins inferred origin/pane/session through
execution. These are inspected facts, not a new runtime verification.

The coordinator reported two independent reviews choosing one seating entry
point and an agent hesitating between `member add` and `run seat`. Those are
reported observations, not trials rerun for this design. The reviewed revision uses
`run seat --add`; the implementation retains the original add-only contract. Remote-only commits
`f20efbb` and `6beb0aa` address Worker PATH/recovery and are not incorporated by
this design-only revision. Branch-only seating work must not be mistaken for
missing functionality based on the integration branch alone.

The existing application/storage coordinator boundary, atomic seating revision
checks, recorded intent replay and minimal Member pane inventory are retained.
Stage B still requires new effective-Role facts and storage compatibility work.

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

| Command after implementation | Authority and invocation |
| --- | --- |
| `pane list` | M/C with explicit `--as-member` and selected Run; O by default; minimal Member inventory only |
| `run start` independent | O; no source Run |
| `run start` follow-on | C of the active source Run with `--as-member`; same Formation, inherited owner, no Task migration |
| `run seat --add ROLE@LABEL ...` | C with `--as-member`; O by default with `--run`; auto IDs, vacant Roles only, one atomic batch |
| `run seat --seat ROLE=MEMBER@LABEL` | Existing C/O plan with explicit Member IDs; replacement requires an explicit vacate in the plan |
| `run seat --vacate` / `--reseat` | Existing C/O removal / movement contract; never implied by `--add` |
| `run end` | C with `--as-member` or O; existing lifecycle restrictions |
| `run status` | M/C with `--as-member` or O; existing visibility |
| `task create/close`, `report`, `inbox` | Existing Member-scoped permissions unchanged |
| `task cancel/reports` | Existing Member/Operator permissions unchanged |
| `run abandon-input`, Worker enrollment/revocation | Operator only |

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

`run seat --add` uses the same authority selection as every other `run seat`
operation: `--as-member [MEMBER_ID]` explicitly selects the coordinator seat;
without it the command uses Operator credentials and requires `--run`.
`--add` does not implicitly change actor mode. Do not add an `--operator`
flag or infer Member mode from missing credentials. Reuse the existing shared
selector resolver and retain the discovered origin/pane/session until dispatch.
Failure output preserves selected IDs without claiming write authorization.
For continuing work, pin `--run`: if one of two Runs ends, fully omitted
selectors would select the remaining active Run.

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
azami run seat --as-member --add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d
```

Each `--add` entry is `ROLE@EXACT_PANE_LABEL`; split at the first `@`,
with shell quoting for labels containing spaces. Generate Member IDs
deterministically from the command ID and ordered Role selection; return the
actual IDs. Reuse existing explicit `--seat ROLE=MEMBER@LABEL` syntax in
`run seat` when the caller needs to choose Member IDs. No new Member-ID prefix
policy is implied. Disallow duplicate Roles/targets and empty selections.

`--add` accepts one or more entries and may repeat; flatten entries in their
original order. It requires a nonempty selection and is mutually exclusive with
`--seat`, `--vacate`, and `--reseat`. Reject mixtures and bare `ROLE@LABEL`
positionals as ordinary argument errors before observation or credential I/O.
Do not infer a mode from punctuation or extend `--seat` to accept auto-ID input.
`--seat` retains its explicit-ID syntax and existing plan semantics. `--add`
rejects an occupied Role even if another entry might appear to free it.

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

### Help: add, replace, remove

`run seat --help` will present three short sections in English and Japanese,
followed by existing `--reseat` guidance. All agent examples explicitly select
Member mode. Render the actual parser's help and parse every example in tests.

| Intent | Example | Required explanation |
| --- | --- | --- |
| Add / 追加 | `azami run seat --as-member --add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d` | Existing vacant Roles named in the Formation captured at Run start; pane list lists window labels, not Roles; automatic Member IDs; all or none; cannot replace |
| Replace / 入れ替え | `azami run seat --as-member --vacate review --seat review=new-reviewer@review-pane` | Explicitly remove and replace in one plan; seats with unfinished Tasks cannot be vacated, previous Member IDs cannot be reused; not Task handover or conversation recovery |
| Remove / 外す | `azami run seat --as-member --vacate review` | Vacate only; do not end the Run or cancel Tasks implicitly |

Before additions, list labels with `azami pane list --as-member`. Without
`--as-member` both pane listing and seating use Operator credentials. For
`identity_pending`, complete one interaction in that pane and list again;
stale/unknown evidence requires its own existing recovery guidance. Replace
example Role/label/Member names before running. In multiple Runs, add
`--run '[RUN ID]'` to inventory and seating commands. Keep `--reseat
SOURCE=DESTINATION` described as moving the current Member/session between
Roles, not creating a new Member or rebinding a session.

Keeping `member add` offers a shorter intrinsic-Member command and separates
safe additions from explicit seating plans, but asks users to choose between
two commands for the same Run membership goal and gives them different actor
defaults. Consolidating under `run seat` puts add/replace/remove in one help
page; the explicit `--add` boundary preserves safety. This is the selected
trade-off, not a measured claim that the new spelling eliminates confusion.

### Cutover and recorded-command compatibility

Remove the public `member add` entry and its help/examples when the fold ships;
keep `member current`. No hidden alias or special redirect is proposed. Update
active guides, skills and recovery commands to the new form in the same
implementation candidate; historical records remain unchanged.

Retain the existing add-only output fields, error classification, exit codes,
canonical intent version/tag (`member-add`) and deterministic ID domain
(`member-add-v1`). These internal strings are recorded contracts, not public
command names. Preserve actor scope and ordered Role/label entries byte-for-byte.
A recorded Member-mode `member add` retry becomes `run seat --as-member ...
--add ... --command-id ORIGINAL`; a recorded Operator-mode retry becomes
`run seat --run ... --add ... --command-id ORIGINAL`. Supply the original
Run/Member selectors explicitly. Look up historical intent before current
labels, returning the original IDs without extra Events, even after labels
change. Changing mode, Run, order or labels under the same ID still conflicts.
Normal explicit-`--seat` intent remains distinct; never reinterpret one mode's
recorded result as another. Preserve normal current-authority checks.

No migration or protocol change is needed for Stage A. Rollback retains Ledger
readability and the same add-only intent; users of a pre-fold binary must use
its `member add` spelling, with the same ID, ordered inputs and actor mode.
Do not generate a new command ID to recover an uncertain outcome.

### Compare ways to gain four seats

| Path | Ledger and replay | Delivery and Task consequences | Size and recommendation |
| --- | --- | --- | --- |
| Fill four existing vacant Roles | Existing add-seat batch, actor and intent records | Existing work stays in place; new Members can receive later Tasks | Smallest, Stage A; no new Event kind |
| Start a same-Formation follow-on Run | Existing StartRunRequest/source authority and new Run start facts; edited Formation can name more Roles | Old Tasks remain owned by the old Run. No automatic handover, shared inbox, credential retargeting or retirement. Multiple seats can make discovery ambiguous | Expose the legitimate command in A, but never use it secretly to implement `run seat --add` |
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

Extend `run seat --add` with repeated `--new-role ROLE` options. This option
is allowed only with `--add`, not mixed explicit seating/removal. A new Role must
also appear in the same command's selections; no implicit Role creation from
misspellings. For example, adding four Roles and seats is one invocation:

```sh
azami run seat --as-member --add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d --new-role helper-1 --new-role helper-2 --new-role helper-3 --new-role helper-4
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
$ azami run seat --as-member --add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d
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

If the four Roles do not exist in Stage A, `run seat --add` instead rejects the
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
and member-identity resolver. A2: add-only `run seat --add` plus the four-window
vacant-Role exercise. Both preserve current Ledger formats. B: after Stage A, add effective-Role replay/protocol/storage
support, then enable the explicit --new-role path with its acceptance exercise.
Each intermediate develop build remains usable; no advertised command precedes
its complete authorization and recovery path. Do not archive the full goal as
complete merely because A is useful.
