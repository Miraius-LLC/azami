# Getting started

## Start with the CLI

1. [Install Azami](#install-azami). Use matching Server, Worker, and CLI builds.
2. Use an existing HTTPS Server, [set up your own deployment](operations/server.md),
   or [try a local SQLite Server](#try-a-local-sqlite-server) on macOS or Linux.
   A Windows client uses an existing HTTPS Server.
3. Install and sign in to the Codex CLI for this walkthrough. On Windows,
   also put native Herdr on PATH. [Register this computer](#register-with-a-live-approval-code)
   and run `azami setup` to choose agent integrations. On Windows, also run
   `azami plugin install herdr`, then `azami worker restart` if the Worker is
   already running. The local SQLite walkthrough covers registration and setup.
4. [Open Codex for seating](#open-codex-for-seating). In the conversation,
   ask Codex to run `azami --json pane list` to check available seating targets.
5. To join a Team, ask its coordinator to give your conversation a seat.
   To make a Team and read your first Result, follow the
   [CLI walkthrough](#create-a-team-and-finish-a-task) on macOS or Linux or
   the [Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).

## Install Azami

Choose [Homebrew](#use-homebrew) on Apple silicon macOS,
[mise](#use-mise-on-linux) on x86-64 GNU Linux, or the
[release ZIP](#use-a-release-zip-on-windows) on Windows x64. Use a matching
[source build](#build-from-source) while a release package is unavailable.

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

On Windows, use the [native Windows toolchain](development.md#verify-on-native-windows).
From the checkout root in PowerShell:

```powershell
cargo build --locked --package azami
$env:Path = "$(Join-Path (Get-Location) 'target\debug');$env:Path"
Get-Command azami
azami --version
```

Use that same absolute build directory on PATH in every terminal
and agent window. Compare the full commit shown by
`azami --version` when matching development builds.

### Use Homebrew

On Apple silicon macOS, install with `brew install miraius-llc/tap/azami`.
Check the installed version with `azami --version`. If the Worker will start
at login, see [registering a Homebrew Worker](worker-service.md#install-and-inspect)
for a stable executable path.

### Use a release ZIP on Windows

For a published Windows x64 build, download
`azami-x86_64-pc-windows-msvc.zip` and its checksum from the matching
[release](https://github.com/Miraius-LLC/azami/releases). Follow the
[archive verification instructions](release.md#release-assets), extract the
ZIP into a stable location, and add the directory containing `azami.exe` to
your user PATH. In a new PowerShell window, check:

```powershell
Get-Command azami
azami --version
```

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
for your first Worker registration and setup. If you changed mise's data
directory, adjust the example path. A plain `azami` invocation can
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
   `azami server node add --config server.toml` as the Server account, using
   the actual deployment file. Share the code shown on the requesting computer.
   The administrator enters it, verifies the origin and machine name, and
   confirms the request. Leave the requesting terminal open for confirmation.
3. The registration command configures the Worker to start at login. On Linux,
   see [resume a partial registration](worker-service-linux.md#resume-a-partial-registration)
   if registration succeeds and service setup reports an error. Run
   `azami setup` in the Worker account to choose agent skills and, on macOS
   or Linux, receipt hooks. Check the Worker service with `azami node show`,
   then [open Codex for seating](#open-codex-for-seating). For a
   missing window or a stalled delivery, see
   [Check a stalled Worker or missing delivery](worker-service.md#check-a-stalled-worker-or-missing-delivery).

Run the same command to resume an interrupted request or finish local
service setup after approval. If Azami reports
that the saved registration was rejected and directs you to `azami node delete`,
remove that local registration before running `azami node add SERVER` again.
Use `azami node add SERVER --replace` to request replacement of a credential
for the same Node. New requests and replacements need administrator approval.
To switch Servers, use
`azami node delete`, update or clear any conflicting Server URL setting,
and run `azami node add SERVER` for the new origin. Setup shows the
registration command when needed.

To name the Worker before or after enrollment, see
[Set a Worker display name](configuration.md#set-a-worker-display-name).

## Start the Worker at sign-in on Windows

[Register with the Server](#register-with-a-live-approval-code) from the Windows
account that will run the Worker. Stop any foreground Worker with Ctrl+C
before registering. Registration creates a task that starts the Worker at each
interactive sign-in. Keep the executable at its recorded path.
The default working directory is your Windows user profile.
On Windows 11 24H2 and later, the Worker is configured to start without a
terminal window. After signing in, check the Worker status and log path with
`azami node show`.
The task runs the Worker at normal priority. A task registered by an earlier
build keeps its lower priority until `azami worker restart` updates it once.
For a separate Worker deployment file, use
`azami node add SERVER --config WORKER-CONFIG` with its path in place of
`WORKER-CONFIG`. Quote the path if it contains spaces.

Status shows the Task Scheduler login task state. The Worker PID and
connection state come from the live Worker in the same Windows logon. When
checking from SSH, a running task can be visible even if the Worker PID and
connection cannot be verified. Run `azami node show` in the interactive
Windows session and check for `Connected` beside the Worker PID. If the
task is running but the Worker is disconnected, check the log file at the printed path and the
Server origin. After [opening Codex](#open-codex-for-seating), run `azami --json pane list` from
that window. Check that it appears in `result.targets` with `"is_self": true`
before asking a coordinator to seat it.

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
you have never used for Azami in this OS account. Stored credentials are
keyed by origin, including the port. Choose a separate free
port for the local health check and set both ports in the Server terminal.
For example, if 8443 and 8444 are free:

```sh
trial_port=8443
health_port=8444
```

### Start a local server

Use OpenSSL with support for `openssl req -addext`. Create a private runtime
directory and a localhost certificate, then leave the Server running in this terminal.

```sh
(
  set -e
  umask 077
  unset AZAMI_DATABASE_URL AZAMI_LISTEN AZAMI_HEALTH_PORT AZAMI_TLS_CERT AZAMI_TLS_KEY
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
in every trial terminal, including the approval and Worker terminals.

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

If readiness has not been reached, check the Server terminal and repeat
when the Server is ready. From a second terminal in the same directory, run
`azami server node add --config server.toml` and follow the
[approval steps](#register-with-a-live-approval-code).

Run `azami setup` in the requesting terminal and select the skills and hooks
for your agent. If setup rejects skills because
`CLAUDE_CONFIG_DIR` is set or `CODEX_HOME` points to a missing directory,
fix the override or unset it to use the disposable account’s default location.

For an Antigravity trial, make a bundle with both the system certificates
and the trial CA. The foreground Worker passes this environment to the
Antigravity delivery process. Use your distribution's PEM CA bundle on
other Linux distributions.

```sh
system_ca=/etc/ssl/cert.pem                    # macOS
# system_ca=/etc/ssl/certs/ca-certificates.crt  # Debian and Ubuntu
{ cat "$system_ca" && printf '\n' && cat "$PWD/ca.pem"; } > "$PWD/agy-ca.pem" &&
  export SSL_CERT_FILE="$PWD/agy-ca.pem"
```

Repeat the export in both the foreground Worker and Antigravity terminals
before starting them. For other agents, keep the trial CA setting above.

Stop the managed Worker before starting the foreground Worker:

```sh
azami worker stop
azami worker start
```

Leave it running. Carry the same profile and trust variables into the
agent terminals. If registration reports a TLS error, compare the URL in
`origin` with the certificate's hostname and check that `SSL_CERT_FILE`
includes this trial's CA. The login service uses the OS trust store.

## Open Codex for seating

Use a signed-in Codex CLI. Seating requires a connected, enrolled Worker.

- On macOS and Linux, use an ordinary terminal or Herdr.
- On Windows, open Codex in the Herdr session used by the enrolled Worker.
  Run the command below without extra Codex arguments. Without Herdr, a
  Windows Codex window cannot take a Member seat or receive Tasks in v0.0.3.
  See [Windows Worker setup](#start-the-worker-at-sign-in-on-windows).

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
supplies this default, honors
explicit `-c` overrides passed after `--`, and leaves your file unchanged.
For a named profile, [open Codex directly](architecture/agent-and-shell-integration.md#start-codex-with-a-dedicated-app-server).

Open each agent in its own window to give it a seat. On macOS and Linux, Azami
refuses commands from another Codex or Claude Code that runs inside a Codex
window opened with `azami agent create codex`. It cannot recognize these, so
their commands can use the seat of the window around them:

- A `codex exec` that runs inside a seated Claude Code window.
- Another agent inside a Codex that you opened without `azami agent create codex`.

After you update Azami, reopen Codex windows that you opened with an earlier
version to apply the check to them.

To return to an earlier seated Codex conversation on macOS or Linux, see
[Resume managed Codex](seated-run-commands.md#resume-managed-codex-in-another-window).

For Windows manual Task pickup, follow the
[Windows walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).
It uses an enrolled Windows Worker and a coordinator window on macOS or Linux.

### Let sandboxed Codex run Azami

Codex runs commands in a sandbox unless you chose full access. Azami
commands need to run outside it to reach the Worker and the server. Add these
rules to `~/.codex/rules/default.rules`, or to the `rules` directory of your
`CODEX_HOME`, then restart Codex:

```python
prefix_rule(pattern=["azami"], decision="allow")
prefix_rule(pattern=["printf"], decision="allow")
```

Every Codex conversation that uses this directory can then run both commands
outside the sandbox without asking. The second rule is for reports
and Messages, whose text Azami reads from standard input. Pipe the text
with `printf`, in one pair of single quotes:

```sh
printf '%s\n' 'Outcome: done.
Checks: 12 passed.' | azami task write TASK -k result
```

Inside the text, write each `'` as `'"'"'`. Other characters, including line
breaks and `$`, need no change.

Codex applies the rules only to plain commands and pipes. With a heredoc, a
redirection such as `</dev/null`, or a variable, the command stays in the
sandbox, where Azami cannot identify the window, or Codex asks each time.
Codex already starts commands with empty input, so omit `</dev/null`.

## Open Antigravity CLI for seating

On macOS or Linux, use a signed-in Antigravity CLI (`agy`) and a connected,
enrolled Worker.

Trust the working folder in Antigravity before seating its window. A window
whose workspace trust is supplied only through `--settings` is outside this
delivery flow.

1. Run `azami setup --agent agy`. Approve the shared server and the
   silent title callback, which includes the delivery hooks. Setup
   preserves your status line. To use delivery with an existing custom
   title, back up `~/.gemini/antigravity-cli/settings.json`, remove its
   `title` key, and run setup again. If you saved only the shared server
   setting, rerun setup and select the title callback and delivery hook
   option. If only the delivery hook is missing, run
   `azami hooks install --agent agy`.
2. Close the old Antigravity window and open `agy` again. Use `/resume`
   to select an existing conversation, or seat the new window before sending
   your first prompt. Azami waits for the first conversation before trying
   to deliver work to the seat.
3. Use `azami config show` to check `agy.shared_server` and look for
   `configured` on `agy.title`. Check that the window appears in
   `azami --json pane list` before seating it. Open an attached window
   if the pane list reports that the shared server is disconnected.
4. To stop using Azami with Antigravity only, close its windows. Remove
   Azami's `azami-delivery-receipt` entry from `~/.gemini/config/hooks.json`
   if it is unchanged. In `~/.gemini/antigravity-cli/settings.json`, remove
   the unchanged `title` and `sharedServer` entries that setup added.
   To remove all Azami receipt hooks, including those for Claude Code
   and Codex, and unchanged Azami-managed Antigravity settings, run
   `azami hooks uninstall`.

Tasks and Messages wait while the window is working. If it still looks
busy a minute after its last update, and that update showed no approval
prompt, Azami asks the shared server whether a turn is active.
`quota_exhausted` in Team status means that the idle window's current model has
no quota left. The seat still receives work.

Azami refuses commands from a Claude Code or Codex that runs inside an
Antigravity window unless that agent has its own seat.

If three notices of a Task go unanswered in one window, Azami stops offering
the Task there and tells the coordinator. Check that the delivery hook is
installed, then create the Task again or move the seat to another window.

To continue a seated conversation in another window, close the original
window and resume the conversation in the new one. The seat follows once the
Worker verifies that the original agent ended.

Review Azami commands in Antigravity's approval prompt. To reduce repeated
prompts, use Antigravity's `/permissions` to allow only the specific
commands you intend to approve. Antigravity applies Deny and Ask before
Allow, and Azami verifies your seat separately. Manage these rules in
[Antigravity's permission settings](https://antigravity.google/docs/permissions/?tab=cli#cli-fine-grained-permissions).

The Antigravity shared server can stay running after all its windows close.
In local trials the server alone used about 775 MiB of resident memory
after notice traffic. Run `agy server stop` when you no longer need it.
With more windows, sharing can use less total memory than running the same
number independently. In one four-window trial, the server and receivers
used 2,386 MiB of summed resident memory, compared with 3,161–3,814 MiB
for standalone windows. The two- and three-window totals fell within the
standalone range.

## Create a Team and finish a Task

On Linux or macOS, [open Codex for seating](#open-codex-for-seating) for
the lead. Ask Codex to run `azami --json pane list` and note the targets
with `seating.status: ready`. Open Codex for the reviewer in a second
terminal in the same working directory. Run the same list again from the
lead conversation and use the newly ready `target_id` for the reviewer.

From the verified, unseated lead window, run the following. Replace
`REVIEWER_WINDOW` with the reviewer's eligible `target_id` from the list.
An eligible Codex window can be added before its conversation starts.
A [unique pane label](../plugins/herdr/README.md) also works. If exactly one
window is eligible, `azami member add --new-role reviewer` can omit the window.

```sh
azami team create first-review &&
  azami member add --new-role 'reviewer@REVIEWER_WINDOW' &&
  azami --json task create reviewer \
    --summary 'Calculate 2 + 2. Report the sum.' </dev/null
```

Azami seats the current window as `lead` and creates a Formation with that
one Role. To start with predefined Roles, see the
[Formation file guide](formation-file.md).

Keep the `result.task_id` from the final command. If the reviewer's Herdr
Codex window has no conversation yet, the Task body can start one as soon as
Herdr reports the window idle. Answer any confirmation in the reviewer's window
to let delivery proceed. See [Herdr seating and first delivery](../plugins/herdr/README.md#create-a-team).
If the reviewer does not see the Task, ask them to run `azami task list` in their
seated conversation. Use the existing Task ID to check its status.
In the reviewer seat, write the Result, replacing `TASK_ID` with the returned ID:

```sh
printf '%s\n' '2 + 2 = 4.' | azami task write TASK_ID --kind result
```

From the lead seat, read the Result. If it has not arrived, wait for the
reviewer to report and read the same Task again. See [Task wait](task-wait.md)
for waiting without delivery to the current conversation.

```sh
azami task read TASK_ID
```

After checking the Result, close the Task and then close the Team from the
lead seat:

```sh
azami task close TASK_ID &&
  azami team close first-review
```

If Azami reports work or input that still needs attention, follow the
[closure and recovery instructions](seated-run-commands.md#close-and-recover).

## Uninstall Azami

Exit the agent sessions and stop any foreground Worker with Ctrl+C. In the same account, run these commands in order:

1. `azami node delete` to remove the login service and local registration.
2. `azami hooks uninstall` to remove Azami’s receipt hooks. On Windows this only removes any old Azami hooks.
3. `azami skills uninstall` to remove the installed role guides.
4. If you enabled the Herdr integration, `azami plugin uninstall herdr` to
   remove its registration and skill.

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
