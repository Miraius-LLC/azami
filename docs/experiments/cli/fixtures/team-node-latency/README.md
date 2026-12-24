# Team and Node latency fixture

> Historical fixture source at `0f062f052`: [`docs/experiments/server/fixtures/current-recovery-contention`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention), [`docs/experiments/cli/fixtures/team-node-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/fixtures/team-node-latency).

Use the deployed, installed CLI for the read-only forms and a throwaway test
fixture for writes. The input dump is restricted. The experiment record
gives its checksum and the public sample files contain only fixed case
labels, exit status, diagnostic code, and timing or count fields. Avoid
publishing CLI stdout, private Server logs, and raw PostgreSQL plans.

1. Start a private PostgreSQL 19 instance on a loopback port. Restore the
   same archive independently into two empty databases with
   `pg_restore --no-owner --no-privileges --exit-on-error`. Run `ANALYZE`
   in both. Use one database for seated Team commands and the other for
   Node administration. The original dump is never changed or mounted
   into the Server or Worker as a live database.
2. For Node administration, start the installed Server with a private
   deployment file, loopback HTTPS and readiness listeners, a separately
   generated CA and IP SAN leaf, and an owner-only enrollment runtime
   directory. Use the fixture-only enrollment authority and a 32-byte
   code key made from byte 42. Reassign the copied Worker registration
   origins to the fixture HTTPS origin for the inventory workload and
   analyze that table again. The Node Admin test seeds synthetic Nodes
   and attempts and deletes only those rows through the public CLI.
   Retain existing seats and history in the copied database.
3. Temporarily mount `team-fixture.rs` at the end of
   `apps/azami/tests/shared_entry_compat.rs` under
   `#[cfg(feature = "bundled-herdr")]` using
   `#[path = "../../../docs/experiments/cli/fixtures/team-node-latency/team-fixture.rs"]`
   on `mod latency_team_node_fixture;`. Build
   `cargo test --locked -p azami --test shared_entry_compat --no-run`.
   The shared test harness sets up the fixture and starts the initially
   bound Server. The measured Team phase replaces it with the installed
   Server and uses the installed Worker and CLI. The fixture's HTTP trace
   counts those requests. Remove the temporary module declaration after
   the build.
4. Start the two ignored tests separately with
   `AZAMI_TEST_POSTGRES_DISPOSABLE=1`,
   `AZAMI_TEST_SURVEY_DATABASE` pointing to the corresponding copy,
   `AZAMI_SURVEY_CLI` pointing to the installed CLI,
   `AZAMI_SURVEY_ROUNDS=20`, and
   `AZAMI_SURVEY_GO` and `AZAMI_SURVEY_OUTPUT` in a private scratch
   directory. For the Node test also point `AZAMI_SURVEY_PSQL` at the PostgreSQL client and `AZAMI_SURVEY_HOME` at the
   scratch deployment, and `AZAMI_SURVEY_EXPECT` at `approve.exp`.
   Both tests run two warm-ups before binding their Unix sockets. Each
   socket releases only its corresponding measurement and confirms
   completion. Setting rounds to zero performs only the two warm-ups.
5. At the reserved time, run `run-window.sh CLI ROOT START_HHMM END_HHMM`
   with a two-minute upper bound under the shared measurement lock.
   `ROOT` contains a private `database` file with the admin PG URL
   and the two test sockets named `team-go.sock` and `admin-timed-go.sock`.
   Pass `AZAMI_SURVEY_TEAM_ID` privately for the optional exact-ID
   read. The shell clock and the installed CLI's ordinary member
   environment apply to read-only cases.
6. Use `bun summarize.ts REVISION FILE...` on the sanitized sample TSVs
   and the local raw plan file to output public summaries. For plan
   evidence the script publishes only numerical elapsed time, row
   count, and plan counters. Files with `reference` in the basename
   remain reference results. The requester probe records the phase
   that ends at the approval prompt, then cancels the synthetic
   attempt before completing enrollment. Reset the disposable start/review counters before each independent sample, outside the measured interval. The normal limits stay active within a sample.

A private temporary HOME does not switch the real macOS launchd label.
The installed binary's completed Node installation, Node deletion, and
full-machine setup require a separate login domain for a safe measurement.
The local setup cohort is agent-scoped. The requester phase does not
wait for human approval and does not install the Worker.

## Installed follow-up

Use the same fixture with the new installed binary. Acquire the shared
runner for each timed cohort. Keep fixture restore, analysis and warm-up
outside the timed section. Record one-minute load and active compiler
and test-runner processes at entry and exit.

- Set `AZAMI_SURVEY_INCLUDE_MEMBER=1` for the live cohort. Use `unseated`
  in a new shell pane with no Team seat, and repeat without Herdr and
  provider context variables for the plain-shell control. The optional
  explicit Team ID goes in `AZAMI_SURVEY_TEAM_ID`, outside the evidence.
- Run `expect picker.exp CLI OUTPUT 20` with the live Herdr socket and
  `HERDR_PLUGIN_CONTEXT_JSON` from the actual source pane. The driver
  opens a private PTY and times the stock popup from process launch to
  its first frame, then from Tab to the first selected Team row, empty
  state, or warning. It exercises display and read paths only.
- The `admin-read` cohort attempts the read-only command with the
  current configuration. For the SQL behind inventory, revocation and
  enrolled directory, use the [Server plan harness](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention/node-directory-plan.ts)
  with the previous and new storage source directories and an
  independent restoration. The database is reachable only on loopback.
- For the 4e47e7368 data run `sh compare-follow-up.sh` from this directory.
  Its output joins the full follow-up summary to the original
  same-form/same-exit rows and to the equivalent historical SQL.

## Installed 0e1ec79da recheck

Repeat the 7 live and 41 local forms with `AZAMI_SURVEY_INCLUDE_MEMBER=1`.
Run `follow-up-reads` for Message and Task samples, setting
`AZAMI_SURVEY_MESSAGE_COMMAND` privately from a sent Message if available.
Use `team-show-diagnostic` for the known-ID and missing-name/ID controls.

The existing Team fixture also has two supplementary modes. Set
`AZAMI_SURVEY_MESSAGE_FOCUS=1` for a reply, sent list and missing
Task target. Set it to `offline` for a disconnected recipient; the
fixture verifies the `worker_offline` reason in all three measured forms.
Restore a separate disposable database for each mode. The installed
binary is selected with `AZAMI_SURVEY_CLI`. The result includes the HTTP
trace's connection and RPC counts.

To regenerate the comparison from this directory:

```sh
d=evidence/follow-up-0e1e
bun summarize.ts 0e1ec79da "$d/live.tsv" "$d/local.tsv" "$d/focus-live.tsv" \
  "$d/admin.tsv" "$d/request.tsv" "$d/team.tsv" "$d/team-show-diagnostic.tsv" \
  "$d/focus-pg.tsv" "$d/offline-pg.tsv" |
  awk -f compare-installations.awk evidence/follow-up-4e47/comparison.tsv -
```
