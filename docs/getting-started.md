# Getting started

Install Azami, start a local SQLite server, enroll a Worker, and seat a
Member in a Formation Run.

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

The steps below require Azami v0.0.2 or later. Start with the published
[release archive and checksum for your platform](release.md#release-assets).
Follow that guide to verify the checksum and build provenance before
extracting the archive. Place the executable on your `PATH` and run
`azami --version` to confirm the installed version.
If you need an unreleased build, [build from source](#build-from-source).

### Use Homebrew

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

Install Git, Rust through rustup, and a native linker. Clone the repository
and check out the release tag you want to build. Use `develop` to try the
upcoming release. From the checkout root, run:

```sh
cargo build --locked --package azami
target/debug/azami --version
export PATH="$PWD/target/debug:$PATH"
```

Cargo uses [the pinned Rust toolchain](../rust-toolchain.toml) and the
dependency versions in the lockfile. Set the same `PATH` in each terminal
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
  azami server --config azami-preview/server.toml
```

Leave the server running in the foreground. In another terminal in the
same working directory, check readiness:

```sh
azami server --config azami-preview/server.toml --check-ready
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
azami install hooks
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
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker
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

For the unreleased macOS login service, see
[Start a Worker at macOS login](worker-service.md). It preserves enrollment
and waits for Herdr without keeping a terminal open.

## Start a Formation Run

In the Operator terminal, provide the Client token and the server origin.
Use the same working directory as the server example.

```sh
export AZAMI_SERVER_URL=http://127.0.0.1:7420
export AZAMI_TOKEN="$(cat azami-preview/operator-token)"
azami --json run panes
```

Find `review-pane` on the enrolled Node. Each row now includes `seating`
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

Create a [Formation file](formation-file.md) with a coordinator Role. Use
the exact label from the pane list in the `ROLE=MEMBER@LABEL` seat.

```sh
cat > azami-preview/formation.toml <<'TOML'
version = 1
id = "solo-review"
coordinator = "lead"

[[roles]]
id = "lead"
TOML
azami --json run start --formation azami-preview/formation.toml \
  --seat 'lead=coordinator@review-pane'
```

If start reports `seat_identity_pending`, complete one turn in the
agent pane, refresh `azami --json run panes`, and retry once a binding
revision appears.

The result contains `result.run_id`. Keep it for status and subsequent
commands. From your Operator terminal, run `azami status --run RUN_ID`.
In English output, confirm the new Run shows `active` and
`seated Roles 1`.

To try the [Assignment and reporting exercise](experiments/formation/single-host-acceptance.md#assign-observe-delivery-and-report),
start a new Run from a Formation file with a coordinator and an
assignee Role. Seat both Roles in verified agent panes. The exercise
provides its own fixture. See
[Report body availability](conventions/cli.md#report-body-availability)
for reading stored reports.

Each delivered Assignment starts with its Run, recipient Member, and
Assignment IDs, a result Report command that reads its body from standard
input, and an inbox command. Use the inbox command to read the recorded
allowed paths and acceptance criteria for that Assignment. Follow the
continuation shown by inbox if the Assignment is on a later page.

If work no longer needs a Result Report, the Operator can run
`azami assign cancel ASSIGNMENT_ID --run RUN_ID --reason "Work is no longer needed"`.
The current coordinator can add `--as-member MEMBER_ID` from its verified pane.
See [Delivery input recovery](conventions/cli.md#failure-codes-and-recovery) if an
unresolved Delivery blocks cancellation.

When all Assignments are closed or canceled, end the Run with
`azami run end --run RUN_ID`. Stop the Worker and then the server with
Ctrl+C in their terminals. Unset `AZAMI_TOKEN` in the Operator shell when
you finish. The SQLite Ledger stays in `azami-preview/`.

For a persistent database deployment, see
[Start with PostgreSQL](operations/server.md#start-with-postgresql).
