# Single-host Formation acceptance protocol

Use this protocol for the [v0.0.2 live-session checks](../../roadmap/v0-0-2.md#v002-live-session-checks).
It defines what to collect before the live exercise is executed.

The command preflight at revision `8171cd5` verified the source build,
version output, SQLite Ledger creation, and readiness with exit 0 on
startup and after restarting with the same Ledger.

A rehearsal at revision `eb9893a` passed startup and readiness with a
disposable SQLite Ledger. Worker pairing and enrollment completed, and
the server's `ReadPickerView` RPC returned two current observations from
a paired Worker attached to an isolated Herdr workspace. The fixture
used shell panes, so agent session bindings and Member credential
issuance remain unconfirmed. Starting and seating a Run through the CLI
also remains unconfirmed.

## Fixture and recording

Use one host, one loopback server with a fresh SQLite Ledger, one paired
Worker, and one Herdr workspace. Open one idle Claude Code session and one
idle Codex session in separate panes. Use a separate Operator terminal.
Use a [Formation definition](../../formation-file.md) with a coordinator
Role and one Member Role. Keep the same server configuration and Ledger
when restarting. Use a distinct, harmless Assignment body per case and
preserve its Message and Delivery references.

Before the Run, record the Git revision, OS and architecture, azami
version and build profile, Herdr and agent runtime versions, and the
fixture definition and starting pane-to-session bindings. Use neutral
pane aliases in the published record. Keep protected credentials, raw
Member tokens, and identifying pane contents out of the evidence.

For steps with a CLI operation, keep the actual command with secrets
omitted, its exit status, and the relevant output. When an Event is
available, retain its kind, sequence, actor, and related Run, Assignment,
or Delivery identifiers. Record pane observations separately, including
the expected and observed pane and session, the native route, and
submission counts. Use the application's supported read surfaces and
correlated evidence. A CLI success alone establishes neither a Receipt
nor a pane observation.

Use one row per step or separate subcase:

| Step or subcase | Status | Command and exit | Ledger or CLI observation | Pane observation | Missing evidence or reason |
| --- | --- | --- | --- | --- | --- |
| Step name | pass, fail, or unconfirmed | Exact invocation or pending | Event references or output excerpt | Pane alias, route, and count where applicable | Missing prerequisite or evidence |

Mark a step **pass** when its required evidence meets its criterion and
**fail** when an observation contradicts it. Mark it **unconfirmed**
when its operation or required evidence is unavailable, and name the
missing prerequisite or observation. Use **not applicable** for an
evidence column outside that step's scope. Keep an unsupported Receipt
stage unconfirmed even if the observed Delivery passes its verified
checks. The Run passes acceptance when all six steps pass. Put any
observed route and stage times beside their source and units. Controlled
latency comparisons belong to the [v0.0.3 roadmap](../../roadmap/v0-0-3.md#measurements).

## Build and start the server

**Prerequisites.** Use the [source build prerequisites](../../getting-started.md#build-from-source)
and OpenSSL to generate and hash a disposable Operator token. Use an
unused `target/azami-acceptance` directory and free loopback ports 7420
and 7421.

**Commands.** From the checkout root, define this helper in each
terminal used for the fixture. It starts commands with a clean
environment and keeps azami configuration and credentials in the fixture.

```sh
fixture="$PWD/target/azami-acceptance"
fixture_exec() {
  env -i PATH="$PATH" HOME="$fixture/home" \
    XDG_CONFIG_HOME="$fixture/config" XDG_DATA_HOME="$fixture/data" "$@"
}
```

In the server terminal, build the executable and prepare the private fixture
once. The Operator token hash is 64 hexadecimal digits computed over the
token without its trailing newline.

```sh
cargo build --locked --package azami
target/debug/azami --version
(
  umask 077
  mkdir "$fixture" || exit 1
  mkdir "$fixture/home" "$fixture/config" "$fixture/data" || exit 1
  token=$(openssl rand -hex 32) || exit 1
  printf '%s\n' "$token" > "$fixture/operator-token" || exit 1
  hash=$(printf '%s' "$token" | openssl dgst -sha256 -r) || exit 1
  cat > "$fixture/server.toml" <<TOML
listen = "127.0.0.1:7420"
health_port = 7421
database_url = "sqlite://target/azami-acceptance/azami.db?mode=rwc"
client_token_sha256 = "${hash%% *}"
TOML
)
```

Start the server with the prepared configuration. Use this same command
when restarting the server with the existing Ledger.

```sh
fixture_exec target/debug/azami server --config "$fixture/server.toml"
```

**Evidence and criterion.** Capture the build result, version output,
server startup output, and observed SQLite Ledger creation. Pass when
the build exits 0, the binary prints its version, and the server stays
running with the expected Ledger. A Formation Event and pane
observation are not applicable here.

## Check readiness

**Prerequisites.** Keep the server from the previous step running.
Wait for the `Server listening` message in the server log, then use the
same checkout and configuration for the probe.

**Command.** From a second terminal at the checkout root:

```sh
fixture_exec target/debug/azami server --config "$fixture/server.toml" --check-ready
```

**Evidence and criterion.** Record the probe's output and exit status.
Pass on exit 0 while the server started in the first step is running.
If the probe returns `readiness_starting` (exit 16), wait for
`Server listening` and repeat it with the same configuration.
If it returns `readiness_check_failed` (exit 4), check the server log and
settings before probing again.

This checks Ledger reachability at the time of the probe. It produces
no Formation Event or pane observation.

## Connect the Operator and Worker

**Operator authentication.** In v0.0.2, the Operator authenticates with
a Client token. The [server setup](#build-and-start-the-server) generates
one token and puts its SHA-256 digest in `client_token_sha256`. Keep the
server running with that configuration and supply the same token from
the fixture's `operator-token` file to the CLI. Operator Run commands
such as `azami run end` read the token from `AZAMI_TOKEN` and can take the
server URL from `AZAMI_SERVER_URL`. Keep the token out of command
arguments and recorded evidence.

**Herdr fixture panes.** Install Herdr, Claude Code, Codex, and
`jq`. Make both agents ready for interactive use. Check the
[Herdr integrations](https://herdr.dev/tui/docs/integrations/) before
starting either agent. Install the Claude Code and Codex integrations if
they are missing or outdated. These commands write hooks to the agents'
user configuration, outside the disposable Herdr session.

```sh
herdr integration status
herdr integration install claude
herdr integration install codex
```

Choose an unused Herdr session name and use the same name in each
terminal that controls the fixture, including the Worker terminal.
Check existing names with `herdr session list`. From the checkout root,
define this helper in those terminals:

```sh
fixture_herdr_session=azami-acceptance
fixture_herdr() {
  env -u HERDR_SOCKET_PATH herdr --session "$fixture_herdr_session" "$@"
}
```

In a dedicated terminal, start the named server and leave it running
through the exercise:

```sh
fixture_herdr server
```

In another terminal at the checkout root, create a workspace in the
named session and split its initial shell pane. Use the two pane IDs
returned by Herdr.

```sh
workspace=$(fixture_herdr workspace create --cwd "$PWD" \
  --label "Formation acceptance" --no-focus)
claude_pane=$(printf '%s\n' "$workspace" | jq -er '.result.root_pane.pane_id')
split=$(fixture_herdr pane split --pane "$claude_pane" --direction right \
  --cwd "$PWD" --no-focus)
codex_pane=$(printf '%s\n' "$split" | jq -er '.result.pane.pane_id')
fixture_herdr pane rename "$claude_pane" acceptance-claude
fixture_herdr pane rename "$codex_pane" acceptance-codex
fixture_herdr agent start acceptance-claude --kind claude --pane "$claude_pane"
fixture_herdr agent start acceptance-codex --kind codex --pane "$codex_pane"
```

**Worker enrollment.** In the Operator terminal, run the Worker pairing
command with the Operator token on standard input. Leave standard
output attached to the terminal. The first output line contains the
Node ID. Use the one-use Worker credential on the second line as input
to the join command. Omit it from the record.

```sh
fixture_exec target/debug/azami worker pairing http://127.0.0.1:7420 \
  < "$fixture/operator-token"
```

In the Worker terminal, run the join command and provide the one-use
pairing credential on standard input, followed by Enter.

```sh
fixture_exec target/debug/azami worker join http://127.0.0.1:7420
```

After join succeeds, resolve the named session's socket in the Worker
terminal itself. The command starts the Worker only when the named
server reports a socket and that socket exists. If it fails, check that
the Herdr server is still running and that the Worker terminal uses the
same session name.

```sh
fixture_herdr_socket=$(fixture_herdr status server --json |
  jq -er --arg session "$fixture_herdr_session" \
    'select(.running and .session == $session) | .socket') &&
  test -S "$fixture_herdr_socket" &&
  fixture_exec env HERDR_SOCKET_PATH="$fixture_herdr_socket" target/debug/azami worker
```

**Connection evidence.** In the server terminal, find the new JSON log
line with `fields.event` equal to `worker_connected`. Match
`fields.node_id` against the Node ID from the first line of the pairing
command. Record that Node ID and `fields.connection_generation` from the
same log line. Use the line emitted after starting this Worker. If no
matching line appears, keep the connection evidence **unconfirmed**.

**Server observations.** In the Operator terminal, define
`fixture_operator` and read the Picker View before starting a Run.

```sh
fixture_operator() {
  fixture_exec sh -c '
    export AZAMI_SERVER_URL=http://127.0.0.1:7420
    AZAMI_TOKEN=$(cat "$1") || exit 1
    export AZAMI_TOKEN
    shift
    exec target/debug/azami "$@"
  ' sh "$fixture/operator-token" "$@"
}

fixture_operator --json run panes
```

In `result.panes`, find the rows for the two fixture pane IDs and labels.
Both must show the enrolled Node ID, `freshness` equal to `current`,
and a non-empty `binding_revision`. Compare the rows with the local
Herdr listing below. Record the two binding revisions and their pane IDs.

In the Herdr control terminal, define this helper and inspect the local
agents. The listing shows whether each session ID is available.

```sh
fixture_agent_identity() {
  fixture_herdr agent list | jq -r --arg name "$1" '
    .result.agents[]
    | select(.name == $name)
    | [.name, .pane_id, .agent_status,
       (if (.agent_session.value // "") == "" then "unreported" else "reported" end)]
    | @tsv'
}
fixture_agent_identity acceptance-claude
fixture_agent_identity acceptance-codex
```

A new Codex pane can be ready for input before Codex reports its session
ID to Herdr. If the Picker View shows the pane as current with no
binding revision, or Herdr reports the session as unreported, complete
one harmless turn in that pane:

```sh
fixture_herdr agent prompt acceptance-codex \
  'Reply exactly READY without using tools.' --wait --timeout 45000
```

Run the local listing and `fixture_operator --json run panes`
again after that turn. Confirm that each agent is in its intended pane,
its session identity is reported, and the server shows a binding revision. An agent
that has finished a turn can appear as `idle` or `done`. Resolve any
blocking interaction in the pane before proceeding. If an identity is
still unreported, mark that binding **unconfirmed**. Keep pane contents,
session IDs, and credentials out of the acceptance record.

**Evidence and criterion.** Keep enrollment and connection results with
credentials omitted, the server's Node and connection generation, and
the two current binding revisions linked to the observed local panes.
Pass when the authenticated Operator can read the expected scope and both
live bindings match the paired Worker's current observations on the
server. No Formation Event is required before the Run starts. A
fixture-only projection or a Worker heartbeat without bindings leaves
the live observation check unconfirmed. If you cannot read the server
view with `run panes`, record the server observation as
unconfirmed even when the local listing shows both session identities.

## Start and seat the Run

**Prerequisites.** The connection step must pass. Use
[`extend-run-lifecycle` 1.2 and 1.2.1](../../../openspec/changes/extend-run-lifecycle/tasks.md#1-shared-application-and-seating)
for atomic seating and binding checks and the Run and seating command
portions of
[`expose-formation-cli` 1.3 and 2.1](../../../openspec/changes/expose-formation-cli/tasks.md#1-wire-formation-operations).

**Commands.** Use `fixture_operator` from the previous step in the
fixture's Operator terminal. Set `formation_file` to the fixture Formation TOML and `coordinator_seat`
and `member_seat` to the two selections in `ROLE=MEMBER@LABEL` form.
Use each pane's unique label.

```sh
fixture_operator --json run start --formation "$formation_file" \
  --seat "$coordinator_seat" --seat "$member_seat" --command-id acceptance-start
```

To exercise identity recovery in a separate Run, split the fixture
workspace again and start a fresh Codex agent. Use the same Herdr
control terminal, where `fixture_herdr` and `codex_pane` are set.

```sh
split=$(fixture_herdr pane split --pane "$codex_pane" --direction down \
  --cwd "$PWD" --no-focus)
recovery_pane=$(printf '%s\n' "$split" | jq -er '.result.pane.pane_id')
fixture_herdr pane rename "$recovery_pane" acceptance-codex-recovery
fixture_herdr agent start acceptance-codex-recovery --kind codex --pane "$recovery_pane"
```

In the Herdr control terminal, run
`fixture_agent_identity acceptance-codex-recovery` and check that the
new pane is `unreported`. In the Operator terminal, select its label in
`member_seat`. Use a dedicated command ID for this recovery case.

```sh
fixture_operator --json run start --formation "$formation_file" \
  --seat "$coordinator_seat" --seat "$member_seat" --command-id acceptance-start-recovery
```

Record the `seat_identity_pending` rejection and `interact_with_agent`
recovery action. This rejection confirms that the server sees the pane
while the session identity is pending. If the CLI returns
`invalid_arguments`, check the exact label and the Worker connection.
Give the Worker time to report the new pane and repeat the same command
before prompting it. If the pending rejection cannot be observed,
record the recovery subcase as unconfirmed.

In the Herdr control terminal, give the recovery agent its first turn
and check its local identity:

```sh
fixture_herdr agent prompt acceptance-codex-recovery \
  'Reply exactly READY without using tools.' --wait --timeout 45000
fixture_agent_identity acceptance-codex-recovery
```

Once the local identity is `reported`, repeat the recovery command with
the same selections and command ID in the Operator terminal. If the
CLI still returns `seat_identity_pending`, wait for the next Worker
observation and repeat the same command without sending another prompt.
A successful seating confirms the server can resolve the verified
binding. Set `run_id` to the ID from the successful output and check the
Run.

```sh
fixture_operator status --run "$run_id"
```

For a separate seating edit, use `azami run seat` with the existing Run
ID and a new command ID. Exercise the same recovery with a fresh Codex
pane when it is the target of a seating addition.

**Evidence and criterion.** Keep the CLI result, Run ID, tagged
`run_started_with_communication` and `member_seated_with_actor` Events,
and the recorded Member-to-Role and pane-to-session bindings. For a
separate seating edit, also retain its `seating_plan_applied` Event. Pass when
the Operator is attributed correctly, seating is applied as a unit, and
the intended sessions occupy the two Roles. Verify that the server
issues the short-lived Member token only after local Worker binding
verification, using the resulting Member identity or credential
acceptance as evidence. Keep token values out of the record.

## Assign, observe delivery, and report

**Prerequisites.** Use the write, Member identity, and status or inbox
portions of
[`expose-formation-cli` 1.1.2, 1.2.2, 1.4.2, and 2.1](../../../openspec/changes/expose-formation-cli/tasks.md#1-wire-formation-operations).
Use [`establish-formation-run-lifecycle` 3.1, 3.3, and 3.4](../../../openspec/changes/establish-formation-run-lifecycle/tasks.md#3-assignment-delivery-reporting-and-closure)
for dispatch, reporting, and coordinator closure. The live server must
dispatch Assignments to the Worker and the
[`add-message-delivery` 2.1 and 2.3](../../../openspec/changes/add-message-delivery/tasks.md#2-worker-handoff-and-reconciliation)
native handoff and Receipt paths must be reachable. Task 2.4 is needed
to verify turn start from matching agent-side hook evidence.

**Commands. Planned.** As the coordinator, assign a distinguishable task
and read its recorded outcome. As the receiving Member, report a result.
After settling the Assignment, swap the Roles with the Operator CLI
and repeat with the other runtime as target. Use result-only Assignments
so coordinator closure does not depend on code Integration.

**Evidence and criterion.** For both routes, capture the Assignment and
report CLI results, the `assignment_issued` and `assignment_reported`
Events, their actors and references, the Delivery ID, and what appeared
in each pane. Pass when the intended session receives the fixture once
via its verified native route, other panes receive no input, and the
report refers to the same Assignment and Member. Record `sent` from
server dispatch acceptance, `received` from independently verified
Worker handoff, and `turn_started` from matching agent-side evidence.
Record any unsupported Receipt stage as unconfirmed. Do not infer it
from another stage.

## Verify recovery and end the Run

**Prerequisites.** Use the working dispatch, native handoff, Receipt
reconciliation and visible deferral paths in
[`add-message-delivery` 2.1–2.3](../../../openspec/changes/add-message-delivery/tasks.md#2-worker-handoff-and-reconciliation).
Use the reconnect path in
[`connect-workers-to-server` 2.1](../../../openspec/changes/connect-workers-to-server/tasks.md#2-connect-and-project)
and the Run end and Delivery fencing work in
[`extend-run-lifecycle` 2.3 and 2.3.2](../../../openspec/changes/extend-run-lifecycle/tasks.md#2-candidate-and-run-completion).
The CLI must expose status, inbox, and the end operation under
[`expose-formation-cli` 1.4.2 and 2.1](../../../openspec/changes/expose-formation-cli/tasks.md).

**Commands.** Stop the server after a handoff and before the final Receipt
is stored. Reuse the fixture, configuration, and Ledger with the
[server start command](#build-and-start-the-server), then run the
[readiness probe](#check-readiness). **Planned.** Use the delivered CLI to inspect
the original work, exercise a target with no eligible route, settle
Assignments, and end the Run as the Operator or current coordinator.

**Evidence and criterion.** Record restart timing relative to handoff and
Receipt persistence, the original and recovered identifiers, Events and
Receipt sources, and pane submission counts before and after reconnect.
Use separate Deliveries for the following cases:

| Case | Required observation |
| --- | --- |
| Definitive non-submission before restart | The original Delivery can proceed with one submission. |
| Confirmed handoff before restart | The original evidence is reconciled with zero additional submissions. |
| Possible input with inconclusive evidence | The original outcome remains visibly unconfirmed with zero additional submissions. |
| No eligible native route | The coordinator can read the deferral reason and durable notice, with zero terminal input. |

Pass when the tested restart preserves the Run, Assignment, and Delivery
identities, all four outcomes meet their criteria, and the authorized end
operation records `run_ended` with the correct actor after work settles.
If the restart window cannot be observed, record the recovery subcase as
unconfirmed. A successful readiness probe or the
[SQLite replay fixture](run-lifecycle-replay.md) does not establish live
Delivery or reconciliation evidence.

## Stop the fixture session

Once all checks are complete, stop the named Herdr session from the
fixture control terminal.

```sh
fixture_herdr session stop "$fixture_herdr_session"
```
