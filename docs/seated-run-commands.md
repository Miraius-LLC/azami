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
identifies the mode without echoing unverified IDs or implying authorization.
Input abandonment and Worker administration retain their existing Operator
requirements. `member add` and additive Role creation are separate steps;
these Run paths do not implement either implicitly.
