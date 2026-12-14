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

Member-mode inbox, report and task create/close/reports/wait may omit both
selectors when exactly one active seat is verified. A partial `--run` or
`--as-member` is filled only when it matches exactly one verified seat. For
example, a coordinator in two Runs can use `azami inbox --run '[RUN ID]'`
when that Run identifies one seat. Otherwise use `member current` and supply
both selectors. No matching seat or multiple matches stop before dispatch.

Dual-authority `run status` and `task cancel` keep the Operator default.
Use `--as-member` without a value to explicitly request seat discovery, or
provide its Member ID. Missing or rejected Operator credentials never select
a Member instead. Success JSON includes `actor.mode`, `actor.run_id` and
`actor.member_id`; terminal output names the selected Member and Run. Failure
JSON includes the selected IDs and `actor.selection: "selected"`; selection does
not imply write authorization. Before selection succeeds, only the mode is shown.
A rejected operation does not claim that its requested seat was authorized.

This is a point-in-time read. Later commands verify their own authority. Discovery trusts the existing Worker/OS-user
boundary; selecting another real pane of the same trusted OS user is not
process isolation. Ended Runs and raw session IDs are not displayed.

If you have seats in two Runs and one ends, a write with all selectors omitted targets the remaining Run; use `--run` for continuing work.
