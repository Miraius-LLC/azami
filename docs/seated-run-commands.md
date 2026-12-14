# Use seated authority for Run operations

Run commands and `pane list` keep their Operator default. Select Member mode
explicitly with `--as-member`; without its value, the shared seat resolver
fills missing selectors. Fully explicit selectors never use discovery to
change the requested actor. Missing or rejected credentials never switch
between Operator and Member modes.

```sh
azami pane list --as-member
azami run status --run '[RUN ID]' --as-member '[MEMBER ID]'
azami run start --formation formation.toml --run '[SOURCE RUN ID]' --as-member '[COORDINATOR ID]' --seat 'lead=leader@lead-pane'
azami run seat --run '[RUN ID]' --as-member '[COORDINATOR ID]' --seat 'review=reviewer@review-pane'
azami run end --run '[RUN ID]' --as-member '[COORDINATOR ID]'
```

Replace bracketed IDs and seating selections before executing. With multiple
active Runs, provide `--run` to select a unique matching seat, or supply both
selectors. Zero or multiple matches stop and point to `azami member current`.
Every command still verifies the local binding and current server authority.

Active ordinary Members can list minimal deployment pane inventory. Labels
are visible throughout the deployment; do not place private work names or
secrets in them. This read returns no raw sessions, binding revisions, other
Runs' seats or Task contents. It does not authorize seating changes. An older
server lacking the Member inventory capability fails without trying Operator
credentials.

Only the current coordinator can use Member mode to seat colleagues, end a
Run, or start a same-Formation follow-on. Start uses `--run` as the source;
its owner is inherited. Output distinguishes `source_run_id` from the new
`result.run_id`. Existing Tasks remain in the source Run, and no default seat
is silently changed. Preserve the command ID and original intent for recovery.
An ended source Run cannot authorize a new start. The server checks authority
again at the write boundary, including changes after client preparation.

Successful JSON includes an `actor` object (`mode`, and Member `run_id` and
`member_id`); terminal output names the selected mode and seat. Error output
identifies the mode and selected Run/Member IDs; selection is not write authorization.
Input abandonment and Worker administration retain their existing Operator
requirements. Additive Role creation remains Stage B; these Run paths do not implement it implicitly.

## Add four colleagues to existing vacant Roles

Start with a Run whose Formation defines four vacant helper Roles. Open four
Herdr panes, start supported agents, and inspect `azami pane list --as-member`.
Complete an initial agent turn only when the readiness guidance requests it;
refresh stale observations and give duplicate pane labels distinct names.

```sh
azami run seat --as-member --add helper-1@work-a helper-2@work-b helper-3@work-c helper-4@work-d --command-id '[UNIQUE COMMAND ID]'
```

Replace the command ID before running. `--as-member` explicitly selects the
coordinator seat. With multiple Runs add `--run '[RUN ID]'`; without
`--as-member`, seating uses Operator credentials and requires `--run`.
Check vacant Role names in the Formation used to start the Run: `pane list`
lists window labels, not Roles. Do not switch actors to bypass a rejection.

The command fills existing vacant Roles in one atomic batch. It cannot create
Roles, replace seats or start another Run. Duplicate Roles/targets, absent or
occupied Roles, pending identity, ambiguous labels and stale/unknown evidence
reject the whole batch. Existing Tasks, assignees, Delivery evidence and reports
stay in the same Run. Missing Roles require a different vacant-Role selection;
Stage B Role creation is not available in this command.

JSON `result` contains `run_id`, `command_id` and `added`, with each added
`role_id`, `member_id`, `node_id` and `pane_id`. Use returned Member IDs rather
than deriving them yourself. IDs are deterministic within the original command
and ordered Role selections. On an uncertain outcome, inspect the selected Run
and preserve the original command ID, mode, selectors and ordered additions.
Never generate a fresh ID for a blind retry. Committed retries look up the
recorded intent and historical seats before resolving current pane labels;
a renamed label does not change the result. Changing the ordered selections
under the same command ID conflicts. A replaced coordinator or binding still
fails normal authorization.

From each new pane, use `azami member current` and `azami inbox` to verify its
seat. Assign new Tasks using the returned Member IDs, and keep existing work
in the original Run. The command does not install hooks or start agents.

If you have seats in two Runs and one ends, a write with all selectors omitted targets the remaining Run; use `--run` for continuing work.

## Replace or remove explicitly

`--add` cannot combine with `--seat`, `--vacate` or `--reseat`. Explicit
`--seat ROLE=MEMBER@LABEL` still requires a caller-chosen, previously unused
Member ID. Replacement needs an explicit removal in the same plan:

```sh
azami run seat --as-member --vacate review --seat review=new-reviewer@review-pane
azami run seat --as-member --vacate review
```

Replace the example names before executing. A seat with unfinished Tasks cannot
be vacated, and a previous Member ID cannot be reused. These operations are not
Task handover or conversation recovery. `--reseat SOURCE=DESTINATION` retains
its existing movement of a Member and session between Roles.

The former `member add` entry is removed. To retry its recorded operation,
use `run seat --as-member --add` with the same command ID, explicit Run/Member
selectors and ordered Role/label pairs. For an original Operator operation,
omit `--as-member` and retain `--run`. Stored intent and automatic IDs are
unchanged; a renamed label does not create duplicate Members on replay.
