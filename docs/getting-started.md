# Getting started

Run `azami setup` to prepare the agent integrations, Herdr plugin, and
Worker service. Use an [existing HTTPS server](#register-with-a-live-approval-code)
or [try a local SQLite server](#try-a-local-sqlite-server). Both paths lead to
the same walkthrough with two Codex agents in Herdr.

## Before you start

[Install Azami](#install-azami) and use matching Server, Worker, and CLI
builds. Have Herdr 0.9.5 or later, an authenticated Codex CLI, and `jq`
on your PATH. If Codex integration is new to Herdr, run
`herdr integration install codex`. Run `herdr` in its own terminal and
leave it open.

## Register with a live approval code

Use an HTTPS server that supports code enrollment. Ask its administrator
for the verified origin, including any nondefault port, and arrange for
an Operator to approve your request. For a private CA, the administrator
[exports a trust bundle](conventions/cli.md#setup-and-remote-access) with
`azami server trust-export`. Run `azami worker trust-import FILE` with that
verified bundle on each requesting or approving OS account that needs
the private CA.

1. Run `azami setup` in a terminal. Select the Codex skills and receipt
   hooks, the Herdr plugin, and the Worker service, then review and apply.
   At registration, enter the verified HTTPS origin and choose Worker.
   Choose Operator and Worker if this account also needs Operator access.
2. On the approving terminal, use the deployment's Operator credential
   and run `azami approve https://server.example` with the same origin.
   Enter the request code, review the origin and effects, and enter the
   verification phrase from the requesting terminal's live screen.
3. Check the Worker service with `azami worker status`, then
   [seat the panes](#seat-the-panes). Check the
   [Worker connection notices](operations/server.md#worker-connection-notices)
   if the panes are unavailable.

Use the standalone command for the same role to start or resume a request.
With `azami setup --yes`, setup prints these commands instead of starting
registration.

| Registration | Request command |
| --- | --- |
| Worker | `azami worker join https://server.example --code` |
| Operator and Worker | `azami login https://server.example --with-worker` |
| Operator | `azami login https://server.example` |

## Try a local SQLite server

Use this path on one machine if you do not have an HTTPS deployment. The
loopback HTTP server uses the legacy one-time pairing input. Use a fresh OS
account if you need to keep an existing Worker registration untouched.

### Start a local server

Have OpenSSL on your PATH. From a working directory outside any Git
checkout, create a private directory and keep the server running in it.

```sh
(
  set -e
  umask 077
  mkdir azami-preview
  cd azami-preview
  openssl rand -hex 32 > operator-token
  operator_token=$(cat operator-token)
  token_digest=$(printf '%s' "$operator_token" | openssl dgst -sha256 -r | cut -d ' ' -f 1)
  cat > server.toml <<TOML
listen = "127.0.0.1:7420"
health_port = 7421
database_url = "sqlite://azami.db?mode=rwc"
client_token_sha256 = "$token_digest"
TOML
  azami server start --config server.toml
)
```

<a id="enroll-and-start-a-worker"></a>

### Pair and join

Open another terminal and change to the `azami-preview` directory you just
created. Check readiness and request the one-time pairing input in this
terminal. Keep both credentials private.

```sh
azami server check-ready --config server.toml &&
  azami worker pairing http://127.0.0.1:7420 < operator-token
```

Copy the value under `Pairing input:` (`ペアリング入力:` in Japanese). Run join,
paste only that value at the hidden prompt, and press Enter.

```sh
azami worker join http://127.0.0.1:7420
azami setup
```

Select the Codex skills and receipt hooks and the Herdr plugin. Leave the
Worker service unselected for this trial and skip any registration prompt.
Start the Worker in this terminal and leave it running.

```sh
herdr_socket=$(herdr status server --json | jq -er 'select(.running) | .socket') &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker start
```

When it reports `Worker connected and running.`, open a new terminal in
`azami-preview` for the remaining steps.

## Seat the panes

Use one working directory for the Formation file and both Herdr workspaces.
For the local trial, use the same `azami-preview` directory. For an HTTPS
server, use a fresh directory for the walkthrough. In that directory, write
the two-Role Formation and open two Codex panes:

```sh
cat > formation.toml <<'TOML'
version = 1
id = "two-seat-review"
coordinator = "lead"

[[roles]]
id = "lead"

[[roles]]
id = "reviewer"
TOML

for member in lead reviewer; do
  pane=$(herdr workspace create --cwd "$PWD" --label "$member" --no-focus |
    jq -er '.result.root_pane.pane_id') &&
  herdr pane rename "$pane" "$member" &&
  herdr agent start "$member" --kind codex --pane "$pane" || break
done
```

Follow any Codex hook trust prompts. Give each agent one short turn, such as
“Reply ready”, so Herdr can report its session identity.

<a id="start-a-formation-run"></a>

### Create a Team

From the unseated `lead` pane, open the
[Herdr picker](architecture/agent-and-shell-integration.md#create-a-team-from-picker).
Use the `formation.toml` in that pane's working directory, name the Team
`first-review`, assign `lead` and `reviewer` to their matching Roles, and
review and confirm.

To create the same Team from the CLI, ask the agent in the `lead` pane to
run the following command there. The saved Worker enrollment supplies
the server address and the authority for this first Team.

```sh
azami team create first-review --formation formation.toml \
  --seat 'lead=lead@lead' --seat 'reviewer=reviewer@reviewer' \
  --command-id first-review-team
```

If Azami cannot verify a pane, check both agent turns and the Worker connection
before retrying the CLI command with the same Command ID.

## Send one Task and read the Result

Ask `lead` to send a Task to `reviewer` and keep the returned `result.task_id`.

```sh
azami --json task create --team first-review --member reviewer \
  --summary 'Calculate 2 + 2 and report how you checked it. Leave files unchanged.' \
  --acceptance 'The Result gives the sum and confirms no files changed.' \
  --command-id first-review-task
```

If the notification is missing after create succeeds, check `result.delivery` and run the returned `team show` command to inspect delivery.

When the notification reaches `reviewer`, the agent uses the included
`azami task list --json` command to read the scope and acceptance criteria.

<a id="create-write-read-and-close-a-task"></a>

In `reviewer`, send the actual Result on standard input using the delivered `azami task write` command.

After `reviewer` reports, ask `lead` to read the Result. Replace `TASK_ID`
with the ID returned by create.

```sh
azami task read TASK_ID --team first-review
```

## After the first Task

- Once you accept the Result, run `azami task close TASK_ID --team first-review`
  in `lead`. See [Seated Team commands](seated-run-commands.md) for ongoing work.
- To end the local trial, press Ctrl+C in the foreground Worker terminal,
  then in the local server terminal. The Ledger stays in `azami-preview/`.
- For a managed Worker, see how to inspect or remove the service in the
  [macOS](worker-service.md) or [Linux](worker-service-linux.md) guide.
  See [container deployment](operations/server.md#deploy-a-container) for
  automatic server startup.
- See [agent and shell integration](architecture/agent-and-shell-integration.md)
  for agent skills, hook removal, and Claude Code.
- For a named Herdr session, use `--session NAME` before each Herdr subcommand
  and use its socket when starting the Worker. See [Herdr endpoint
  selection](configuration.md#share-the-local-herdr-endpoint).
- To expand beyond one machine, follow [HTTPS registration](#register-with-a-live-approval-code)
  or [start with PostgreSQL](operations/server.md#start-with-postgresql).
  For startup issues, see [server readiness](operations/server.md#check-readiness)
  and [Worker connection notices](operations/server.md#worker-connection-notices).
- For enrollment or Delivery errors, follow the command's recovery guidance
  and see the [CLI conventions](conventions/cli.md#failure-codes-and-recovery).

## Install Azami

This guide uses v0.0.3 features, including setup and approval-code
registration. If your installation channel has an older version, use its
versioned guide or build a compatible development revision.
[Getting started with v0.0.2](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/getting-started.md)
covers the prior release. For an existing deployment, follow the
[v0.0.3 upgrade guide](operations/upgrade-v0-0-3.md).

### Build from source

Install Git, Rust through rustup, and a native linker. Check out the same
revision used by the deployment, then run these commands from the checkout
root:

```sh
cargo build --locked --package azami
export PATH="$PWD/target/debug:$PATH"
azami --version
```

Use that same absolute `target/debug` directory on PATH in every terminal,
including the one that launches Herdr. Compare the full commit shown by
`azami --version` when matching development builds.

### Use Homebrew

On Apple silicon macOS or x86-64 Linux, install with
`brew install miraius-llc/tap/azami`. You can also use a verified
[release archive](release.md#release-assets). Check the installed version
with `azami --version` and use the guide for that version.
