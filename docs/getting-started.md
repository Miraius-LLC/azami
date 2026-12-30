# Getting started

## Start with the CLI

1. [Install Azami](#install-azami). Use matching Server, Worker, and CLI builds.
2. [Register with an existing HTTPS server](#register-with-a-live-approval-code)
   or [try a local SQLite server](#try-a-local-sqlite-server). In `azami setup`,
   choose your agent’s skills and, on macOS or Linux, its receipt hooks. Windows setup skips receipt hooks.
3. [Open Codex for seating](#open-codex-for-seating). Check the Worker with
   `azami node show`. In the intended agent window, run `azami --json pane list`
   and look for a row with `is_self: true` and a `seating.status` of `ready`.
4. To join an existing Team, ask its coordinator to seat your agent. On
   macOS or Linux, follow [Create a Team and finish a Task](#create-a-team-and-finish-a-task)
   to start your first Team. For Windows, follow the
   [installed Windows Worker walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).

## Register with a live approval code

Ask the HTTPS Server administrator for its verified origin, including any
nondefault port. The Server administrator approves the Node. If you are replacing
an older deployment, follow the [cutover guide](operations/upgrade-v0-0-3.md).

If the Server uses a private CA, obtain the public CA certificate from the
Server administrator through a trusted channel and add it to the operating
system’s trusted roots for the account that runs Azami. If the Worker runs
under a different account or on another machine, make the CA trusted there
too.

1. Run `azami node add https://server.example:8443` in the account that will run
   the Worker. Use your Server's verified HTTPS origin.
2. Ask the Server administrator to run
   `azami server node add --config server.toml` on the Server host.
   Enter the request code and review the origin, the self-reported machine
   name, and the effects. Type `y` or `Y` only for a registration you started on
   the intended machine.
3. The registration command configures the Worker to start at login. On Linux,
   see [resume a partial registration](worker-service-linux.md#resume-a-partial-registration)
   if registration succeeds and service setup reports an error. Run
   `azami setup` to install local agent integrations. Check the Worker service
   with `azami node show`. On macOS and Linux, [start a Team](#create-a-team-and-finish-a-task)
   once the Worker and window are ready. On Windows, follow the
   [installed Worker walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).
   For a missing pane or stalled delivery, see
   [Check a stalled Worker or missing delivery](worker-service.md#check-a-stalled-worker-or-missing-delivery).

Run the same command to resume an interrupted request. If the Server
rejects the saved credential, `yes` in the requesting terminal starts a
new request. Use `azami node add SERVER --replace` to request replacement
of the credential for the same Node. Both requests need administrator
approval. To switch Servers, use
`azami node delete`, update or clear any conflicting Server URL setting,
and run `azami node add SERVER` for the new origin. Setup shows the
registration command when needed.

To name the Worker before or after enrollment, see
[Set a Worker display name](configuration.md#set-a-worker-display-name).

## Start the Worker at sign-in on Windows

[Register with the Server](#register-with-a-live-approval-code) from the Windows
account that will run the Worker. Stop any foreground Worker with Ctrl+C
before installing the login task. The task starts the Worker at each
interactive sign-in. Keep the executable at its recorded path.
The default working directory is your Windows user profile.
Use Windows 11 24H2 or later for startup without a terminal window. Check
diagnostics in the Worker log shown by `azami node show`. The interactive
sign-in walkthrough still needs verification on Windows.
For a separate Worker deployment file, pass its path with
`azami node add SERVER --config <file>`.

Status shows the Task Scheduler login task state. The Worker PID and
connection state come from the live Worker in the same Windows logon. When
checking from SSH, a running task can be visible even if the Worker PID and
connection cannot be verified. Run `azami node show` in the interactive
Windows session and check for `Connected` beside the Worker PID. If the
task is running but the Worker is disconnected, check the printed log and
the Server origin. After [opening Codex](#open-codex-for-seating), check that
the intended window appears ready in `azami --json pane list` from that
window before asking a coordinator to seat it.

```powershell
azami worker restart
```

Restart stops the running Worker and starts it again. `azami worker stop`
stops it while retaining login startup and enrollment. `azami node delete`
removes login startup and the saved local Node credential.

## Try a local SQLite server

Use a disposable Linux or macOS user account or VM. Registration configures
a login service for that OS account, even with an isolated configuration
directory. Check `azami node show` before starting.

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
  cd -P azami-preview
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
configuration and data directory. Use the trial CA for these processes with
`SSL_CERT_FILE`. This leaves the OS trust store alone. Enrollment requires
HTTPS even when the Server listens on loopback. Use the following environment
in every trial terminal, including the approval and Worker terminals. Keep any previous launch environment for rollback.

```sh
cd -P /path/to/azami-preview
unset HERDR_SOCKET_PATH SSL_CERT_DIR
export SSL_CERT_FILE="$PWD/ca.pem"
export XDG_CONFIG_HOME="$PWD/config" XDG_DATA_HOME="$PWD/data"
export AZAMI_SERVER_URL="$(cat origin)"
```

In the requesting terminal, register the Node.

```sh
azami server show --config server.toml &&
  azami node add "$AZAMI_SERVER_URL"
```

From a second terminal in the same directory, run
`azami server node add --config server.toml` and follow the
[approval steps](#register-with-a-live-approval-code).

If setup rejects skills because `CLAUDE_CONFIG_DIR` is set or `CODEX_HOME` points to a missing directory, unset that override to use the default location and rerun `azami setup`.

Run `azami setup` and select the skills and hooks for your agent. Stop the managed Worker before
starting the foreground Worker, which inherits the trial CA:

```sh
azami worker stop
azami worker start
```

Leave it running. Carry the same profile and trust variables into the
agent terminals. If registration reports a TLS error, compare the URL in
`origin` with the certificate's hostname and check that `SSL_CERT_FILE`
points to this trial's `ca.pem`. The login service uses the OS trust store.
For the local trial, use the foreground Worker with the trial CA.

## Open Codex for seating

Use an authenticated Codex CLI. Seating requires a connected, enrolled Worker.

- On macOS and Linux, use an ordinary terminal or Herdr.
- On Windows, open Codex in the Herdr session used by the enrolled Worker.
  Without Herdr, a Windows Codex window cannot take a Member seat or receive
  Tasks in v0.0.3. See [Windows Worker setup](#start-the-worker-at-sign-in-on-windows).

In the working directory, run:

```sh
azami agent create codex
```

On macOS and Linux, eligible Codex windows can appear ready and receive the
first Task before a human prompt. With a registered terminal adapter, you
can open Codex before starting the Worker. Check readiness in `azami pane list`
and use `azami task list` and `azami task write` from the seated conversation.

For a Codex window you open yourself and seat as a Member, consider setting
`hide_rate_limit_model_nudge = true` under `[notice]` in `~/.codex/config.toml`
to avoid a model-switch prompt near a usage limit that can cover the input box
and wait for your response. On macOS and Linux, `azami agent create codex`
supplies this default, honors explicit `-c` overrides, and leaves your file unchanged.

To return to an earlier seated Codex conversation on macOS or Linux, see
[Resume managed Codex](seated-run-commands.md#resume-managed-codex-in-another-window).

For Windows manual Task pickup, see the
[Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).

## Create a Team and finish a Task

On Linux or macOS, [open Codex for seating](#open-codex-for-seating) in
two terminals in the same working directory, one for the lead and one
for the reviewer. From the lead conversation, ask Codex to run
`azami --json pane list`. Check that both windows have `seating.status` set
to `ready`. Use the window label to find the reviewer's `target_id`.

From the verified, unseated lead window, run the following. Replace
`REVIEWER_WINDOW` with the reviewer's eligible `target_id` from the list.
An eligible Codex window can be added before its conversation starts.
A [unique pane label](../plugins/herdr/README.md) also works. If exactly one
window is eligible, `azami member add --new-role reviewer` can omit the window.

```sh
azami team create first-review
azami member add --new-role 'reviewer@REVIEWER_WINDOW'
azami --json task create reviewer \
  --summary 'Calculate 2 + 2. Report the sum.'
```

Azami seats the current window as `lead` and creates a Formation with that
one Role. To start with predefined Roles, see the
[Formation file guide](formation-file.md).

Keep the `result.task_id` from the final command. If the reviewer's Herdr
Codex window has no conversation yet, the Task body can start one as soon as
Herdr reports the window idle. Answer any confirmation in the reviewer's window
to let delivery proceed. See [Herdr seating and first delivery](../plugins/herdr/README.md#create-a-team).
If a seated reviewer does not see the Task, have them check `azami task list`.
In the reviewer seat, write the Result, replacing `TASK_ID` with the returned ID:

```sh
printf '%s\n' '2 + 2 = 4.' | azami task write TASK_ID --kind result
```

From the lead seat, read the Result and close the Task once you have
checked the Result:

```sh
azami task read TASK_ID
azami task close TASK_ID
```

## Uninstall Azami

Exit the agent sessions and stop any foreground Worker with Ctrl+C. In the same account, run these commands in order:

1. `azami node delete` to remove the login service and local registration.
2. `azami hooks uninstall` to remove Azami’s receipt hooks. On Windows this only removes any old Azami hooks.
3. `azami skills uninstall` to remove the installed role guides.

The Node stays active on the Server. To revoke it, run
`azami server node list --config server.toml` on the Server host to find its ID,
then `azami server node delete NODE --config server.toml`.

If you installed Azami with mise, use
`mise unuse --global github:Miraius-LLC/azami` to remove the global request
and prune unused versions. Running `mise uninstall` alone leaves the request
in place, so mise can still report Azami as missing. For other package managers,
remove Azami through its original installation channel. For a manual archive,
remove the extracted directory and its entry on `PATH`. For a local trial, stop
the Server when finished. The Ledger stays in `azami-preview/`.

## Install Azami

The release channels are Homebrew on Apple silicon macOS, mise on x86-64 GNU Linux, and WinGet on Windows x64 once the package is listed. Use a matching source build while a release package is unavailable.

This guide uses v0.0.3 features, including setup and approval-code
registration. If your installation channel has an older version, use its
versioned guide or build a compatible development revision.
[Getting started with v0.0.2](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/getting-started.md)
covers the prior release. For an existing deployment, follow the
[v0.0.3 upgrade guide](operations/upgrade-v0-0-3.md).

For a manual installation, follow the
[release archive verification steps](release.md#release-assets). Keep the
extracted directory at a stable path if the Worker starts at login.
On Linux, see [manual archive replacement](worker-service-linux.md#replace-a-manual-installation)
before updating it.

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
[activate it in your shell](https://mise.jdx.dev/shell-setup.html).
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

Use [mise's global link](https://mise.jdx.dev/ide-integration.html)
for your first Worker registration and setup. A plain `azami` invocation can
save a version-specific path, so the login service can keep starting the old
Worker after a mise update.

```sh
AZAMI="$HOME/.local/share/mise/installs/github-miraius-llc-azami/global/azami"
"$AZAMI" node add https://server.example:8443
"$AZAMI" setup
```

Follow the [approval-code steps](#register-with-a-live-approval-code) during
`node add`. If you use Herdr, launch it from a shell with the same mise
configuration so its panes and hooks can find `azami`.

To update, set `AZAMI_VERSION` to the new version used by your deployment.
In a new shell, set `AZAMI` to the global link as shown above.

```sh
mise use --global "github:Miraius-LLC/azami@${AZAMI_VERSION:?Set AZAMI_VERSION to the deployment version}"
"$AZAMI" worker restart
azami node show --json
```

Check `result.running_build` for the running Worker's version and commit.

If the login service uses a version-specific path, keep the old package installed.
Run `node delete` and then `hooks uninstall` with that old Azami executable.
Register and run setup again using the global link above.

This installation path was verified on x86-64 GNU Linux with mise 2026.12.11.
Published archives include GitHub artifact attestations starting with v0.0.2.
