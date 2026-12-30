# Independent end-to-end checks

The non-published `azami-e2e` crate in [tests/e2e](../tests/e2e) launches
the selected Azami build as the Server, Worker, and CLI. It owns the
temporary home, configuration, Ledger, and terminals. It verifies CLI
results and reads input from the receiving conversation through the same
interfaces that users and providers use.

## Run scenarios

Run from the checkout root after [setting up the development tools](development.md#set-up-and-check-a-checkout).

```sh
cargo xtask e2e --list
cargo xtask e2e --stage quick
cargo xtask e2e --stage quick --agents codex
cargo xtask e2e team --agents claude,codex --real
cargo xtask e2e team/create --azami /path/to/azami --substitute
```

Select a command family such as `team` or one scenario such as `team/create`.
The runner builds Azami from the checkout by default. Pass `--azami PATH`
to test a specific executable as the Server, Worker, and CLI. The runner
still builds the harness and host suites from the checkout.

| Select | Options |
| --- | --- |
| Team composition | `--agents codex` uses Codex for both roles. `--agents claude,codex` uses Claude Code as coordinator and Codex for the assignees. |
| Execution mode | `--real` runs installed agents with local model stand-ins. `--substitute` runs provider substitutes. The runner checks agent CLI availability for both modes. |
| Ledger | `--ledger sqlite` or `--ledger postgres` filters the run plan. |
| Parallelism | `--jobs N` allows up to N independent attempts at once. The default is one. |
| Trial count and Team size | `--runs N` sets repetitions. `--members N` counts Members in addition to the coordinator, with a minimum of two. Use `--list` to see which scenarios support a custom size. Use these options outside a stage. |

Use `--stage quick` for one substitute run on SQLite with the selected
agent composition. Without an agent filter, quick uses a mixed Team when
available. Use `--stage confidence` for five substitute runs on SQLite.
The `release` stage adds real-agent runs on SQLite and substitute runs
on PostgreSQL 19. See the [run counts and default plan](conventions/e2e.md#how-many-times)
for the full matrix.

PostgreSQL scenarios start a disposable instance using PostgreSQL 19 tools
found via `pg_config` or in `AZAMI_E2E_POSTGRES_BIN`. Host-specific scenarios
require their host tool. The runner reports missing prerequisites and
unsupported scenarios with reasons. Use the [installed Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker)
for the native Herdr and manual Task workflow, which is separate from the
ordinary-terminal suite.

The everyday workspace check builds and lints the harness. Run scenarios
on demand and keep known failures in the results used for integration.

## Read the results

Keep the scenario output with the tested build, platform, Ledger, agent mode,
host, and run count. Record the event, the number of times the shared Team
check ran and passed, and the reason for every skip. Read the receiving
conversation to confirm delivery of the complete body.

Classify failures as product failures, harness failures, or inconclusive
runs. Follow the [foundation criteria](adr/0019-build-on-a-proven-foundation.md)
for confirmed product failures. Fix the harness or collect missing evidence
before treating other failures as product defects.

### Ledger restore rehearsal

Run the restore scene against one staged candidate. Leave `--ledger` unset
to run both backends. The SQLite scene needs the
[required SQLite CLI](operations/upgrade-v0-0-3.md#create-the-backup-artifact).
The PostgreSQL 19 installation must include `createdb`, `pg_dump`,
`pg_restore`, and `psql`.

```sh
cargo xtask e2e server/restore --azami /path/to/azami --substitute --runs 1
```

The scene takes the backup after stopping its isolated Worker and Server,
restores to a separate destination, and verifies the same Task and Result
before running the shared Team check. It also verifies that startup refuses
a separate incompatible database without changing it.
See [restoring a Ledger backup](operations/server.md#restore-a-ledger-backup)
for the rules that apply when the original deployment kept delivering.

## Write a scenario

The `worker/reconnect-admission` scene uses a managed Worker supervisor
in a separate process without installing a login service. Build
`cargo test --locked -p azami --test worker_receipts --no-run` from the
same source as the Azami binary and set `AZAMI_E2E_MANAGED_LAUNCHER` to
the test executable printed by Cargo. Run
`cargo xtask e2e worker/reconnect-admission --azami PATH --ledger sqlite --agents claude,codex --substitute`.
The relay drops two opening heartbeats and holds the next handshake reply
while another enrolled Node submits a Task and a Message. The target Worker
has no delivery subscription for those writes. The scene verifies the
original child, one input per delivery, and one start Receipt per delivery
after reconnection.

Put ordinary-terminal scenarios under `tests/e2e/src/scenarios` and keep
host-specific launchers and scenarios in the host's plugin. Follow the
[Team creation scenario](../tests/e2e/src/scenarios/team/create.rs) for the
sequence of setting up a Team, exercising an action, and checking that the
Team still works.

Wait for public window readiness, command completion, provider input, or
a receipt against an absolute deadline. Check the exact body and input count
in the receiving conversation. Provider substitutes expose the local
interfaces the Worker uses and record the input they receive.

After an action that might disrupt a Team, use the shared
`assert_team_alive` check with its coordinator and two Members. It verifies
the roster, Messages, Tasks, sender-visible outcomes, and isolation from
neighboring or closed Teams. Pass the neighboring Team and any closed
Team IDs or foreign input markers relevant to the scenario.

## Rehearse delivery across two machines

Use Linux or macOS test logins on both machines, each with the same staged
Azami build. Record its full revision
and the installed agent and host versions. Run a disposable Server and
Ledger on the first machine, with one foreground Worker on each machine.
Give each Worker and its terminal host a separate home, configuration,
registration, and session. Use the test Server's TLS trust and the
[remote Worker enrollment procedure](operations/server.md#connect-a-worker-on-another-machine).

1. From an unseated window on the first machine, run
   `azami team create NAME`. In `azami pane list`, find the uniquely
   named reviewer window on the second machine. Seat it with
   `azami member add --new-role reviewer@LABEL`. Confirm with
   `azami team show NAME` that the seats have distinct Node IDs.
2. Create a Task for the reviewer with a unique summary. Observe its
   input on the second machine. From that seat, write a Result with
   `printf '%s\n' 'Rehearsal complete' | azami task write TASK_ID --kind result`.
   Read it from the coordinator
   with `azami task read TASK_ID`, then run `azami task close TASK_ID`.
   Create a second Task, wait for its input, then run `azami task cancel
   TASK_ID`. Verify the canceled status and that its original input occurs
   once.
3. Send a Message each way with
   `printf '%s\n' 'Rehearsal message' | azami message write member MEMBER`.
   Then send five distinct numbered Messages in order without waiting
   for individual deliveries. Check the destination's conversation for
   the sequence and one occurrence of each full input.
4. Finish with the shared `assert_team_alive` check when using an E2E
   driver. Keep its result with the CLI outputs and conversation evidence.

Use small responses for one rehearsal with the installed agents. Repeat
with substitutes using the suite's confidence run count. Record latency
from command start until the receiving conversation contains the input,
as well as the count, median, and p95. Keep the first failure and its
diagnostic. Stop the isolated host sessions and Workers, then stop the
Server and remove its disposable state after retaining the evidence.
