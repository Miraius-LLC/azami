# Pane readiness verification

Scope: v0.0.3 tasks 4.1–4.4. The change consumes the existing picker view;
protocol, credentials and seating preconditions are unchanged. Rendering
submits no agent input and performs no seating write.

## Command cutover

The current checkout exposes `run panes`. The new refresh and read-failure
commands come from `PANE_LIST_PATH` in `apps/cli/src/pane_readiness.rs`.
The current `run panes` command remains available; readiness can ship before
the noun-command cutover. When that cutover lands, update these together:

- `apps/cli/src/pane_readiness.rs`: change `PANE_LIST_PATH` to `pane list`
  and change the parseability test's `Command::Run` assertion to the new
  command variant, retaining both JSON modes.
- `apps/cli/src/lib.rs`: install the new clap command tree and dispatch.
- `apps/cli/src/formation.rs`: migrate the `run panes --json` recovery
  literal as well as the pane-list dispatch. The readiness refresh and
  read-failure commands already use `pane_list_command`; retain their
  parseability, mixed-row, JSON compatibility, and request-failure tests.
- `docs/getting-started.md` and the terminal examples below: update all
  pane-list invocations. Search public examples and CLI tests for
  `run panes` and the old command variants as part of the command-layout
  change; keep documentation and generated help consistent.

Do not change the command strings before the executable supports the new
path. Check both normal and JSON invocations and the generated `--help`.

## Terminal examples

These excerpts show the three added columns for the tested mixed-row fixture;
existing Node, pane, label, freshness and revision columns precede them.
Ready rows have empty guidance and next-command cells. JSON always uses the
English text even with Japanese display settings.

### English

```text
seating | guidance | next_commands
ready |  | 
identity_pending | The agent session has not been reported yet. Start the intended agent in that pane if needed. Complete one turn there, then refresh seating. | azami run panes
stale | Current seating cannot be confirmed from this stale observation. Check the Worker connection and inspect the intended pane, then refresh the pane list. | azami run panes
unknown | Seating readiness and its reason cannot be determined from this observation. Inspect the intended pane, then refresh the pane list. | azami run panes
```

### Japanese

```text
seating | guidance | next_commands
ready |  | 
identity_pending | エージェントのセッションがまだ報告されていません。対象のエージェントが起動していなければ、そのペインで起動してください。そこで一度やり取りを終えてから、配席を更新してください。 | azami run panes
stale | 観測が古いため、今そのペインに配席できるか確認できません。Worker の接続と対象のペインを確認してから、一覧を更新してください。 | azami run panes
unknown | この観測では、配席できるかどうかとその理由を判断できません。対象のペインを確認してから、一覧を更新してください。 | azami run panes
```

## Verification

- CLI package tests: exit 0, 68 tests pass. Coverage includes all four states,
  unknown enum/action values, missing/empty revisions, inconsistent evidence,
  stale pending evidence, mixed rows, empty views, missing pane bodies,
  pending-to-ready evidence, English/Japanese rendering, unchanged existing
  JSON fields and escaping, shared pending guidance and parseable commands.
- The initial added classification test used incorrect generated-field access
  and enum spelling; these fixture compile errors were corrected before the
  successful CLI package run. Existing CLI tests also passed before the new
  fixtures were added.
- `mise run check`: exit 0, including Clippy, nextest (583 passed, 31 skipped) and documentation tests.
  PostgreSQL integration was skipped because no disposable service was supplied.
- OpenSpec strict validation: exit 0. `git diff --check`: exit 0.
- Live Codex/Claude sessions, deployed services and user settings were not used.
  No PostgreSQL execution is required by this presentation-only change.

## Integration with the development candidate

The reviewed implementation was preserved in `f2188b0`, then merged with
`c2b2154` from the existing git-isolation worktree. The merge initially
stopped on additions at the end of both locale catalogs. Resolution retained
both the readiness and Worker-pairing messages. The candidate includes the
Git-isolation regression tests and the bounded pairing-fixture request read.
Stale guidance now explicitly asks for a Worker connection check in English
and Japanese. The cutover checklist above replaces the inaccurate claim that
changing one constant is sufficient.

- Merged `mise run check`: exit 0; 622 tests passed, 32 skipped, and doc
  tests passed. This includes the pane presentation, pairing, build-identity,
  and inherited-Git-environment regressions. No ignored tests were added.
- PostgreSQL/default-ignored tests, live agent sessions, and deployed
  services were not exercised. No service or user configuration was changed.
- No new worktree was created and no push was performed.
