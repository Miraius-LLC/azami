# Getting started

Install Azami, start a local SQLite server, enroll a Worker, and seat a
coordinator and a worker in a Formation Run.

## Before you start

- Use x86-64 Linux or Apple silicon macOS for these instructions.
- Install [Herdr](https://herdr.dev/tui/docs/) and authenticate with either
  Claude Code or Codex on the Worker machine. The
  [v0.0.2 single-host results](release/v0-0-2.md#single-host-acceptance-results)
  link to the tested configurations and their results.
- Have OpenSSL and jq on your `PATH`. OpenSSL generates the local Operator
  token and jq reads Herdr's JSON output.
- To verify a published archive, have the GitHub CLI (`gh`) installed
  and authenticated.

## Install Azami

This guide uses the v0.0.3 command forms after the coordinated Task/CLI
cutover. The published v0.0.2 binary uses different commands: use the
[v0.0.2 getting-started guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/getting-started.md)
with that binary. For an existing deployment, follow the
[coordinated v0.0.3 upgrade](operations/upgrade-v0-0-3.md) before changing
binaries or Formation files.

To try these instructions before v0.0.3 is published, use a `develop`
source build as described below; it reports `0.0.3-dev`. Installing the
published archive or Homebrew formula does not select that source build.
For published releases, use the [archive and checksum](release.md#release-assets),
verify its checksum and provenance, place it on `PATH`, and confirm its
version with `azami --version`. A binary reporting `0.0.2` belongs with
the versioned guide above, not the commands below.

### Use Homebrew

Check `azami --version` after installation: a tap still serving 0.0.2
requires the versioned guide linked above, not the v0.0.3 commands below.

On Apple silicon macOS or x86-64 Linux, run
`brew install miraius-llc/tap/azami` for a new installation. For an
existing installation, run `brew update` and then
`brew upgrade miraius-llc/tap/azami`. If the upgrade requires trust, review
the formula and run `brew trust --formula miraius-llc/tap/azami` before retrying.
Homebrew downloads the platform's [release archive](release.md#release-assets)
over HTTPS and verifies its SHA-256. Run `azami --version` to confirm
the installed version.

If you previously configured the tap with an SSH remote, switch it to
HTTPS before running `brew update`:

```sh
brew tap --custom-remote miraius-llc/tap https://github.com/Miraius-LLC/homebrew-tap
```

### Build from source

Install Git, Rust through rustup, and a native linker. Clone the repository. From its checkout root, select the
`develop` branch containing the coordinated v0.0.3 cutover:

```sh
git switch develop
```

Then build and select that executable:

```sh
cargo build --locked --package azami
target/debug/azami --version
export PATH="$PWD/target/debug:$PATH"
```

Cargo uses [the pinned Rust toolchain](../rust-toolchain.toml) and the
dependency versions in the lockfile. Confirm the source build reports
`0.0.3-dev` with the approved cutover commit and clean source state (the
version alone does not identify a development build), then run `azami --version` after setting PATH to check which
binary the shell selects. A checkout of tag `v0.0.2` builds 0.0.2 instead
and requires its versioned guide. Set the same `PATH` in each terminal
that needs the source build.

## Start a local server

These commands use a local directory for the SQLite Ledger and the
Operator's Client token. Set it up once in a new working directory
outside any Git checkout. Keep the directory and token private. Use
OpenSSL to generate the token. The server configuration receives its
SHA-256 digest. Reuse the configuration when restarting the server.

```sh
(
  umask 077
  mkdir -p azami-preview
  openssl rand -hex 32 > azami-preview/operator-token
  operator_token=$(cat azami-preview/operator-token)
  token_digest=$(printf '%s' "$operator_token" | openssl dgst -sha256 -r | cut -d ' ' -f 1)
  cat > azami-preview/server.toml <<TOML
listen = "127.0.0.1:7420"
health_port = 7421
database_url = "sqlite://azami-preview/azami.db?mode=rwc"
client_token_sha256 = "$token_digest"
TOML
) &&
  azami server start --config azami-preview/server.toml
```

Leave the server running in the foreground. In another terminal in the
same working directory, check readiness:

```sh
azami server check-ready --config azami-preview/server.toml
```

Exit status 0 means the server is ready. If either port is in use, choose
free ports and use the new API port in the origin below. For startup
and connection failures, see
[Check readiness](operations/server.md#check-readiness).

## Enroll and start a Worker

For native Delivery, install Herdr and a supported agent CLI on the Worker
machine, then authenticate with that agent. Set up the corresponding
Herdr integration to expose the agent session identity. For example,
for Codex run `herdr integration install codex`; for Claude Code run
`herdr integration install claude`. Install Azami's receipt hooks before
starting the agent in a Herdr pane:

```sh
azami hooks install
```

Open Herdr with `herdr` and leave the session running. From another
terminal on the Worker machine, create a workspace and label its first
pane. The example uses `jq` and the default Herdr session. For a named
session, put `--session NAME` before the subcommand on each Herdr command.

```sh
workspace=$(herdr workspace create --cwd "$PWD" --label "Azami review" --no-focus)
pane_id=$(printf '%s\n' "$workspace" | jq -er '.result.root_pane.pane_id')
herdr pane rename "$pane_id" review-pane
herdr agent start review-pane --kind codex --pane "$pane_id"
assignee_workspace=$(herdr workspace create --cwd "$PWD" --label "Azami worker" --no-focus)
assignee_pane_id=$(printf '%s\n' "$assignee_workspace" | jq -er '.result.root_pane.pane_id')
herdr pane rename "$assignee_pane_id" work-pane
herdr agent start work-pane --kind codex --pane "$assignee_pane_id"
```

Use the same name for the agent and the pane label. For Claude Code,
use `--kind claude` and its corresponding Herdr
integration. Follow any hook trust prompts from the agent. The Worker
and the agent hook need the
[same user and runtime directory](configuration.md#share-the-local-herdr-endpoint).
See [native route availability](conventions/cli.md#failure-codes-and-recovery)
for supported routes. Review the
[Codex process-argument limitation](release/v0-0-2.md#known-limitations)
before using native delivery on a shared host. For removal and hook
settings recovery, see
[Delivery receipt hooks](architecture/agent-and-shell-integration.md#delivery-receipt-hooks).

In the Operator terminal, keep standard output attached to the terminal.
The pairing command reads the Client token from standard input and
displays labeled Node ID and one-time pairing input on standard output.
It prints the next join command, without credentials, on standard error.

```sh
origin=http://127.0.0.1:7420
azami worker pairing "$origin" < azami-preview/operator-token
```

The terminal result has this shape (these are placeholders):

```text
Node ID: <node-id>
Pairing input:
<pairing-input>
```

In the Worker terminal, use the same origin and give `join` only the
value immediately below `Pairing input:`. Keep the pairing
input private. HTTP requires a loopback IP literal such as `127.0.0.1`.

```sh
origin=http://127.0.0.1:7420
azami worker join "$origin"
```

On terminal stdin, join prompts on standard error and hides the input.
Paste the pairing input and press Enter. Pipes and redirected files still
supply only the first line without a prompt. With `--json`, terminal input
remains hidden and the prose prompt is suppressed. Pairing and revoke keep
their existing Operator-token input behavior.

Ctrl+C, SIGTERM and SIGHUP also stop join while it waits for the server after
Enter. At that point registration may have completed remotely even though no
new credential was saved; follow the
[interrupted enrollment guidance](conventions/cli.md#setup-and-remote-access)
before retrying. Terminal restoration is best effort when the terminal has
disappeared and is impossible after SIGKILL.

If join reports `worker_origin_save_failed`, follow
[Worker enrollment recovery](conventions/cli.md#setup-and-remote-access).

Start the Worker in the foreground. With a running Herdr session, use its
socket so the Worker observes the intended panes. This example uses `jq`
and the default Herdr session; add `--session NAME` to the Herdr command
if you use a named session.

```sh
herdr_socket=$(herdr status server --json | jq -er 'select(.running) | .socket') &&
  test -S "$herdr_socket" &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker start
```

When stdout and stderr are both terminals and JSON mode is off, the Worker
prints `Worker connected and running. Keep this terminal open. Press Ctrl+C
to stop.` after its connection and local initialization succeed. Keep that
terminal open while the Worker is needed. If it cannot connect initially,
it says `Worker is not connected yet. Retrying automatically.` and gives the
same keep-open guidance once.

After a connection interruption, the Worker retries automatically. It prints
`Worker connection interrupted. Waiting for a stable connection.` once,
then `Worker connection restored and running.` after the latest initialized
connection remains up for two seconds. Diagnostic logs still show the
individual transport events. Press Ctrl+C to stop; `Stopping Worker...`
means shutdown has begun and pending work may still be draining. The process
exit and existing diagnostics indicate the outcome. These notices use your
selected English or Japanese display language. Redirecting either output
stream or using `--json` suppresses the notices without changing diagnostics.
No service is installed automatically.

If no socket is found, check that Herdr is running and that you selected
the intended session. Confirm the server logs a Worker connection for
the Node ID that pairing printed. For another machine, use the
[direct HTTPS enrollment steps](operations/server.md#connect-a-worker-on-another-machine).

## Start a Formation Run

In the Operator terminal, provide the Client token and the server origin.
Use the same working directory as the server example.

```sh
export AZAMI_SERVER_URL=http://127.0.0.1:7420
export AZAMI_TOKEN="$(cat azami-preview/operator-token)"
azami --json pane list
```

Find both `review-pane` and `work-pane` on the enrolled Node. Each row now includes `seating`
with a `status`, guidance and refresh commands. `ready` means the current
observation has a session and binding revision; it does not guarantee that
label selection or a later seating write will succeed.

For `identity_pending`, start the intended agent in that pane if needed and
complete one turn there, such as a short greeting, before refreshing the list.
A newly opened Codex pane may not report its identity until that first turn
finishes. Refreshing alone cannot complete it. For `stale`, check the Worker
connection and inspect the pane before refreshing; old evidence does not prove
that a first turn is needed. For `unknown`, the observation cannot establish readiness
or its reason: inspect the intended pane and refresh without guessing a cause.
A missing pane also calls for checking the Worker connection and Herdr socket.
The list only explains evidence; it never sends the greeting or seats an agent.
JSON guidance remains English; terminal guidance follows the display language.

Create a [Formation file](formation-file.md) with coordinator and worker Roles. Use
the exact label from the pane list in the `ROLE=MEMBER@LABEL` seat.

```sh
cat > azami-preview/formation.toml <<'TOML'
version = 1
id = "two-seat-review"
coordinator = "lead"

[[roles]]
id = "lead"

[[roles]]
id = "worker"
TOML
azami --json run start --formation azami-preview/formation.toml \
  --seat 'lead=coordinator@review-pane' \
  --seat 'worker=assignee@work-pane'
```

If start reports `seat_identity_pending`, complete one turn in the
agent pane, refresh `azami --json pane list`, and retry once a binding
revision appears.

The result contains `result.run_id`. Keep it for status and subsequent
commands. From your Operator terminal, run `azami run status --run RUN_ID`.
In English output, confirm the new Run shows `active` and
`seated Roles 2`.

## Create, report, and close a Task

Run Member commands from the named agent's verified Herdr pane, not the
Operator terminal. Both agent sessions must use the same source-build PATH
and server origin as above. Give each session the returned Run ID and set
`run_id` to that exact value there; the placeholder below must be replaced.
No Operator token is needed in either agent session.

In `review-pane` (Member `coordinator`):

```sh
export AZAMI_SERVER_URL=http://127.0.0.1:7420
run_id='[REPLACE with result.run_id from run start]'
azami --json task create --run "$run_id" --as-member coordinator \
  --member assignee --summary 'Calculate 2 + 2 and report the result. Do not edit files.' \
  --acceptance 'The Result states the correct sum and no files were changed.'
```

Keep the returned `result.task_id` exactly as printed. Do not create a
second Task to retrieve a lost result; follow uncertain-outcome recovery.
The Task is delivered to `work-pane` (Member `assignee`). There, replace
both ID placeholders with the received IDs, read the scope, do the work,
and report through stdin. **Do not run the report example unchanged:**
replace the bracketed body with the actual result and checks.

```sh
export AZAMI_SERVER_URL=http://127.0.0.1:7420
run_id='[REPLACE with the received Run ID]'
task_id='[REPLACE with the received Task ID]'
azami inbox --run "$run_id" --as-member assignee
azami report --run "$run_id" --as-member assignee --task "$task_id" --kind result <<'AZAMI_REPORT'
[REPLACE with your actual result, checks, and remaining issues]
AZAMI_REPORT
```

Back in `review-pane`, set `task_id` to the ID returned by create. Read
and review the Result before closing the Task; if it is absent, wait and
read again, and if it does not meet acceptance, request progress or correction.

```sh
task_id='[REPLACE with result.task_id from task create]'
azami task reports "$task_id" --run "$run_id" --as-member coordinator
```

Only after accepting the actual Result:

```sh
azami task close "$task_id" --run "$run_id" --as-member coordinator
```

See [Report body availability](conventions/cli.md#report-body-availability)
for retained report bodies. Historical v0.0.2 experiment records remain
unchanged and are not required to complete this exercise.

Each delivery is labeled `Azami Task` (`Azami の Task` in Japanese) and
starts with its Run, recipient Member, and
Task IDs, a result Report command that reads its body from standard
input, and an inbox command. Use the inbox command to read the recorded
allowed paths and acceptance criteria for that Task. Follow the
continuation shown by inbox if the Task is on a later page.

If work no longer needs a Result Report, the Operator can run
`azami task cancel TASK_ID --run RUN_ID --reason "Work is no longer needed"`.
The current coordinator can add `--as-member MEMBER_ID` from its verified pane.
See [Delivery input recovery](conventions/cli.md#failure-codes-and-recovery) if an
unresolved Delivery blocks cancellation.

Starting with v0.0.3, new Task IDs start with `task:`. Use the ID returned
by Azami unchanged: existing `assignment:` IDs remain valid, including
when a retry returns an older Task. Pass it with `--task` when reporting.
CLI JSON uses `task_id`, `task_ids`, and Task-shaped nested fields;
registered CLI error codes also use Task names, such as
`member_has_open_tasks`. Update scripts that read the old keys or codes;
there are no legacy aliases. Numeric exit codes and retry classifications
remain unchanged. Stored Event payloads, database columns, and protocol
names retain their existing names.

When all Tasks are closed or canceled, return to the Operator terminal
and use the Run ID returned by run start to end the Run with
`azami run end --run RUN_ID`. Stop the Worker and then the server with
Ctrl+C in their terminals. Unset `AZAMI_TOKEN` in the Operator shell when
you finish. The SQLite Ledger stays in `azami-preview/`.

For a persistent database deployment, see
[Start with PostgreSQL](operations/server.md#start-with-postgresql).
