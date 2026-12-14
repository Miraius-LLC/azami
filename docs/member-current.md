# Discover your Member seat

From a seated agent pane, run `azami member current` without Run or Member
arguments. The command verifies the selected local pane through the enrolled
Worker and returns active seats sorted by Run ID and Member ID. It does not
need an Operator token, create credentials, or change seating.

- No seats: ask the Operator or coordinator to seat this agent, then retry
  `azami member current`. A verified empty result succeeds with exit 0.
- One seat: use the printed `azami run status --run … --as-member …` command.
- Multiple seats: choose the intended Run and Member explicitly. No seat is
  selected automatically.

After selecting a seat, ordinary Members can read their inbox:

```sh
azami inbox --run '[RUN ID]' --as-member '[MEMBER ID]'
```

Replace the placeholders with the selected seat's IDs. Coordinators can
continue with `azami task --help` to choose the appropriate Task operation;
use that same Run and Member when the operation requires selectors.

Use `azami --json member current` for `result.seats`. Each seat has `run_id`,
`member_id`, `role`, and `next_commands`. Empty results have English `guidance`
and a result-level recheck command; nonempty results have null guidance and
an empty result-level command list. Terminal guidance follows `--lang`.

A failed verification returns the existing typed connection failure, never
an empty successful list. Follow its recovery guidance; do not seek or copy
Operator tokens. An older server without discovery support returns
`client_protocol_incompatible` and `azami --version` guidance.

This is a point-in-time read. Later commands still require explicit selectors
and verify their own authority. Discovery trusts the existing Worker/OS-user
boundary; selecting another real pane of the same trusted OS user is not
process isolation. Ended Runs and raw session IDs are not displayed.
