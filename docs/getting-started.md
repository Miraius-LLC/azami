# Getting started

## Start with the CLI

1. [Install Azami](#install-azami). Use matching Server, Worker, and CLI builds.
2. [Register with an existing HTTPS server](#register-with-a-live-approval-code)
   or [try a local SQLite server](#try-a-local-sqlite-server). In `azami setup`,
   choose the skills and receipt hooks for your agent. Leave the Herdr
   plugin unselected to run without it.
3. For a managed Worker, run `azami worker status`. If you enrolled as an
   Operator, run `azami team list --operator` from your Operator terminal to
   check the Server connection.
4. If you are joining an existing Team, ask its coordinator to seat your
   agent. For the first Team in the Herdr walkthrough, follow the seating
   steps below. Once seated, run `azami member show` and `azami task list`
   from the agent pane.

Use the [Herdr plugin walkthrough](../plugins/herdr/README.md) to seat two
Codex panes and exchange a Task and Result.

## Register with a live approval code

Use an HTTPS server that supports code enrollment. Ask its administrator
for the verified origin, including any nondefault port, and arrange for
an Operator to approve your request.

If the server uses a private CA, follow the
[export and import procedure](operations/server.md#provision-private-ca-trust)
before setup. Use the same verified origin on both terminals.

1. Clear any inherited `AZAMI_TOKEN` in the requesting terminal so an
   Operator login can select the newly enrolled credential. Run `azami setup`
   and select your agent's skills and receipt hooks and the Worker service,
   then review and apply.
   At registration, enter the verified HTTPS origin and choose Worker.
   Choose Operator and Worker if this account also needs Operator access.
2. On the approving terminal, use the deployment Operator token for that
   origin. Its SHA-256 digest must match the Server's `client_token_sha256`.
   If the deployment token is unavailable to the CLI, set
   `operator_token_file` to the protected file containing it. Use the verified
   origin from the requesting terminal for both `AZAMI_SERVER_URL` and the
   `azami approve` argument.

   ```sh
   verified_origin=https://server.example:8443
   AZAMI_SERVER_URL="$verified_origin" AZAMI_TOKEN="$(cat "$operator_token_file")" \
     azami approve "$verified_origin"
   ```

   An enrolled Client credential can manage Teams. Approval uses the
   deployment Operator token.
   Enter the request code, review the origin and effects, and enter the
   verification phrase from the requesting terminal's live screen. Confirm
   approval and wait for registration to finish on the requesting terminal.
3. Check the Worker service with `azami worker status`. Check the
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

## Start a Team with Herdr

Follow the [Herdr walkthrough](../plugins/herdr/README.md#seat-the-panes)
to seat panes, create a Team and send the first Task.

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

Use that same absolute `target/debug` directory on PATH in every terminal
and agent window. Compare the full commit shown by
`azami --version` when matching development builds.

### Use Homebrew

On Apple silicon macOS, install with `brew install miraius-llc/tap/azami`.
Check the installed version with `azami --version`.

### Use mise on Linux

On x86-64 GNU Linux, install [mise](https://mise.jdx.dev/installing-mise.html)
2026.12.11 or later and
[activate it in your shell](https://mise.jdx.dev/getting-started.html#activate-mise).
Set `AZAMI_VERSION` to the published version used by your deployment.
This walkthrough requires v0.0.3 or later. Use
[Build from source](#build-from-source) if your deployment uses a
development build or the required release is unavailable.

```sh
mise use --global "github:Miraius-LLC/azami@${AZAMI_VERSION:?Set AZAMI_VERSION to the deployment version}"
```

Open a new shell and check that it resolves the mise-installed executable
and the version you selected:

```sh
command -v azami
azami --version
```

If you use Herdr, launch it from a shell with the same mise configuration so its
panes and hooks can find `azami`. To update, run
`mise use --global github:Miraius-LLC/azami@<version>` with the new version,
then check the path and version again.

This installation path was verified on x86-64 GNU Linux with mise 2026.12.11.
Published archives include GitHub artifact attestations starting with v0.0.2.
