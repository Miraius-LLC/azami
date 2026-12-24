# Discover your Member seats

From an agent pane, run `azami member show`. The local Worker verifies that
pane and returns its active seats, sorted by Team and Member ID. No Operator
token is needed. Zero seats is a successful empty list with seating guidance;
multiple seats are shown separately, never silently selected. Verification
failure is a typed failure, not an empty successful result.

```sh
azami member show
azami --json member show
azami team show 'run:example'
azami task list --team 'run:example'
```

Copy the `team_id` returned by the CLI, including its `run:` prefix if
present. Discovery shows active Teams and omits raw session identifiers.

Member authority is the default. `--team` narrows verified own seats; `--member`
selects a target person, never the caller's authority. For example,
`azami member show coordinator --team 'run:example'` reads the own-Team
coordinator's metadata. It does not send a message. Ordinary Members cannot
inspect another Member's private work or another Team's roster.

Writes need exactly one verified acting seat. With several seats, use `--team`
to select the intended Team before writing. Reads that support multiple own
contexts label each result or scoped failure; they do not claim completeness
when a context fails. Continue a paginated read with an explicit Team and its
own cursor. `team list` and `pane list` reject `--team`; their scope is the
union of authorized contexts, optionally filtered by immutable `--node` ID.

Only `task write` and `task read` can infer a Task: it must be the one open Task
currently assigned to the actor in one unambiguous context. Coordinator-authored
Tasks assigned to colleagues do not count. A coordinator can
[wait for all open Tasks](task-wait.md) without naming them.
`task close` and `task cancel` require explicit Task IDs. `team close`
requires a Team ID.
Use explicit IDs for continuing work because the set of active seats can change.

Operator-capable operations require explicit `--operator` to use Operator
credentials. There is no fallback between Member and Operator modes. The
Operator has no own seat and must supply scoped targets. Selection is not
write permission: the server rechecks authority at the write boundary.

Discovery trusts the Worker/OS-user boundary; it is not process isolation.
If verification fails, follow the Worker/binding guidance rather than asking
for an Operator token. No discovery operation creates credentials or changes
seating. See [seated Team operations](seated-run-commands.md).
