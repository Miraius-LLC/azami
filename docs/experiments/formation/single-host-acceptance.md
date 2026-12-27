# Formation acceptance protocol

Use this protocol for the [v0.0.2 live-session checks](../../roadmap/v0-0-2.md#v002-live-session-checks).
Start at [Fixture and recording](#fixture-and-recording) for the
single-host procedure or at [Second-machine Worker acceptance](#second-machine-worker-acceptance)
for the SQLite and PostgreSQL 19 procedures.

## Acceptance status

See the release record for
[single-host results](../../release/v0-0-2.md#single-host-acceptance-results)
and [second-machine status](../../release/v0-0-2.md#second-machine-acceptance-status).
The [direct TLS experiment record](../worker/direct-tls-worker-acceptance.md)
contains the SQLite and PostgreSQL 19 evidence.

## Fixture and recording

Use one host, one loopback server with a fresh SQLite Ledger, one paired
Worker, and one Herdr workspace. Open one idle Claude Code session and one
idle Codex session in separate panes. Use a separate Operator terminal.
Use a [Formation definition](../../formation-file.md) with a coordinator
Role and one Member Role. Keep the same server configuration and Ledger
when restarting. Use a distinct, harmless Assignment body per case and
preserve its Message and Delivery references.

Before the Run, record the Git revision, OS and architecture, Azami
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
checks. The single-host Run passes when all six steps pass. Put any
observed route and stage times beside their source and units. Controlled
latency comparisons belong to the [v0.0.3 roadmap](../../roadmap/v0-0-3.md#measurements).

## Build and start the server

**Prerequisites.** Use the [source build prerequisites](../../getting-started.md#build-from-source)
and OpenSSL to generate and hash a disposable Operator token. Use an
unused `target/azami-acceptance` directory and free loopback ports 7420
and 7421.

**Isolation draft.** Run this procedure after the hook's fail-open
fix is present in the revision under test and the live exercise is
authorized to resume. Start with a new fixture and private directories
owned by the current OS user. A previous fixture may contain settings
or credentials from an earlier exercise.

From the checkout root, define this helper in each control terminal.
The path starts with the executable built from the revision under test.
The server, Worker, Herdr, and its panes share the private runtime
directory. Use a short absolute path for Unix socket compatibility.

```sh
fixture="$PWD/target/azami-acceptance"
fixture_path="$PWD/target/debug:$PATH"
fixture_exec() {
  runtime=$(cat "$fixture/runtime-dir") || return 1
  env -i PATH="$fixture_path" HOME="$fixture/home" \
    SHELL=/bin/sh CLAUDE_CONFIG_DIR="$fixture/claude" \
    CODEX_HOME="$fixture/codex" XDG_CONFIG_HOME="$fixture/config" \
    XDG_DATA_HOME="$fixture/data" XDG_RUNTIME_DIR="$runtime" "$@"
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
  mkdir "$fixture/home" "$fixture/config" "$fixture/data" \
    "$fixture/claude" "$fixture/codex" || exit 1
  runtime=$(mktemp -d /tmp/azami-acceptance.XXXXXXXX) || exit 1
  printf '%s\n' "$runtime" > "$fixture/runtime-dir" || exit 1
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

After the private fixture and runtime directory have been created,
for the [optional timing procedure](single-host-acceptance-timings.md),
resolve Python 3 before entering the fixture. If `command -v python3`
points to a mise shim, use `mise which python3` in the normal shell to
resolve the installed executable. Run the following in each shell that
runs timed commands. For an unshimmed Python, use
`fixture_python=$(command -v python3)` on the first line.

```sh
fixture_python=$(mise which python3) &&
  test -x "$fixture_python" &&
  fixture_path="$PWD/target/debug:${fixture_python%/*}:$PATH" &&
  fixture_exec python3 --version
```

Start the server with the prepared configuration. Keep it running in
this terminal. To restart the fixture, stop that process with Ctrl+C
and run the same command from the checkout root. Reuse the existing
configuration and SQLite Ledger.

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

**Command.** From a second terminal at the checkout root, define
`fixture` and `fixture_exec` as in the server step, then run:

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
`jq` before the exercise. Prepare provider authentication inside the
fixture using the approved local authentication procedure. Keep provider
settings, hook trust state, and credentials in the fixture. If the
isolated providers cannot authenticate, stop the exercise and record
the missing prerequisite.

Use the same clean environment for every Herdr command, including
integration setup and the named Herdr server. First inspect the
locations reported by integration status. Continue only when the
Claude Code and Codex targets are inside the fixture directories.
Install the integrations through the fixture environment, followed by
the Azami receipt hooks from the tested binary.

```sh
fixture_exec herdr integration status
# Continue only after checking both integration targets.
fixture_exec herdr integration install claude
fixture_exec herdr integration install codex
fixture_exec target/debug/azami install hooks
```

Before any pane launch, confirm each fixture configuration contains
one `azami hook-receipt` entry under `UserPromptSubmit`. The settings
paths are `$fixture/claude/settings.json` and
`$fixture/codex/hooks.json`. Verify the settings paths are regular
files inside their fixture directories and the directories have no
links to shared provider settings. Check that the hook resolves the
candidate binary. Record configuration paths, the change time, and
hook command names. Omit credentials and prompt contents.

Use an unused Herdr session name inside the fixture configuration.
The fixture Herdr server supplies the base environment for its panes.

```sh
fixture_herdr_session=azami-acceptance
fixture_herdr() {
  fixture_exec herdr --session "$fixture_herdr_session" "$@"
}
fixture_exec herdr session list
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
```

Before starting the providers, check each shell pane's effective
`HOME`, `CLAUDE_CONFIG_DIR`, `CODEX_HOME`, `XDG_RUNTIME_DIR`, and
`command -v azami` against the fixture. Check the Worker uses the same
runtime directory and Codex configuration. Use the canonical
provider executables with a fixture-local profile. Approve the new
receipt hook through Codex review inside the fixture and record the
selected scope.

```sh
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
same session name. Keep other Workers that use the same per-user
receipt socket stopped during this exercise.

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
still unreported, mark that binding **unconfirmed**. If Herdr returns
`agent_prompt_stalled`, check the pane and the two listings before
sending more input. Keep pane contents,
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
[Run lifecycle tasks 6.2 and 6.2.1](../../../openspec/changes/archive/2026-12-24-establish-formation-run-lifecycle/tasks.md#6-shared-application-and-seating)
for atomic seating and binding checks and the Run and seating command
portions of
[`expose-formation-cli` 1.3 and 2.1](../../../openspec/changes/archive/2026-12-24-expose-formation-cli/tasks.md#1-wire-formation-operations).

**Commands.** Use `fixture_operator` from the previous step in the
fixture's Operator terminal. The following example uses the unique pane
labels from the connection step. Check both labels and binding revisions
in `run panes` before starting the Run.

```sh
formation_file="$fixture/formation.toml"
cat > "$formation_file" <<'TOML'
version = 1
id = "acceptance"
coordinator = "lead"

[[roles]]
id = "lead"

[[roles]]
id = "review"
TOML

coordinator_seat=lead=coordinator@acceptance-claude
member_seat=review=assignee@acceptance-codex
fixture_operator --json run start --formation "$formation_file" \
  --seat "$coordinator_seat" --seat "$member_seat" --command-id acceptance-start
```

Set `run_id` to `.result.run_id` from the successful start. Keep this
ID for the Assignment and Role swap in the next step.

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
new pane is `unreported`. From the Operator terminal, wait until
`fixture_operator --json run panes` shows the pane as `current` with a
`null` binding revision. Select its label in `recovery_seat`, using the
same Role and Member IDs as in `member_seat`. Use a dedicated command ID
for this recovery case.

```sh
fixture_operator --json run start --formation "$formation_file" \
  --seat "$coordinator_seat" --seat "$recovery_seat" --command-id acceptance-start-recovery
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

Once the local identity is `reported`, check `run panes` again. When
the current pane has a binding revision, repeat the recovery command
from the Operator terminal with the same selections and command ID. If
the CLI still returns `seat_identity_pending`, wait for the next Worker
observation and repeat the same command without sending another prompt.
A successful seating confirms the server can resolve the verified
binding. Set `recovery_run_id` to the ID from the successful output
and check that Run.

```sh
fixture_operator status --run "$recovery_run_id"
```

For a separate seating edit, replace the assignee of an occupied Role
with no open Assignments. Set `member_role` to that Role ID and
`replacement_seat` to the new `ROLE=MEMBER@LABEL` selection for the
same Role, using a different eligible pane. Vacate the old seat and add
the replacement in the same plan:

```sh
fixture_operator --json run seat --run "$recovery_run_id" \
  --vacate "$member_role" --seat "$replacement_seat" \
  --command-id acceptance-replace-seat
fixture_operator --json status --run "$recovery_run_id"
```

If the replacement is a fresh Codex pane, exercise the same pending
recovery. Retry the same seating command after the identity is reported.

To swap two occupied Roles, use both `--reseat SOURCE=DESTINATION`
arguments in one plan. For example, with `lead` as the coordinator Role
and `review` as the other Role, use the command below after closing all
Assignments in the original Run. Substitute the actual Role IDs from
the Formation definition. Each Member keeps their current pane and
session, and the Member moved into the coordinator Role coordinates
the next Assignment.

```sh
fixture_operator --json run seat --run "$run_id" \
  --reseat lead=review --reseat review=lead --command-id acceptance-swap-roles
```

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

**Implementation status.** The Worker connects Delivery handling to the
Codex queue for a verified thread and the Claude Code session socket when
the local provider and peer establish socket ownership. With no eligible
native route, expect a recorded deferral and no input. A completed native
write alone leaves the outcome unconfirmed. Use correlated evidence to
verify each Receipt, and record the result under
[Acceptance status](#acceptance-status).

**Prerequisites.** Use the write, Member identity, and status or inbox
portions of
[`expose-formation-cli` 1.1.2, 1.2.2, 1.4.2, and 2.1](../../../openspec/changes/archive/2026-12-24-expose-formation-cli/tasks.md#1-wire-formation-operations).
Use [`establish-formation-run-lifecycle` 3.1, 3.3, and 3.4](../../../openspec/changes/archive/2026-12-24-establish-formation-run-lifecycle/tasks.md#3-assignment-delivery-reporting-and-closure)
for dispatch, reporting, and coordinator closure. The live server must
dispatch Assignments to the Worker and the
[`add-message-delivery` 2.1 and 2.3](../../../openspec/changes/archive/2026-12-27-add-message-delivery/tasks.md#2-worker-handoff-and-reconciliation)
native handoff and Receipt paths must be reachable. Task 2.4 is needed
to verify turn start from matching agent-side hook evidence.

**Commands.** Use the seated coordinator and assignee Member IDs as
`coordinator_member` and `assignee_member`. Set `coordinator_pane`
and `assignee_pane` to the corresponding pane IDs returned by Herdr,
using the binding currently seated in each Role. Run Member commands
from the fixture's Herdr control terminal. Set `run_id` there to the
original Run ID recorded in the Operator terminal, and define
`fixture_exec` there. Resolve the socket for the current terminal:

```sh
fixture_herdr_socket=$(fixture_herdr status server --json |
  jq -er --arg session "$fixture_herdr_session" \
    'select(.running and .session == $session) | .socket')
test -S "$fixture_herdr_socket"
```

Continue only if the socket check succeeds.

```sh
fixture_member() {
  fixture_pane=$1
  shift
  fixture_exec env AZAMI_SERVER_URL=http://127.0.0.1:7420 \
    HERDR_PANE_ID="$fixture_pane" HERDR_SOCKET_PATH="$fixture_herdr_socket" \
    target/debug/azami "$@"
}
fixture_member "$coordinator_pane" --json assign --run "$run_id" \
  --as-member "$coordinator_member" --member "$assignee_member" \
  --summary 'Reply with the fixture result ACCEPTANCE-ONE.' \
  --acceptance 'The assignee reports ACCEPTANCE-ONE.' \
  --command-id acceptance-assign-one
```

Record the Assignment ID from `.result.assignment_id` and set
`assignment_id` to that value.

Inspect Run-level Delivery counts and the latest notices from the
Operator terminal after issuing the Assignment. The latest notices
include the Delivery and Assignment IDs. A deferred notice includes
its reason code. Correlate the notice with the Assignment ID, since
these fields describe the latest notices in the Run.

```sh
fixture_operator --json status --run "$run_id" |
  jq '.result | {pending_deliveries, latest_pending_delivery,
                 deferred_deliveries, latest_delivery_deferral}'
```

Read the assignee's notice, then submit
the actual observed result on standard input. The example report body
below assumes that the assignee observed the expected result.

```sh
fixture_member "$assignee_pane" --json inbox --run "$run_id" \
  --as-member "$assignee_member"
printf '%s\n' 'ACCEPTANCE-ONE' |
  fixture_member "$assignee_pane" --json report --run "$run_id" \
    --as-member "$assignee_member" --assignment "$assignment_id" \
    --kind result --command-id acceptance-report-one
fixture_member "$coordinator_pane" --json inbox --run "$run_id" \
  --as-member "$coordinator_member"
```

Use the coordinator inbox JSON to inspect notices for a particular
Assignment. When the coordinator accepts the result, close the
Assignment from the coordinator's pane context:

```sh
fixture_member "$coordinator_pane" --json assign close "$assignment_id" \
  --run "$run_id" --as-member "$coordinator_member" \
  --command-id acceptance-close-one
```

Use the [Role swap](#start-and-seat-the-run) from the Operator terminal
after the first Assignment is closed. In the Herdr control terminal,
swap the values of `coordinator_member` and `assignee_member`, and
swap the values of `coordinator_pane` and `assignee_pane` to match the
new seating. Repeat assign, report, and close with new command IDs and
a distinct payload such as `ACCEPTANCE-TWO`.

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
[`add-message-delivery` 2.1–2.3](../../../openspec/changes/archive/2026-12-27-add-message-delivery/tasks.md#2-worker-handoff-and-reconciliation).
Use the reconnect path in
[`connect-workers-to-server` 2.1](../../../openspec/changes/archive/2026-12-25-connect-workers-to-server/tasks.md#2-connect-and-project)
and the Run end and Delivery fencing work in
[Run lifecycle tasks 7.3 and 7.3.2](../../../openspec/changes/archive/2026-12-24-establish-formation-run-lifecycle/tasks.md#7-candidate-and-run-completion).
The CLI must expose status, inbox, and the end operation under
[`expose-formation-cli` 1.4.2 and 2.1](../../../openspec/changes/archive/2026-12-24-expose-formation-cli/tasks.md).

**Commands.** Stop the server after a handoff and before the final Receipt
is stored. Reuse the fixture, configuration, and Ledger with the
[server start command](#build-and-start-the-server), then run the
[readiness probe](#check-readiness). Inspect the original work, exercise
a target with no eligible route, and settle the Assignments. Then run
`azami run end --run "$run_id"` with the Operator's credentials. The
server also authorizes the current coordinator to end a Run they
control. The v0.0.2 CLI exposes Run end for the Operator.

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

Stop the fixture Worker and server. Verify that the provider processes
and any background processes they launched in the fixture have exited.
Record the sanitized results, then remove the private fixture and the
private runtime directory recorded in `$fixture/runtime-dir`. These
disposable directories can contain credentials and the Ledger.

## Live exercise at `2939f8b`

**Overall result: fail.** The Claude Code session answered its Assignment
without a matching `turn_started` Receipt in the Ledger. After a restart,
a separate Delivery that had only been reserved did not reach Codex.

The exercise used Linux x86_64, a debug build reporting azami 0.0.1,
Herdr 0.9.5, Claude Code 2.1.341, and Codex 0.175.0. A loopback server,
a fresh SQLite Ledger, one Worker, and an isolated Herdr session with
one pane per provider were used. Sequence numbers and IDs below are
from the disposable Ledger for `run:acceptance-start`.

| Step | Result | Command and exit | Observation |
| --- | --- | --- | --- |
| 1. Build and start | Pass | `cargo build --locked --package azami` and `azami --version` exited 0. Started `azami server --config "$fixture/server.toml"`. | The build took 71 s. The server listened on loopback and created the SQLite Ledger. |
| 2. Readiness | Pass | `azami server --config "$fixture/server.toml" --check-ready` exited 0. | Readiness was confirmed before dispatch and after the successful restarts. |
| 3. Connect and observe | Pass | `azami worker pairing`, `azami worker join`, and `azami --json run panes` exited 0. | The enrolled Node matched `worker_connected` with a connection generation. Both panes were current with binding revisions. Herdr reported the canonical identities through `herdr:claude` and `herdr:codex`. |
| 4. Start and seat | Pass for the exercised path | `azami --json run start` first exited 5 with `seat_identity_pending`. Its retry with the same command ID after the first Codex turn exited 0. The two-role `run seat --reseat` swap exited 0. | Events 1–3 recorded the Operator start and both seats. Event 12 applied the swap. Commands in the two pane contexts authenticated as their seated Members. The separate replacement-seat example was unconfirmed. |
| 5. Codex queue | Pass for the observed route | `assign`, `inbox`, `report`, and `assign close` exited 0. | `delivery:acceptance-assign-one` was reserved at 6 and admitted at 8. Only the Codex pane showed the fixture prompt, once, and returned the matching result. Event 9 recorded exactly one `turn_started` from `agent_hook` 396 ms after reservation. The assignee reported at 10 and the coordinator closed at 11. |
| 5. Claude Code socket | Fail | `assign`, `inbox`, and `report` exited 0. The first `assign close` exited 5 with `delivery_input_unresolved`. | `delivery:acceptance-assign-two` was reserved at 17 and admitted at 19. The pane held the peer message for approval. After restart, one approval released the original message. The transcript showed one fixture prompt and one matching answer. Event 20 recorded the assignee report. No matching hook Receipt was stored. |
| 6. Confirmed handoff | Pass | `status` exited 0 after reconnect. | The Codex Delivery retained event 9 and its IDs. The pane still showed one submission. |
| 6. Inconclusive Receipt | Pass for fencing | `run abandon-input` exited 5 with `delivery_input_lease_active` before the deadline, then exited 0 afterward. `assign close` then exited 0. | The Claude Delivery kept its IDs across restart, with one admission and zero additional submissions. Operator abandonment at 21 resolved the unknown outcome. |
| 6. No native route | Pass | Started the fixture Worker with `PATH=/usr/bin:/bin`, then ran `assign`, `status`, and coordinator `inbox`, all exit 0. | `delivery:acceptance-assign-no-route` was deferred at 29 with `no_eligible_native_route` and zero pane input. |
| 6. Definitive non-submission | Fail | Paused the fixture Worker before `assign`, stopped the server after event 34, then resumed the Worker. The first restart timed out during Ledger startup. A retry with the same configuration reached readiness, exit 0. | `delivery:acceptance-assign-recover` had a reservation but no Bind, input admission, or pane input before restart. After reconnect it retained its IDs and remained `handoff_outcome_unknown`. There were zero submissions where the criterion requires one. |
| 6. End | Pass | The Operator ran `run end --run "$run_id" --command-id acceptance-end`, exit 0. | Event 37 recorded `run_ended` after the four Assignments were settled. The Worker, server, and isolated Herdr session were stopped. |

The dispatch reservation and input admission describe server-side state.
The separate `sent` and `received` Receipt stages were unconfirmed.

`azami install hooks` exited 0 and added one `UserPromptSubmit` handler
to each user configuration. In the Codex review screen, the existing
prompt receipt handler and the new Azami handler were both trusted after
approval. The initial Codex configuration blocked the first fixture prompt
with `invalid_arguments`. The older installed Azami on the profile's
PATH reproduced that error for `hook-receipt`. The tested build
accepted the command. A per-launch PATH override did not resolve it.

The successful Codex run used an isolated `CODEX_HOME` with copies of
the two hook definitions. It selected the tested Azami by absolute
path. Timing wrappers recorded only elapsed time and exit status.
The Worker used the same `CODEX_HOME` for queue submission. Both panes
and the Worker used the same private `XDG_RUNTIME_DIR`. At the delivered
Codex prompt, Azami took 9.83 ms and the existing receipt handler
took 125.83 ms. Both exited 0. These are single wall-clock observations of the wrapped
commands. Claude hook timings were unconfirmed.

Claude Code used the initial test configuration. The provider held the socket
message because the session bypassed permission prompts and the
sender did not attest its permission mode. The exercise approved that
one message in the provider UI. The missing Receipt leaves open
whether the cross-session release invoked the hook and whether the
hook saw the original frame and session ID.

## Isolated retest on develop at `ada3f52b`

**Overall result: fail at definitive non-submission after restart.**
Both native routes produced a single pane submission and a matching
`turn_started` Receipt. The unsubmitted reservation still produced
zero submissions after restart and an identical command retry.

The build used `16a705a8`, based on `ada3f52b` with reader
registration diagnostics in `e238767e` and `d8095115`. It included the fail-open hook change `c74c447`. The debug
build completed in 47.19 s on Linux x86_64. The exercise used a fresh
loopback SQLite Ledger and one session per provider in an isolated
Herdr workspace. The fixture used only the Herdr integration and Azami receipt hooks.

The provider panes and Worker used the same private runtime directory.
Both panes used a private `HOME`, `CLAUDE_CONFIG_DIR`, and `CODEX_HOME`.
The providers ran in an empty fixture directory. The installer wrote
one receipt hook per provider under that private home, using the
absolute path to the tested binary. Codex trusted the fixture Herdr
and receipt hooks in its isolated settings.

In two checks about five minutes apart on 2026-12-11,
`grep -n hook-receipt ~/.claude/settings.json ~/.codex/hooks.json`
returned exit 1 with empty output. SHA-256 checks of both files
matched between the two observations.

| Step or case | Result | Observation |
| --- | --- | --- |
| 1–4. Setup, readiness, enrollment, and seating | Pass for the exercised path | Build, readiness, pairing, join, and both Role swaps exited 0. Both isolated panes reported a canonical session ID and a binding revision. The CLI started `run:acceptance-start` with events 1–3. |
| 5. Codex queue | Pass for the observed route | `delivery:retest-one` displayed one input and one matching answer. Event 9 recorded a single `turn_started` Receipt from `agent_hook`, 343 ms after event 6 reserved the offer. The Assignment report and closure exited 0. |
| 5. Claude Code socket | Pass for the observed route | `delivery:retest-two` displayed one input and one matching answer. Event 20 recorded a single `turn_started` Receipt from `agent_hook`, 162 ms after event 17 reserved the offer. No peer-message approval was needed in the isolated profile. The Assignment report and closure exited 0. |
| 6. Confirmed handoff | Pass | Restart readiness exited 0 on the first attempt. The restart took about 9 ms from the migration log to the listening log. Both Receipt event IDs were preserved. The Codex pane still showed exactly one submission for `delivery:retest-one`. |
| 6. Inconclusive Receipt | Pass for fencing | The fixture withheld its receipt socket for `delivery:retest-unknown`. The Codex pane answered once, with input admission at event 30 and no stored Receipt. The socket was restored before restart. There was zero additional input. Operator abandonment initially rejected the unexpired lease, then succeeded at event 43 after its deadline. |
| 6. Definitive non-submission | Fail | Pausing the fixture Worker before `assign` left `delivery:retest-recover` reserved at event 33 with no Bind, admission, or pane input. After restarting the server on the same Ledger and reconnecting the Worker, status still showed `handoff_outcome_unknown`. Retrying `assign` with the original command ID returned exit 0 and the same Assignment ID. The command still mapped to events 31–33, and pane submissions remained zero. |
| 6. No native route | Pass | With Codex removed from the fixture Worker's command path, `delivery:retest-no-route` was deferred at event 39 with `no_eligible_native_route`. The coordinator could read it, and terminal input remained zero. |
| 6. End | Pass | The Operator closed the Run with `run end`, exit 0, and event 45 recorded `run_ended`. The isolated provider panes, Worker, and server were stopped. |

The Ledger did not provide separate `sent` or `received` Receipts
for these successful routes. The previous Ledger startup timeout did
not recur in this retest. The remaining failure is the reserved
Delivery that stays unknown after a successful restart.


## Isolated recovery retest at `11179531`

The four recovery cases and the Operator ending the Run passed. The
Linux x86_64 debug build of Azami 0.0.1 completed in 28.98 s. A fresh
loopback SQLite Ledger, a paired Worker, and one Claude Code pane and
one Codex pane were used. Both panes reported a verified binding before
seating. The absolute path to the tested binary appeared in the receipt
hook in each private provider configuration. Codex trusted the two fixture
hooks.

The Worker and both panes shared a private `XDG_RUNTIME_DIR` and used
the fixture's `HOME`, `CLAUDE_CONFIG_DIR`, and `CODEX_HOME`. The
`hook-receipt` search of the two shared settings files returned exit 1
with empty output before and after the exercise. The shared Codex file's
checksum matched. The shared Claude file's checksum differed. Its
modification time preceded both receipt hook installation and the two
provider launches. The source of that change was unverified.

The server restarted on the same Ledger. An early readiness probe
returned exit 4 while the listener was unavailable. The restarted
server reached its listening state 11.8 ms after logging migration
startup, and the next readiness probe exited 0. The Worker reconnected
with a different connection generation and both pane bindings became
current again.

| Case | Evidence |
| --- | --- |
| Definitive non-submission | The paused Worker left `delivery:stage6-recover` reserved at event 22 with no Bind, admission, or pane input. An identical `assign` after reconnect exited 0, kept the same Assignment and Delivery IDs, and left the original command result at events 20–22. Event 23 recorded a reservation for the new connection generation. Bind 24 preceded admission 25, and Receipt 26 recorded `turn_started` from `agent_hook`. Repeating the command once more exited 0. The isolated Codex transcript contained exactly one submission and one answer for this Delivery. |
| Confirmed handoff | `delivery:stage6-confirm` retained its existing Receipt at event 9, with `turn_started` from `agent_hook`. The same command ID returned exit 0 after restart, and the Codex transcript still contained exactly one submission. |
| Inconclusive Receipt | The fixture withheld its private receipt socket for `delivery:stage6-inconclusive`. Its admission at event 19 survived restart without a Receipt. The same command ID returned exit 0 and the transcript contained exactly one submission across the restart. Operator abandonment initially returned exit 5 with `delivery_input_lease_active`, then exited 0 at event 39 after the deadline. |
| No eligible native route | Removing Codex from the fixture Worker's command path yielded `no_eligible_native_route` at event 36. The coordinator's inbox reported it, and neither provider transcript contained the fixture input. |
| Run end | The Operator's `run end` exited 0, and event 43 recorded `run_ended` with the Operator actor. The providers, Herdr session, Worker, and server exited. The private fixture was removed. |

The Claude Code pane received none of this retest's Assignment bodies.
The earlier isolated retest records positive Claude Code Delivery
evidence for Step 5.

## Second-machine Worker acceptance

The [direct TLS experiment](../worker/direct-tls-worker-acceptance.md) records
successful SQLite runs in both placements and the successful
[PostgreSQL 19 first placement](../worker/direct-tls-worker-acceptance.md#postgresql-19-live-delivery).
The v0.0.2 release criterion requires SQLite with the server and Worker
roles exchanged between machines, plus PostgreSQL 19 in the first
placement.

Use a fresh Ledger with the backend under test and a separate Operator
terminal. Start and seat each Run after the server observes its panes.

- **SQLite, both placements.** In each placement, run Claude Code and
  Codex separately. Seat one live Herdr pane as a single Member holding
  the coordinator Role, and issue an Assignment to that Member.
- **PostgreSQL 19, first placement.** Use one Run with separate live
  Herdr panes for the coordinator, Claude Code Member, and Codex Member.
  Seat all three, then use the coordinator Role to issue distinct
  Assignments to the two assignees.

Both machines need eligible native Delivery routes for Claude Code
and Codex when serving as the Worker. Check the
[known Delivery limitations](../../release/v0-0-2.md#known-limitations)
before the exercise. If either route is unavailable, record the missing
capability and leave that placement unconfirmed.

Configure the central server for direct HTTPS with a certificate from
a public CA. On a tailnet, use a certificate issued through Tailscale.
Configure the Worker to connect to the server's HTTPS origin using the
name covered by the certificate. Use ordinary certificate verification
and authenticate the Worker through the pairing flow.

For each Assignment, confirm delivery to the intended pane by
correlating a `turn_started` Receipt with the recorded Delivery binding,
and record the Member's CLI report. Close each Assignment and
end each Run with exit 0. The release check passes when these observations
are recorded for both agents in every required backend and placement.

Identify the backend and placement of each Run in the published
evidence. Record the observed counts and correlation results, with
neutral pane aliases. Include Run, Assignment, Delivery, Receipt, and
report identifiers when retained, and explain any limits of the retained
evidence. Omit machine names, operating systems, and hostnames.

Record detailed setup and observed results in the separate experiment
record when the exercise runs.
