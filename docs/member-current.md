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
azami task list
```

Copy the `team_id` returned by the CLI, including its `run:` prefix if
present. Discovery shows active Teams and omits raw session identifiers.

Member authority is the default. `--team` narrows verified own seats. A
positional Member selects a target person and leaves the verified caller unchanged. For example,
`azami member show coordinator` reads the own-Team
coordinator's metadata. It does not send a message. Ordinary Members cannot
inspect another Member's private work or another Team's roster.

Writes need exactly one verified acting seat. With several seats, use `--team`
to select the intended Team before writing. Reads that support multiple own
contexts label each result or scoped failure; they do not claim completeness
when a context fails. Continue a paginated read with an explicit Team and its
own cursor. `team list` and `pane list` reject `--team`; their scope is the
union of authorized contexts, optionally filtered by immutable `--node` ID.

For assignee reads and writes, `task write` and `task read` can infer the one open Task
currently assigned to the actor in one unambiguous context. Coordinator-authored
Tasks assigned to colleagues do not count. A coordinator can
[wait for all open Tasks](task-wait.md) without naming them.
Use an explicit Task for `task cancel`. For `task close` inference and
`team close` selectors, see [Close and recover](seated-run-commands.md#close-and-recover).
Prefer immutable IDs when continuing work because the set of active seats can change.

The Server rechecks the selected seat and the Node’s registration at the
write boundary. Discovery trusts the Worker and OS-user boundary. Follow
the Worker or binding guidance if verification fails. See
[seated Team operations](seated-run-commands.md).
