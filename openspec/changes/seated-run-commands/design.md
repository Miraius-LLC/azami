# Design

## Current baseline

The [Team CLI command table](../archive/2026-12-24-rename-run-to-team/design.md#stage-1-authoritative-command-table)
owns current spellings, selectors and authority. The existing operations
(Stage A) use `member add` to fill vacant Roles, `member delete` for removals,
and `member move` for moves.
A seated coordinator uses verified Member authority by default. `--team` selects
the Team, and `--operator` explicitly selects owning Operator authority where
supported. `team create` creates a separate Team with separate work.

### Create Roles with initial seats

Role addition (Stage B) extends `member add`. Repeat `--new-role ROLE@LABEL`
once per new Role and its initial seat. Keep one `ROLE@LABEL` pair as the unit of input.
For example, after `azami member show`, `azami team show run:work` and
`azami pane list` identify the acting seat, target Team and ready panes:

```sh
azami member add --team run:work \
  --new-role helper-1@work-a --new-role helper-2@work-b \
  --new-role helper-3@work-c --new-role helper-4@work-d
```

`--new-role` declares creation explicitly, so a typo in the existing vacant-Role
form cannot grow a Team. Pairing each Role with its pane in one argument avoids
repeating names in a separate list and makes unseated additions inexpressible.
`--role` would also read as a selector for an existing Role. An independent Role
command would split the atomic operation agents need.

The explicit new-Role batch and the existing positional/`--add` vacant-Role batch are mutually
exclusive at parse time. Help shows both modes together. A mixed batch is
rejected with instructions to run separate commands. An unknown existing Role
and an occupied Role have distinct errors that direct the caller to the same
Team's `team show` in the current authority mode. That read lists vacant effective
Roles for an active Team's coordinator or owning Operator.
`member add` keeps its Team selection and authority rules, including explicit
owning Operator mode and transaction-time revalidation of a seated coordinator.
A caller with multiple seats must resolve a unique eligible actor before writing.

Each new Role has the existing Role shape (an ID). Reject invalid or duplicate
Role IDs, any existing effective Role (even if vacant), reuse of a pane, and
stale or ambiguous targets. Keep coordinator authority pinned to the original
coordinator Role. Deleting or moving a Member does not delete its effective Role.
Preserve original Formation TOML/digest and start
facts; derive effective Roles from the original definition plus additive
Events. The Formation file on disk is not rewritten, so a later independent
Team still uses its submitted definition. Team show/picker output must
identify original versus added Roles without confusing an effective view
with the original digest.

### Recorded command and retry authority

Reuse the existing seating envelope and seat events. For N Role/label pairs
with N > 0, commit the following contiguous range in one transaction:

1. `run_roles_added` v1 is the Role-addition acceptance header at `first_sequence`.
   Its versioned payload carries the ordered Role IDs and the canonical
   Role-addition intent digest over the operation/version, Team and ordered Role/label pairs.
   Its actor metadata records the original authenticated member, Role and
   pane/session binding, or the explicit owning Operator identity. Persist the
   command ID throughout the range. Keep the existing vacant-Role seating header and intent bytes.
2. `SeatingPlanApplied { entries: N }` immediately follows. It is the existing
   batch header and carries the count of following seat events.
3. The next N events are `ChangeSeat(Add)` entries, one per new Role, in the
   accepted pair order. Each contains the resolved Role, Member and binding
   (including Node and pane). `last_sequence` points to the final seat event.
   The new mode permits only additions, so there are no handover events. Replay
   applies the Role event first, then the counted seating batch. Return only
   the allocations recorded by those Add entries.

After authorizing the caller on the current Team, look up the command ID before
resolving labels or checking Role availability. Compare Team, header kind and
version, original actor and intent digest, in that order. The Role-addition matcher
recognizes its versioned acceptance header followed by the existing counted
seating envelope. Validate the full persisted range before returning a match:
N must agree with the Role count, seating header count and actual length N + 2.
All events must share the command, Team and recorded actor. Each seat entry must
be an Add matching its ordered Role ID, with one seat per Role. Reject truncated,
extra, misordered or mismatched entries as invalid ledger data. Retain the vacant-Role seating
matcher for ranges starting with `SeatingPlanApplied`.
A well-formed range from the other mode conflicts in either direction, even
if the requested Role/label pairs are identical. Missing or malformed persisted
range data is a ledger error. On a match, replay through `last_sequence` and read
the recorded allocation. A changed label binding or later seating change does
not alter that result. An absent range proceeds to the normal new-write checks.
Repeat the lookup and matching at the write boundary to cover concurrent retries.

Role addition checks current write authority for both new writes and retries. Use
current live Team state and a currently verified coordinator seat, or explicit
current owning Operator authority. Compare the authenticated actor and binding
against the original header before returning any historical result. Read current
state and the recorded range under one consistent transaction boundary, with
binding verification at result release. Verify the Member credential against
the live Worker lease and the credential's observation revision both before
committing a Role addition and before returning an allocation, including
both retry paths. Keep the existing vacant-Role seating retry rules
separate. Role-addition replay never truncates history to recover past authority or substitutes
a status-read permission. Ordinary Members, successor coordinators, a former
coordinator, another owner, a different Team and closed Teams cannot retrieve
that result. A fresh write checks current authority, revision and binding again
inside its write transaction. Authority or binding changes after preparation
reject the complete batch with no command or allocation recorded.

### Shared effective Roles and upgrade boundary

Expose one ordered effective-Role projection on the domain Team: original
Roles in definition order followed by additions in committed event/pair order.
Use it for picker construction, `member show` seat discovery (including the
storage scan in `ledger.rs:876`), Team list projections where they consume
Roles, and seating order/validation. Keep Team list's existing metadata and
visibility. Older CLI reads against a capable server use the same projection
through their existing response contracts and visibility checks. Original
Formation and coordinator facts remain separate. A same-Formation follow-on
uses only its submitted definition. Test that an added Role is absent unless
explicitly present in that new definition.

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
readers retire. Registration itself calls `activate` before returning, and
renewal can also activate. An upgrade can cross the rollback boundary at startup
without any Role-addition request, including a registration transaction that commits
before startup later fails. Verify rollback against the durable activation state,
not against the presence of Role events or the startup result. A binary lacking
the version can reopen the same Ledger only before activation. Once active,
recovery on that Ledger requires a compatible reader. Restoring an older backup
is separate disaster recovery and loses subsequent writes. Never clear activation
to enable downgrade.

Verify this lifecycle separately on SQLite and disposable PostgreSQL: overlap
old/new readers, reject a valid addition without partial writes, retire/expire
the old lease, activate and commit, replay after restart, and reject old-reader
readmission both before the first new Event and after writers/readers restart.
Add a new mechanism only if a concrete gap in the existing lease/activation
contract is demonstrated and documented; this proposal identifies none.
Regenerate protocol bindings and gate use on server capability; earlier
clients remain usable without claiming they can edit state with added Roles safely.
No data migration, old Event payload rewrite, or Task handover is justified
merely by adding empty Roles.

### Four-window acceptance

With all original Roles occupied and Tasks active, add four new Roles and ready
panes with the example above. The response identifies the Team, command and
added Role, Member and pane identities. `team show` shows effective Roles and
distinguishes additions from the original definition. Each added Member verifies
its seat with `member show`, receives assigned work via `task list`, and writes
a report with `task write`. The coordinator reads it with `task read`. Existing
Tasks, bindings and Deliveries continue under their original identities.

On unsupported servers or blocked activation, explain the missing support with
existing typed diagnostics. Keep the caller's authority and existing Team.

## Delivery order

Verify filling vacant Roles via the Team CLI command tree. Then implement and
verify Role-addition replay, protocol and storage compatibility before enabling the
new `member add` mode. Review ADR 0011 and the tasks before enabling writes.

## Historical vacant-Role seating design before adopting the Team CLI commands

The following preserves the rationale and evidence for the earlier public
interface. Use the Team CLI command table for executable syntax and retry rules.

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
Role addition requires new effective-Role facts and storage compatibility work.

### Goals / Non-Goals

**Goals:** Let seated callers intentionally use their own authority; let the
coordinator add ready panes without stopping existing Tasks; preserve actor,
retry, binding and concurrency checks.

**Non-Goals:** Distributing Operator tokens, implicit actor fallback, automatic
pane/agent spawning, ordinary-Member seating writes, Task migration between
Runs, or rewriting Formation files/recorded start facts. Creating Roles with initial seats builds on the ability to fill existing vacant Roles. Each operation is useful on its own.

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

### Fill existing vacant Roles in one command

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
`--as-member` both pane listing and seating use Operator credentials. A
window marked `ready` can be added before its conversation starts. For
`identity_pending`, check that an agent is running in that window and list
again. Stale or unknown evidence requires its existing recovery guidance. Replace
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

Filling vacant Roles needs no migration or protocol change. Rollback retains
Ledger readability and the same add-only intent; users of a pre-fold binary must use
its `member add` spelling, with the same ID, ordered inputs and actor mode.
Do not generate a new command ID to recover an uncertain outcome.

### Compare ways to gain four seats

| Path | Ledger and replay | Delivery and Task consequences | Size and recommendation |
| --- | --- | --- | --- |
| Fill four existing vacant Roles | Existing add-seat batch, actor and intent records | Existing work stays in place; new Members can receive later Tasks | Smallest change. Uses existing Event kinds. |
| Start a same-Formation follow-on Run | Existing StartRunRequest/source authority and new Run start facts; edited Formation can name more Roles | Old Tasks remain owned by the old Run. No automatic handover, shared inbox, credential retargeting or retirement. Multiple seats can make discovery ambiguous | Expose follow-on creation as its own command alongside vacant-Role seating. Keep its behavior separate from `run seat --add`. |
| Migrate live Tasks into a follow-on | New cross-Run lineage, authority, report routing, retry/cancel reconciliation and migration transaction contract | Must resolve in-flight input, leases, reports, old/new destinations and duplicate delivery; task IDs cannot simply be rewritten | Larger and unnecessary for this goal; excluded |
| Add non-coordinator Roles to this Run | New additive Role facts, effective-Role projection, compatibility policy and atomic Role+seat command | Existing Task/Delivery ownership and bindings stay untouched; no cross-Run migration | Expands capacity after the vacant-Role operation is available |

Starting a follow-on Run is already authorized while its source is active.
It is not necessary or appropriate to end the source first (ended source
coordinators fail current authority checks). Its Formation ID must match,
though the submitted definition may differ. Show both source and new Run IDs
and preserve old selectors; do not silently make the new Run the default.
Reuse the original start command ID and inspect uncertain outcomes before
retrying. Filling vacant Roles does not change existing start replay semantics.
