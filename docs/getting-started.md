# Getting started

Install Azami, start a local SQLite server, enroll a Worker, and seat a
coordinator and another Member in a Formation Team.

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

This guide uses the v0.0.3 command forms after the Stage 1 Team CLI
cutover. The published v0.0.2 binary uses different commands: use the
[v0.0.2 getting-started guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/getting-started.md)
with that binary. Move an existing deployment to v0.0.3 with matching builds
and a fresh Ledger. Follow the [coordinated cutover](operations/upgrade-v0-0-3.md)
before changing binaries or Formation files.

To try these instructions before v0.0.3 is published, use a `develop`
source build containing the Stage 1 cutover as described below.
`0.0.3-dev` alone does not identify its syntax: check the embedded commit and
`azami team create --help`, `azami task write --help`, and `azami help setup`. Installing the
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
remains hidden and the prose prompt is suppressed. The pairing and revoke
commands also hide Operator tokens entered at a terminal.

If this Worker is already enrolled, join asks before replacing its
registration. Use `azami worker recover SERVER` to keep the current Node.
See [Worker enrollment replacement](conventions/cli.md#setup-and-remote-access)
for unattended replacement and how to retire the previous Node.

Ctrl+C, SIGTERM and SIGHUP also stop join while it waits for the server after
Enter. An interrupted join or an unknown result can leave a completed server
registration without a saved credential. Follow the
[enrollment recovery guidance](conventions/cli.md#setup-and-remote-access)
before attempting another join. Terminal restoration is best effort when the terminal has
disappeared and is impossible after SIGKILL.

If join reports `worker_credential_save_failed` or `worker_origin_save_failed`, follow
[Worker enrollment recovery](conventions/cli.md#setup-and-remote-access).

Start the Worker in the foreground. With a running Herdr session, use its
socket so the Worker observes the intended panes. If you use several Herdr
sessions, select the one containing the panes you want to seat. In this
example, replace `main` with that session name. Omit `--session main` when
you intend to use Herdr’s default session.

```sh
herdr_socket=$(herdr --session main status server --json | jq -er 'select(.running) | .socket') &&
  test -S "$herdr_socket" &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker start
```

Keep this terminal open while the Worker is needed. It announces its initial
connection and retries interruptions automatically. Press Ctrl+C to stop.
See [Worker connection notices](operations/server.md#worker-connection-notices)
for display conditions, reconnection messages and shutdown behavior.

If no socket is found, check that Herdr is running and that you selected
the intended session. Confirm the server logs a Worker connection for
the Node ID that pairing printed. For another machine, use the
[direct HTTPS enrollment steps](operations/server.md#connect-a-worker-on-another-machine).

## Start the Worker automatically

After confirming foreground operation, choose your platform below. Finish
current work and press Ctrl+C in the foreground Worker terminal first;
do not run a foreground Worker alongside the service. Keep the same user,
HOME, XDG directories and enrollment. Keep the selected executable at a
stable absolute path across logins.

Keep using the selected `herdr_socket` for installation. When you run
`azami worker install` from a Herdr pane and it selects the default socket
implicitly, installation stops before registration if it cannot verify that
pane. Use the session-specific socket command above and pass the result as
`AZAMI_WORKER_PROVIDER_SOCKET`.

### macOS

In the terminal where you selected `herdr_socket` above, install and inspect:

```sh
test -S "$herdr_socket" &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker install
azami worker status
```

This starts one LaunchAgent now and at GUI login, not before login. The
socket is saved once; later logins, status and restart need no socket export.
Herdr is not started by Azami. If it starts later at the saved socket, the
Worker reconnects. A different socket requires uninstall and install again.

### Linux

In your logged-in session with a systemd user manager, use the same saved
socket from the foreground invocation:

```sh
test -S "$herdr_socket" &&
  AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker install
azami worker status
```

This installs and starts `azami-worker.service` in your user manager and
saves the socket; subsequent starts need no socket export. Without linger,
the user manager normally starts at login. With linger enabled it can start
at boot without login. Azami does not change linger; see
[the linger decision](worker-service-linux.md#linger-is-your-decision).
Herdr, agent windows and encrypted user storage may still need login.
Real Linux service acceptance is pending; the current checks use mock managers.

### Verify, stop and update either Worker service

Require an installed, running Worker with the intended saved socket and
running build. If `azami member show` cannot verify your pane, compare the
Herdr socket shown by `azami worker status` with the socket returned by
`herdr --session NAME status server --json` for the intended session. If the
sockets differ, finish current work, run `azami worker uninstall`, then
follow the install command above with the intended socket. Keep the same
deployment configuration. For a foreground Worker, compare its launch
settings and start it again with the intended socket if needed. If the
sockets match, interact with the agent once so Herdr can observe its
session. Then run `azami member show` again from the pane.

`azami worker status` distinguishes the selected executable
from the running version and prints log commands. Server connection remains
`unknown` in status: inspect those logs and `azami --json pane list --operator` from the
configured Operator terminal to confirm observations. Neither platform
respawns a crashed Worker automatically; inspect the cause before explicitly
running `azami worker restart`.

Keep the service running to continue this first setup. The update and removal
blocks below are for later maintenance, not steps to run now.

To restart the service on the same build, check that the selected Worker
executable matches the running server and CLI builds:

```sh
azami worker status
azami worker restart
azami worker status
```

To switch builds, follow the
[coordinated development replacement](operations/upgrade-v0-0-3.md#replace-a-development-build)
and check the candidate's Ledger reuse decision. To stop the managed
Worker and disable its automatic startup on either platform:

```sh
azami worker uninstall
azami worker status
```

Require no installed/loaded service and no PID before starting another
Worker. A timeout or conflict needs resolution first. Enrollment and logs
remain; reinstall with the recorded socket when you want automatic startup
again. See the [macOS guide](worker-service.md) and
[Linux guide](worker-service-linux.md) for logs, recovery and platform limits.

## Start the server automatically

The local SQLite server above runs only while its foreground process is
running. Registering that server with launchd or systemd through
`azami server install` is **not implemented**. For that setup, restart it
manually with its original configuration before starting clients.

For a persistent container deployment, follow the
[server container setup](operations/server.md#deploy-a-container)
for the database, TLS and configuration, or
[build a local image](operations/server.md#build-and-run-from-source).
Do not start a second server against the same Ledger. The repository's
Compose service uses `restart: unless-stopped`; the long-running
`docker run` example uses `--restart unless-stopped`. These resume the
container after Docker restarts while respecting a deliberate manual stop.
This changes the previous examples, which did not request automatic restart,
so an unattended server can return after a host reboot.

Login-free startup requires Docker Engine itself to start at boot, with
its database and mounted files available. A Docker Desktop installation
that starts only after login does not provide this guarantee. Restart policy
is not readiness: check `azami server check-ready` inside the container.
See [Docker's restart policy rules](https://docs.docker.com/engine/containers/start-containers-automatically/).

## Install agent skills

In your ordinary user terminal, install the bundled coordinator and Member
guides, then inspect them offline:

```sh
azami skills install
azami skills status
azami skills show coordinator
azami skills show member
```

Installation detects installed providers and puts both roles under
`~/.claude/skills/azami-coordinator` and `~/.claude/skills/azami-member`
for Claude Code, or `~/.agents/skills/azami-coordinator` and
`~/.agents/skills/azami-member` for Codex. If detection finds neither,
select the provider with `azami skills install --agent claude` or
`azami skills install --agent codex`. Custom provider homes or conflicting
local skills are refused; read the printed guidance rather than overwriting
them. Skills do not install hooks, enroll a Worker or grant Operator authority.

After seating the agents in the next section, explicitly invoke the matching
role in a fresh agent conversation:

| Role | Claude Code | Codex |
| --- | --- | --- |
| Seated coordinator assigning and reviewing work | `/azami-coordinator` | `$azami-coordinator` |
| Member carrying out a delivered Task | `/azami-member` | `$azami-member` |

Check that both roles appear in the intended provider's skill menu; status
alone does not prove discovery in that workspace. Confirm the seat with
`azami member show`. Reinvoke after compaction or lost context, or read
`azami skills show` again. Do not use either role as an unseated bootstrap agent.

After updating Azami, run `azami skills install` again, followed by
`azami skills status`, to update unchanged owned skills. Edited or foreign
files are preserved: keep your edits, or move the entire edited skill directory
to a backup location before installing the bundled replacement. Updates retain
previous directories under `~/.azami-skill-backups`.
Keep the skills installed for the next section. Later, to remove unchanged
owned skills from detected/previously installed providers:

```sh
azami skills uninstall
azami skills status
```

Removal retains backups and does not erase guidance already loaded in a
conversation; start a fresh conversation. See
[skill installation and recovery](architecture/agent-and-shell-integration.md#bundled-role-skills).

<a id="start-a-formation-run"></a>

## Create a Team

In the Operator terminal, provide the Client token and the server origin.
Use the same working directory as the server example.

```sh
export AZAMI_SERVER_URL=http://127.0.0.1:7420
export AZAMI_TOKEN="$(cat azami-preview/operator-token)"
azami --json pane list --operator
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
azami --json team create preview-review --operator --formation azami-preview/formation.toml \
  --seat 'lead=member-lead@review-pane' \
  --seat 'worker=assignee@work-pane' --command-id create-example-team-1
```

If create reports `seat_identity_pending`, complete one turn in the
agent pane, refresh `azami --json pane list --operator`, and retry once a binding
revision appears.

The result contains `result.team_id`. Keep it for status and subsequent
commands. From your Operator terminal, run `azami team show --operator --team TEAM_ID`.
In English output, confirm the new Team shows `active` and
`seated Roles 2`.

## Create, write, read, and close a Task

Run Member commands from the named agent's verified Herdr pane, not the
Operator terminal. Both agent sessions must use the same source-build PATH
and server origin as above. Use fresh command IDs for a new exercise; retain
the original IDs only when retrying the same intent. Give each session the returned Team ID and set
`team_id` to that exact value there; the placeholder below must be replaced.
No Operator token is needed in either agent session.

In `review-pane` (Member `member-lead`):

```sh
export AZAMI_SERVER_URL=http://127.0.0.1:7420
team_id='[REPLACE with result.team_id from team create]'
azami --json task create --team "$team_id" \
  --member assignee --summary 'Calculate 2 + 2. Report the sum and how you checked it. Do not edit files.' \
  --acceptance 'The Result states the correct sum and no files were changed.' \
  --command-id calculate-example-1
```

Include request details in `--summary`. On Unix, Task creation refuses input already available on stdin without waiting for more.
Keep the returned `result.task_id` exactly as printed. Do not create a
second Task to retrieve a lost result; follow uncertain-outcome recovery.
The Task is delivered to `work-pane` (Member `assignee`). In that pane, run
`azami member show` to verify the received Team and Member. If no seat is
found, ask the coordinator to seat the agent; if several appear, select the
matching seat explicitly. See [Member discovery](member-current.md). Then replace
both ID placeholders with the received IDs, read the scope, do the work,
and report through stdin. **Do not run the report example unchanged:**
replace the bracketed body with the actual result and checks.

```sh
export AZAMI_SERVER_URL=http://127.0.0.1:7420
team_id='[REPLACE with the received Team ID]'
task_id='[REPLACE with the received Task ID]'
azami task list --team "$team_id"
azami task write --team "$team_id" --task "$task_id" --kind result --command-id result-example-1 <<'AZAMI_REPORT'
[REPLACE with your actual result, checks, and remaining issues]
AZAMI_REPORT
```

Back in `review-pane`, set `task_id` to the ID returned by create. Read
and review the Result before closing the Task; if it is absent, wait and
read again, and if it does not meet acceptance, request progress or correction.

```sh
task_id='[REPLACE with result.task_id from task create]'
azami task read "$task_id" --team "$team_id"
```

Only after accepting the actual Result:

```sh
azami task close "$task_id" --team "$team_id" --command-id accept-example-1
```

See [Report body availability](conventions/cli.md#report-body-availability)
for retained report bodies. Historical v0.0.2 experiment records remain
unchanged and are not required to complete this exercise.

Each delivery is labeled `Azami Task` (`Azami の Task` in Japanese) and
starts with its Team, recipient Member, and
Task IDs, a result Report command that reads its body from standard
input, and a `task list` command. Use `task list` to read the recorded
allowed paths and acceptance criteria for that Task. Follow the
continuation shown by `task list` if the Task is on a later page.

If work no longer needs a Result Report, the Operator can run
`azami task cancel TASK_ID --operator --team TEAM_ID --reason "Work is no longer needed" --command-id cancel-example-1`.
The current coordinator uses the same command without `--operator` from its verified pane.
See [Delivery input recovery](conventions/cli.md#failure-codes-and-recovery) if an
unresolved Delivery blocks cancellation.

Use returned Task IDs unchanged, including existing `assignment:` IDs.
For script, JSON and Formation changes, follow the
[coordinated upgrade](operations/upgrade-v0-0-3.md#4-install-the-coordinated-candidate).

When all Tasks are closed or canceled, return to the Operator terminal
and use the immutable Team ID returned by team create to end the Team with
`azami team close --operator --team TEAM_ID --command-id close-example-1`. Stop the Worker and then the server with
Ctrl+C in their terminals if using foreground mode. For a managed Worker,
use `azami worker uninstall` to stop it and disable automatic startup. Unset `AZAMI_TOKEN` in the Operator shell when
you finish. The SQLite Ledger stays in `azami-preview/`.

For a persistent database deployment, see
[Start with PostgreSQL](operations/server.md#start-with-postgresql).

## Check after a reboot

1. On the server host, confirm Docker Engine/container startup and server
   readiness, or manually start the foreground SQLite server and run
   `azami server check-ready --config azami-preview/server.toml` from its
   original working directory.
2. Log in on the Worker machine where required. Start Herdr at the saved
   socket and open the intended agent sessions; Azami does not restore them.
3. Run `azami worker status`, confirm the running build and saved socket,
   and inspect its log command if the process is stopped or disconnected.
   If you chose foreground mode, start that Worker instead of a service.
4. In the configured Operator terminal, run `azami --json pane list --operator` and
   `azami team show --operator --team TEAM_ID` with the existing ID. A new agent session
   may need a first turn and explicit seating; do not recreate the Team or work.
5. Run `azami skills status`, select the role in each agent conversation,
   then use `azami member show` and `task list` to verify the seat and resume.

### Switch to automatic Worker startup

Use [macOS](worker-service.md) or [Linux](worker-service-linux.md) instructions.
Run install from the terminal where `codex queue --help` works: the service
saves its absolute PATH entries, including runtimes such as node. Check the
Codex path shown by install/status and test delivery from the registered
Worker. Repeating install preserves the old PATH; uninstall/install is needed
to replace it. A missing Codex warning permits registration but means Codex
windows cannot receive native Delivery. Enrollment and credentials remain
separate from the saved non-secret service environment.


## Inspect Task owners and window evidence

Use `azami team show --team RUN_ID` from a seated window
(or `azami team show --team RUN_ID --operator` with the owning Operator's credentials).
The existing summary is followed by Member entries containing their Role,
Node/pane, open Tasks, latest authored report, latest canceled Task and window
observation. Long values wrap without shortening identifiers. JSON adds only
`result.member_overview` and keeps complete identifiers and follow-up commands.

| Caller | Detailed entries |
| --- | --- |
| Active coordinator or owning Operator | All seated Members in this Run |
| Ordinary current Member | Own entry only, labeled explicitly; existing summary scope is unchanged |
| Owning Operator after Run end | Final seating and historical work; no live observation |
| Ended coordinator admitted for late receipts | Existing receipts only; overview unavailable |

A Result does not close a Task. Canceled Tasks are listed separately from open
Tasks, even if the Member has no other work. Read the reports using the shared
command template, or inspect the named window if the reports do not explain it.
A question only inside a window is not visible to Azami. `task wait --progress`
remains the way to wait for reported events; status is a single snapshot.

`current` means continuous observations and a live Worker, not recent activity.
Receipt age measures time since the server accepted that pane's observation,
not when the provider sampled it. Stale evidence, no observation and unknown
activity/age are distinct. Neither idle nor blocked proves stopping; working
does not prove Task progress. A changed pane session is not attributed to the
old seat. After restart, observations are unavailable until received again.

This overview requires server capability `formation.run-member-status`.
Against an older 0.0.3-dev server, baseline status still succeeds and the
overview is explicitly unavailable; an empty supported Run is different.

### Team names

A Team name has 1–63 lowercase ASCII letters or digits, with single hyphens
between segments. It is unique among active Teams of the same Operator on the
Server. Use a name or ID with `azami team show` or `--team` on seated commands.
Use the immutable Team ID for `team rename`, `team close`, and
`team abandon-input`. For a rename, supply `--name` and `--command-id`.
