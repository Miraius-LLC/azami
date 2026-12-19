# Getting started

Use an [existing HTTPS server](#register-with-a-live-approval-code) or
[try a local SQLite server](#try-a-local-sqlite-server). Both paths use
`azami setup` to prepare the agent integrations and Herdr plugin before
seating two Codex agents in Herdr on Linux or macOS. To add a Member from
Windows 11 x64, follow the
[manual Tasks guide for owned Codex](architecture/agent-and-shell-integration.md#manual-tasks-in-an-owned-codex-conversation).

For a Windows Worker, follow the
[installed Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).

## Before you start

[Install Azami](#install-azami) and use matching Server, Worker, and CLI
builds. Have Herdr 0.9.5 or later, an authenticated Codex CLI, and `jq`
on your PATH. If Codex integration is new to Herdr, run
`herdr integration install codex`. Run `herdr` in its own terminal and
leave it open.

With `azami` on your PATH, run `azami skills show member` in a regular
shell to read the role guide offline. For an optional Antigravity CLI
shortcut, see the [role guide instructions](architecture/agent-and-shell-integration.md#read-a-role-guide-in-antigravity-cli).

## Register with a live approval code

Ask the HTTPS Server administrator for its verified origin, including any
nondefault port. Arrange for an enrolled Operator to approve Worker access
or a Server administrator to approve Operator access. If you are replacing
an older deployment, follow the [cutover guide](operations/upgrade-v0-0-3.md).

If the server uses a private CA, the administrator exports its
[configured public CA](conventions/cli.md#setup-and-remote-access) on the
server host. Replace the example with the verified HTTPS origin:

```sh
azami server trust-export https://server.example:8443 --config server.toml > azami-trust.json
```

Transfer `azami-trust.json` through a trusted channel. Import it as each
requesting or approving OS account that needs the private CA:

```sh
azami worker trust-import azami-trust.json
```

1. Unset `AZAMI_TOKEN` in the shell where you will register, even if its
   value is empty. Run `azami setup` in that terminal. Select the Codex
   skills and receipt hooks, the Herdr plugin, and the Worker service,
   then review and apply.
   At registration, enter the verified HTTPS origin and choose Worker.
   Choose Operator and Worker if this account also needs Operator access.
2. For a Worker-only request, run `azami approve https://server.example:8443`
   with the saved Operator credential for that exact origin. For a request
   containing Operator access, ask the Server administrator to run
   `azami server admin approve --config server.toml` on the Server host.
   Enter the request code, review the origin and effects, and enter the
   verification phrase from the requesting terminal's live screen.
3. If you registered an Operator, run `azami --json config explain` and
   confirm `result.settings.server_url.value` is the verified HTTPS origin
   and `result.credential_source` is `keyring` or `protected_file`.
   Then verify a read with `azami --json team list --operator </dev/null`.
   Check the Worker service with `azami worker status`, then
   [seat the panes](#seat-the-panes). Check the
   [Worker connection notices](operations/server.md#worker-connection-notices)
   if the panes are unavailable.

Use the standalone command for the same role to start or resume a request.
With `azami setup --yes`, setup prints these commands instead of starting
registration.

If input ends during setup, the command stops with a nonzero exit status.
At a registration prompt, press Ctrl+D on an empty input line to stop.
Components already installed remain in place. If a component installation
or preference save already failed, setup returns that failure's exit status.

| Registration | Request command |
| --- | --- |
| Worker | `azami worker join https://server.example:8443 --code` |
| Operator and Worker | `azami login https://server.example:8443 --with-worker` |
| Operator | `azami login https://server.example:8443` |

## Try a local SQLite server

Before starting this trial, check `azami worker status` and stop any Worker
already running under the same OS account.

Use a disposable HTTPS origin and a fresh local profile to keep existing
Client, Worker, and pending enrollment state separate. On Linux or macOS,
open a shell outside any Git checkout. Pick a free localhost API port that
you have never used for Azami in this OS account. Credentials in an OS
keyring are keyed by origin, including the port. Choose a different free
port for the loopback health listener. Set `trial_port` and `health_port`
in the Server terminal before running the commands below.

### Start a local server

Have OpenSSL on your PATH. Create a private runtime directory and a
localhost certificate, then leave the Server running in this terminal.

```sh
(
  set -e
  umask 077
  : "${trial_port:?Choose a new API port}" "${health_port:?Choose a separate health port}"
  mkdir azami-preview
  cd azami-preview
  mkdir admin
  printf 'https://localhost:%s\n' "$trial_port" > origin
  openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=Azami-local-CA \
    -addext basicConstraints=critical,CA:TRUE -addext keyUsage=critical,keyCertSign \
    -keyout ca-key.pem -out ca.pem
  openssl req -new -newkey rsa:2048 -nodes -subj /CN=localhost \
    -keyout key.pem -out localhost.csr
  printf '%s\n' 'subjectAltName=DNS:localhost' 'basicConstraints=critical,CA:FALSE' \
    'extendedKeyUsage=serverAuth' > localhost.ext
  openssl x509 -req -in localhost.csr -CA ca.pem -CAkey ca-key.pem \
    -CAcreateserial -days 1 -extfile localhost.ext -out cert.pem
  bootstrap=$(openssl rand -hex 32)
  cat > server.toml <<TOML
listen = "127.0.0.1:$trial_port"
health_port = $health_port
database_url = "sqlite://azami.db?mode=rwc"
tls_cert = "$PWD/cert.pem"
tls_key = "$PWD/key.pem"
tls_ca = "$PWD/ca.pem"
[enrollment_admin]
runtime_directory = "$PWD/admin"
https_origin = "https://localhost:$trial_port"
bootstrap_sha256 = "$bootstrap"
TOML
  azami server start --config server.toml
)
```

<a id="enroll-and-start-a-worker"></a>

### Register and start a Worker

In the requesting terminal, change to `azami-preview`, select an isolated
configuration and data directory, and import the trial certificate. Use
the following environment in every trial terminal, including the approval,
Herdr and Worker terminals. Keep any previous launch environment for rollback.

```sh
unset AZAMI_TOKEN HERDR_SOCKET_PATH
export XDG_CONFIG_HOME="$PWD/config" XDG_DATA_HOME="$PWD/data"
export HERDR_SESSION=azami-preview
export AZAMI_SERVER_URL="$(cat origin)"
```

In the requesting terminal, register the Operator.

```sh
azami server check-ready --config server.toml &&
  azami server trust-export "$AZAMI_SERVER_URL" --config server.toml > trust.json &&
  azami worker trust-import trust.json &&
  azami login "$AZAMI_SERVER_URL"
```

From a second terminal in the same directory, run
`azami server admin approve --config server.toml`. Enter the request code,
review the effects, enter the phrase displayed by the requester, and
confirm. After the requester finishes, check that the effective origin and
credential source match this trial before making an authenticated read:

```sh
azami --json config explain | jq -e --arg origin "$AZAMI_SERVER_URL/" '
  .result as $r | $r.settings.server_url.value == $origin and
  ($r.credential_source == "keyring" or $r.credential_source == "protected_file")
' &&
  azami --json team list --operator </dev/null
```

Now run `azami worker join "$AZAMI_SERVER_URL" --code` in the requesting
terminal. Export the same configuration, data and origin in the second
terminal and run `azami approve "$AZAMI_SERVER_URL"` to approve this
Worker-only request. After registration, run `azami setup` in the requester.

Select the Codex skills and receipt hooks and the Herdr plugin. Leave the
Worker service unselected for this trial. At the Server URL prompt, type
`-` and press Enter to skip registration. In a separate trial terminal,
start `herdr --session "$HERDR_SESSION"` with the same profile environment
and leave it open. Then start the Worker in the requesting terminal
using that Herdr session's socket.

```sh
herdr_socket=$(herdr status server --json | jq -er 'select(.running) | .socket') &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker start
```

When it reports `Worker connected and running.`, open a new terminal in
`azami-preview` for the remaining steps. Apply the trial environment there
as well so the workspace commands reach the same Herdr session.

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
- To move beyond the local trial, see [Server deployment](operations/server.md).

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

On Apple silicon macOS, install with `brew install miraius-llc/tap/azami`.
Check the installed version with `azami --version`.

### Use mise on Linux

On x86-64 GNU Linux, install [mise](https://mise.jdx.dev/installing-mise.html)
2026.12.11 or later and
[activate it in your shell](https://mise.jdx.dev/getting-started.html#activate-mise).
Replace the example version with the published Azami version used by your
deployment:

```sh
mise use --global github:Miraius-LLC/azami@0.0.2
```

Open a new shell and check that it resolves the mise-installed executable
and the version you selected:

```sh
command -v azami
azami --version
```

Run Herdr from a shell with the same mise configuration so that its panes and
hooks can find `azami`. To update, run
`mise use --global github:Miraius-LLC/azami@<version>` with the new version,
then check the path and version again.

This installation path was verified on x86-64 GNU Linux with mise 2026.12.11.
Published archives include GitHub artifact attestations starting with v0.0.2.
