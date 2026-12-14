# Pane readiness verification

Scope: v0.0.3 tasks 4.1–4.4. The change consumes the existing picker view;
protocol, credentials and seating preconditions are unchanged. Rendering
submits no agent input and performs no seating write.

## Command cutover

The current checkout exposes `run panes`. The new refresh and read-failure
commands come from `PANE_LIST_PATH` in `apps/cli/src/pane_readiness.rs`.
Change that one path to `pane list` together with the command-layout candidate;
the parseability test follows the installed clap tree. This candidate must
land with or after that cutover, never advertise an unavailable command.
The existing public examples must follow the command-layout documentation
update at integration time.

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
stale | Current seating cannot be confirmed from this stale observation. Inspect the intended pane, then refresh the pane list. | azami run panes
unknown | Seating readiness and its reason cannot be determined from this observation. Inspect the intended pane, then refresh the pane list. | azami run panes
```

### Japanese

```text
seating | guidance | next_commands
ready |  | 
identity_pending | エージェントのセッションがまだ報告されていません。対象のエージェントが起動していなければ、そのペインで起動してください。そこで一度やり取りを終えてから、配席を更新してください。 | azami run panes
stale | 観測が古いため、今そのペインに配席できるか確認できません。対象のペインを確認してから、一覧を更新してください。 | azami run panes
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
