# Getting started

Register one machine, seat two Codex agents in Herdr, and send a Task from
`lead` to `reviewer`. The example runs a local Azami server with SQLite.

## Before you start

Use the same Azami build in every terminal. If you need it, [install
Azami](#install-azami) first. Have Herdr, an authenticated Codex CLI, OpenSSL,
and `jq` on your PATH. Start in a new working directory outside any Git
checkout.

## 1. Register the machine

### Start a local server

Create a private SQLite deployment and keep the server running in this
terminal.

```sh
(
  set -e
  umask 077
  mkdir azami-preview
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

<a id="enroll-and-start-a-worker"></a>

### Pair and join

In another terminal in the same working directory, check that the server is
ready, then ask it for one-time pairing input. Keep both credentials private.

```sh
azami server check-ready --config azami-preview/server.toml &&
  azami worker pairing http://127.0.0.1:7420 < azami-preview/operator-token
```

Copy the one-time value on the line under `Pairing input:` (`ペアリング入力:` in
Japanese). Run join, paste only that value at the hidden prompt, and press Enter.
Join saves the server address and the Worker credential for this machine.

```sh
azami worker join http://127.0.0.1:7420
```

## 2. Seat the panes

Install the Codex integration and Azami receipt hooks before opening the
agents. Then leave Herdr running in its own terminal.

```sh
herdr integration install codex
azami hooks install
herdr
```

Back in the terminal you used to join, create two panes with the same names
as their Roles and Members.

```sh
for member in lead reviewer; do
  pane=$(herdr workspace create --cwd "$PWD/azami-preview" --label "$member" --no-focus |
    jq -er '.result.root_pane.pane_id') &&
  herdr pane rename "$pane" "$member" &&
  herdr agent start "$member" --kind codex --pane "$pane" || break
done
```

Follow any Codex hook trust prompts. Give each agent one short turn, such as
“Reply ready”, so Herdr can report its session identity.

<a id="start-a-formation-run"></a>

### Create a Team

In the same terminal, write the two-Role Formation, then start the Worker.
Keep it running and wait for its connection notice.

```sh
cat > azami-preview/formation.toml <<'TOML'
version = 1
id = "two-seat-review"
coordinator = "lead"

[[roles]]
id = "lead"

[[roles]]
id = "reviewer"
TOML

herdr_socket=$(herdr status server --json | jq -er 'select(.running) | .socket') &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker start
```

Ask the agent in the `lead` pane to run the following command there. It uses
the machine's saved enrollment, so the agent needs no Operator token or server
address. Use these exact pane labels.

```sh
azami team create first-review --formation formation.toml \
  --seat 'lead=lead@lead' --seat 'reviewer=reviewer@reviewer' \
  --command-id first-review-team
```

If Azami cannot verify a pane, check that the Worker is connected and both
agents have finished a turn. When retrying the same creation, keep its command
ID.

## 3. Send one Task and read the Result

Ask `lead` to send a Task to `reviewer` and keep the returned `result.task_id`.

```sh
azami --json task create --team first-review --member reviewer \
  --summary 'Calculate 2 + 2 and report how you checked it. Leave files unchanged.' \
  --acceptance 'The Result gives the sum and confirms no files changed.' \
  --command-id first-review-task
```

A successful create records the Task. When the Task notification arrives in
the `reviewer` pane, the agent uses the included `azami task list` command to
read the scope and acceptance criteria. It does the work and sends the actual
Result through standard input using the included `azami task write` command.

After `reviewer` reports, ask `lead` to read the Result. Replace `TASK_ID`
with the ID returned by create.

```sh
azami task read TASK_ID --team first-review
```

## After the first Task

- Once you accept the Result, run `azami task close TASK_ID --team first-review`
  in `lead`. See [Seated Team commands](seated-run-commands.md) for ongoing work.
- When finished, press Ctrl+C in the Worker terminal, then the server terminal.
  The Ledger stays in `azami-preview/`.
- Set up automatic Worker startup, check after a reboot, or remove the service
  with the [macOS](worker-service.md) or [Linux](worker-service-linux.md) guide.
  See [container deployment](operations/server.md#deploy-a-container) for
  automatic server startup.
- See [agent and shell integration](architecture/agent-and-shell-integration.md)
  for agent skills, hook removal, and Claude Code.
- For a named Herdr session, use `--session NAME` before each Herdr subcommand
  and use its socket when starting the Worker. See [Herdr endpoint
  selection](configuration.md#share-the-local-herdr-endpoint).
- To expand beyond one machine, follow [HTTPS enrollment](operations/server.md#connect-a-worker-on-another-machine)
  or [start with PostgreSQL](operations/server.md#start-with-postgresql).
  For startup issues, see [server readiness](operations/server.md#check-readiness)
  and [Worker connection notices](operations/server.md#worker-connection-notices).
- For enrollment or Delivery errors, follow the command's recovery guidance
  and see the [CLI conventions](conventions/cli.md#failure-codes-and-recovery).

<a id="create-write-read-and-close-a-task"></a>

### Report a Result from the receiving pane

Use the Team and Task values in the delivered command. Replace the example
body with the actual Result and checks before running it in `reviewer`.

```sh
azami task write --team first-review --task TASK_ID --kind result <<'AZAMI_REPORT'
[Replace with your actual Result and the checks you ran]
AZAMI_REPORT
```

## Install Azami

Use a build that supports Team creation from an enrolled Herdr pane. Until
v0.0.3 is available, build from a checkout that contains that change.

### Build from source

Install Git, Rust through rustup, and a native linker. From the checkout root:

```sh
cargo build --locked --package azami
export PATH="$PWD/target/debug:$PATH"
azami --version
```

Use that same absolute `target/debug` directory on PATH in every terminal,
including the one that launches Herdr. The `0.0.3-dev` suffix is shared by many
development builds. Use the commit shown by `azami --version` to identify yours.

### Use Homebrew

On Apple silicon macOS or x86-64 Linux, install with
`brew install miraius-llc/tap/azami`. You can also use a verified
[release archive](release.md#release-assets). Check the installed version
with `azami --version`.

For an existing deployment, follow the
[v0.0.3 upgrade guide](operations/upgrade-v0-0-3.md). If your installed
version is v0.0.2, use its
[versioned getting-started guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/getting-started.md).
