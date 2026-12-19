# Stage 2 Team names

This is a source review of the Team naming work deferred by Stage 1. It
records current behavior and design questions. No live commands, database
migrations, benchmarks, or tests were run.

## Confirmed in Azami

- The [Stage 2 command table](../../openspec/changes/rename-run-to-team/design.md#stage-2-explicitly-deferred)
  reserves `team create NAME` and requires an explicit Team, `--name`, and
  `--command-id` for `team rename`. The current coordinator and the owning
  Operator may rename. For creation, positional `NAME` and `--name` must
  agree when both are present. `--team` on create selects the existing
  source Team for a Member. It has a different meaning from the new name.
- The [retained constraints](../../openspec/changes/rename-run-to-team/design.md#stage-2-retained-design-constraints)
  specify 1–63 bytes of lowercase ASCII letters or digits in segments
  separated by single hyphens. Explicit invalid or occupied names fail.
  With no explicit name, use the valid Formation ID or the lowest free
  `-2`, `-3`, etc., with truncation to fit the suffix. An invalid seed
  requires an explicit name. Current Formation ID validation only rejects
  blank IDs, so an existing Formation ID can fail Team name validation.
  [Formation validator](../../domain/formation/src/definition.rs#L114).
- Team IDs are opaque. Current creation derives a `run:` ID from the
  Command ID, and the CLI directory emits `team_name: null`. The
  directory filters active Teams by authorized owner scope. One pane can
  bring more than one owner into scope through verified coordinator
  seats. The start handler checks the source Team and reuses recorded
  start metadata when reconstructing a retry.
  [Vocabulary](../../CONTEXT.md#L12),
  [ID generation](../../packages/protocol/src/lib.rs#L34),
  [CLI directory](../../apps/cli/src/team_directory.rs#L36),
  [directory authorization](../../packages/application/src/team_directory.rs#L38),
  [start handler](../../apps/server/src/run_commands.rs#L197).
- The ledger stores a Command ID, Team ID, and event sequence range in a
  receipt. Both backends key receipts by Command ID. The append
  transaction checks for a receipt before applying a new write. Replay
  rejects a mismatched Team ID and compares recorded intent or event
  data and actor. For example, Role addition also checks the current
  actor binding before returning its historical receipt.
  [Receipt write](../../packages/storage/src/ledger.rs#L2657),
  [SQLite schema](../../packages/storage/tests/fixtures/pre-baseline/sqlite/0003_ledger_command_results.sql#L1),
  [PostgreSQL schema](../../packages/storage/tests/fixtures/pre-baseline/postgres/0003_formation_ledger.sql#L26),
  [append transaction](../../packages/storage/src/ledger.rs#L2372),
  [replay checks](../../packages/storage/src/ledger.rs#L3054).

## Questions for design

**Namespace and grammar.** The research brief asks for uniqueness within
one Operator. The retained design says server-wide uniqueness among
active Teams. Confirm which rule supersedes the other. With an
Operator-scoped name key, two Operators can both have a Team named
`docs`. An Operator resolves it in their own scope. A verified Member
context can also narrow it to one Team. If the caller legitimately sees
two matches and has no narrower context, require an explicit Team ID and
show only authorized candidates. A server-wide key avoids that case but
can reserve names across unrelated Operators and make a conflict reveal
that a name is taken. Under either scope, end and rename release the
old name, and a conflict occurs within the same transaction as the write.
Cases worth checking include boundary bytes, an internal hyphen at the
truncation boundary, suffixes growing from one digit to two, an explicit
`docs-2` collision, and concurrent creates with the same seed. Truncation
applies to the generated candidate and the final name still has to match
the grammar.

**Events and upgrades.** A separate versioned name event appended with
creation and a rename event on later writes preserve the existing start
payload and allow prior Teams to replay with a null name. A versioned
start payload carrying the initial name would save an event at creation,
while requiring readers to handle both start payload versions. Either
way, the name events need the immutable Team ID and authenticated actor
through the ledger envelope. Historical records can stay unnamed and
ID-addressable, with no read-time allocation or ledger rewrite. Name
ownership should replay from events. If concurrent uniqueness needs a
database index, treat it as a rebuildable projection of active names.
Reserve, release, record the event, and record the Command ID
atomically on both SQLite and PostgreSQL. A migration for the projection
needs an explicit compatibility policy. Check prior readers both before
and after the first new event. An additive schema alone gives no assurance
that an older binary can replay the new event.
[Migration policy](../../packages/storage/src/compatibility.rs#L49),
[event version gate](../../packages/storage/src/ledger/event_registry.rs#L109).

**Selectors and retries.** The retained constraints call for exact
authorized name resolution and immutable IDs for subsequent operations.
The current `run:` form is disjoint from the proposed name grammar.
Check historical ID inputs before relying on that distinction for all
supported data. A fresh `--team docs` can resolve to a different Team
after reuse. An in-flight operation, reply, or matching retry keeps the
original Team ID. For example, after Team A changes from `docs` to
`manuals` and Team B takes `docs`, retrying A's rename with its ID and
original Command ID should replay A's receipt. A mismatched target or
intent should cause a conflict. Verify authorization before exposing a
receipt. If the client lost the reply and has only the old spelling,
compare recovery via an authorized Command ID lookup with explicit
guidance to recover and supply the original Team ID. The old spelling
should never silently redirect or run the write on B.

For a retried create with an omitted name, use the original effective
name and Team ID from the recorded outcome before trying to allocate a
name again. The current directory can separately show a later name.
Check whether an explicit name that equals the original generated name
counts as the same intent. Pin the create source Team ID as well. The
existing start handler authorizes that source before returning a replay,
so a retry after a source rename or authorization change needs a
deliberate rule. Cover both a lost response followed by a rename and
name reuse with a fresh Command ID.

**Herdr label.** The [Herdr source review](herdr-picker-and-labels.md#observed-behavior-and-source-evidence)
records that a manual pane label is separate from its effective title
and that the border can clip it. Azami verifies Node, pane, and agent
session independently of that label. `TEAM|MEMBER|TITLE` could be a
display convention. Team names under the proposed grammar cannot contain
a pipe, but title content could, and the same pane can represent several
Teams. A display label also needs shell quoting when passed as an
argument. Keeping it out of selection, authorization, and the ledger
transaction preserves the existing identity and leaves decisions on
manual labels, clipping, and multiple Teams in one pane to the separate
Herdr integration. The command table already defers that integration.

## Comparable tools

| Tool | Documented behavior and relevance |
| --- | --- |
| tmux | `new-session -s NAME` and `rename-session -t TARGET NAME` share a per-server session namespace. Current source validates the name and rejects duplicates. The 3.5a sanitizer rejects empty names and replaces colons and dots with underscores. Targets can use a stable `$`-prefixed session ID, an exact name, a unique prefix, or a glob. An `=` prefix enforces exact matching. The ID and name distinction applies here, while prefix and glob matching can change their meaning as Teams are added. [Manual](https://github.com/tmux/tmux/blob/master/tmux.1), [3.5a sanitizer](https://github.com/tmux/tmux/blob/3.5a/session.c#L221), [rename](https://github.com/tmux/tmux/blob/master/cmd-rename-session.c). |
| GitHub CLI | `gh repo view [HOST/]OWNER/REPO` selects by owner-qualified name, and `gh repo rename NEW --repo OWNER/REPO` changes the final component. GitHub documents a 100-character limit using ASCII letters, digits, dots, hyphens, and underscores. GitHub generally redirects old repository URLs, with exceptions, and reuse breaks the redirect. Owner qualification is a useful comparison for scoped uniqueness. Azami's retained constraints release the old name without redirects. [View](https://cli.github.com/manual/gh_repo_view), [rename](https://cli.github.com/manual/gh_repo_rename), [name rules](https://docs.github.com/en/repositories/creating-and-managing-repositories/creating-a-new-repository), [redirects](https://docs.github.com/en/repositories/creating-and-managing-repositories/renaming-a-repository). |
| Docker | `docker run --name NAME` reserves a daemon-local container name or generates one on omission. Commands can reference a container by name or ID, and `docker container rename` changes the name. Current Moby source requires at least two characters, starting with an ASCII letter or digit, and allows dots, underscores, and hyphens after the first character. It detects collisions when reserving a name. This illustrates generated names and separate IDs without requiring the same grammar or namespace. [Run](https://docs.docker.com/reference/cli/docker/container/run/), [rename](https://docs.docker.com/reference/cli/docker/container/rename/), [reservation](https://github.com/moby/moby/blob/master/daemon/names.go#L59), [grammar](https://github.com/moby/moby/blob/master/daemon/names/names.go#L4). |
