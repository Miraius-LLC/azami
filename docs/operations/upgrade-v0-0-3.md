# Upgrade to v0.0.3

Public v0.0.3 starts with a fresh Ledger and matching server, Worker, and CLI
builds. Keep an earlier Ledger with its matching deployment. Use the
[development replacement procedure](#replace-a-development-build) for a
build with a separate decision about reusing its Ledger.
[Cutover policy](../adr/0013-fresh-ledger-release-cutover.md)

## 1. Prepare the server and every client machine

Stage matching artifacts for the server host and every Worker/CLI host.
Verify the published checksums and provenance or the approved full commit
and clean source state for development builds. Retain the old binaries,
container image digests, configuration, Worker credential state, launch
settings, and Formation files. A client binary update affects that host
only. Keep the original executable outside the installation path.

```sh
candidate='[absolute path to staged azami]'
"$candidate" --version
"$candidate" server start --help
"$candidate" worker start --help
"$candidate" team create --help
"$candidate" task write --help
```

In PowerShell, set `$candidate` to the staged executable path and use
`& $candidate` with the same arguments.

For an unpublished container, follow
[build and run from source](server.md#build-and-run-from-source) to stage
and verify the image on the server host.

## 2. Resolve old operations before changing the CLI

Pause new writes. Use the old binary and its credentials to inspect and
settle uncertain operations. Preserve the original actor, Command ID, and
inputs when following that version's recovery guidance. If the outcome
remains unknown, finish reconciliation in the original deployment. A
fresh Ledger has independent command and delivery history.

| Old build | Inspection commands |
| --- | --- |
| v0.0.2 | `azami status --run RUN_ID` and `azami assign reports ASSIGNMENT_ID --run RUN_ID --as-member MEMBER_ID` |
| Earlier v0.0.3-dev | Use the old binary's help to locate Team status and Task reports. |

## 3. Stop clients, then back up the server

Pause new work, finish writes, and settle in-flight deliveries before stopping the
Workers. On the server host, stop the server and confirm exit before
taking a consistent backup.
For foreground processes, use Ctrl+C and wait for exit. For managed
services, use the existing manager and suspend automatic restart for the
replacement. Keep old deployment settings and backups private.

If the old Worker starts at login, record its executable, configuration,
working directory and Herdr socket. Stop and disable its login job using
the manager that starts it. With v0.0.2, confirm exit through that manager.
If the old development build provides `azami node show --json`, check
that `pid` is null. Keep the old registration available for rollback.
If the new build would replace the old login job, use a separate OS account
for the new Worker to keep both login jobs and profiles available.

### Back up the Ledger for every cutover or replacement

Create a backup and verify it by restoring to a separate disposable
database before installing the new build.

#### Create the backup artifact

For a direct SQLite deployment, in the server's working directory, set
`ledger_file` to the file selected by the existing database configuration.
Use a new backup directory. If `mkdir` fails, choose another name before
continuing. Backup and verification require SQLite CLI 3.38.0 or later with
JSON support. Check the version with `sqlite3 --version`. If your system
CLI is older, install a newer SQLite CLI separately and use it for both
steps.

```sh
ledger_file='[absolute path to the existing SQLite ledger]'
umask 077
test -f "$ledger_file" && mkdir azami-cutover-backup &&
  sqlite3 "$ledger_file" ".backup 'azami-cutover-backup/ledger.sqlite'"
```

Use `pg_dump` and `pg_restore` from the same major version as the server
(PostgreSQL 19 for this deployment).
For PostgreSQL, use the deployment's existing authenticated backup
connection (without putting a password in argv):

```sh
export PGDATABASE='[existing deployment database name]'
umask 077
mkdir azami-cutover-backup &&
  pg_dump --format=custom --file=azami-cutover-backup/ledger.dump
```

PostgreSQL must already use the deployment's normal authenticated host and
user configuration. For an isolated rehearsal, provision a PostgreSQL 19
server first. Client tools such as `pg_dump` can be installed separately
from the server. Require the backup command for your backend to succeed.
Keep the backup and the original deployment configuration private and
retain them through acceptance.

#### Verify the backup in a disposable target

For SQLite, make a disposable copy and require `PRAGMA integrity_check`
to return `ok`.

```sh
umask 077
cp azami-cutover-backup/ledger.sqlite azami-cutover-backup/restore-check.sqlite &&
  sqlite3 azami-cutover-backup/restore-check.sqlite 'PRAGMA integrity_check;'
```

For PostgreSQL, create a new disposable database on the restore-test
server, then restore the dump. Replace the deliberately non-routable example
host with the isolated restore-test server, and select its port and dedicated
restore-only role. Both commands explicitly use that same destination.
`createdb` selects its maintenance database explicitly regardless of the
backup's `PGDATABASE`. These commands require permission to create
databases on the test server:

```sh
restore_host='restore-test-only.invalid'
restore_port='65432'
restore_user='azami_restore_test_only'
restore_db='azami_disposable_restore_test_only'
createdb --host="$restore_host" --port="$restore_port" --username="$restore_user" \
  --maintenance-db=postgres "$restore_db" &&
  pg_restore --host="$restore_host" --port="$restore_port" --username="$restore_user" \
    --no-owner --no-privileges --exit-on-error --dbname="$restore_db" \
    azami-cutover-backup/ledger.dump
```

The trial restore gives the restored objects to the restore-only role, so
the test server does not need the production roles or grants.

Never name the production database as the restore-test target. Require both
commands to succeed and retain the trial database until the backup is
accepted. If either backend's backup or restore check fails, stop here and
repair it before installing.

Keep Workers disconnected from the disposable restore. For an actual
recovery, follow [the restore procedure](server.md#restore-a-ledger-backup).
A backup taken in the order above can reconnect Workers as soon as the
restored copy passes verification and the original deployment remains
stopped. The five-minute rule applies to older backups if the original
deployment could still deliver after their cutoff.

For a full rehearsal, first create a Team, Task, and Result on a disposable
source using the [CLI walkthrough](../getting-started.md#create-a-team-and-finish-a-task).
Keep the Task ID and Result. In a separate Server configuration, set
`database_url` to the restored SQLite file or the database used by `pg_restore`.
With the exact source build, run `azami server start --config RESTORE-CONFIG`.
In another terminal, run `azami server show --config RESTORE-CONFIG` and
require readiness before connecting any Worker. After the restore
procedure's wait, reconnect only the isolated rehearsal Worker. From the
rehearsal coordinator seat, run `azami task read TASK_ID` and compare the
Task ID and Result with the source. Keep the source deployment stopped
and separate throughout.

Use a separate disposable Ledger for the incompatible-startup check.
Require startup to fail and compare that Ledger before and after the
attempt. If startup reports `ledger_history_invalid`, check the effective
`database_url` and `AZAMI_DATABASE_URL` before retrying. Select the matching
build and Ledger or restore a verified backup to a separate destination.
Leave the refused Ledger intact for inspection.

## 4. Install matching v0.0.3 builds

On the server host, copy the deployment configuration for v0.0.3 and
select a **different, empty database** explicitly. Preserve the old
configuration and database for v0.0.2.

Give the public v0.0.3 deployment a different server origin. Before
selecting credentials, compare the effective old and new scheme, host,
and port, including configuration and environment overrides. Hostname
case, a trailing slash, or an explicit default port do not make a new
origin. If the origins are equal, stop the cutover and select a different
hostname or port. Configure TLS and client trust for the new origin when
required. Record both origins and retain the old deployment's saved
Client credentials, Worker enrollment, and original user and XDG data
context. A development replacement that deliberately keeps the same
deployment and origin continues to use its existing credentials.

- For SQLite, use a new absolute file path in a directory owned by the
  server account, for example `sqlite:///absolute/new/azami-v0.0.3.db?mode=rwc`.
  Verify that the file does not exist before starting the server.
- For PostgreSQL, provision a separate empty database and use its URL in
  the new configuration. For containers, use a separate database or
  database volume. Verify the host and database name before starting.
- Check the effective `database_url` and any `AZAMI_DATABASE_URL`
  override in the service or container. Resolve relative paths in that
  process's working directory. Compare the effective destination with
  the archived deployment and stop if the destinations match. A v0.0.2
  Ledger can pass startup checks when its migration versions and checksums
  match. Readiness alone cannot verify this separation.

Install the staged server artifact and the matching Worker and CLI on
every client host. Update launchers to `server start` and `worker start`
and probes to `server show`. For a container, keep ENTRYPOINT
`["azami", "server"]` and use CMD `["start", "--bind-address", "0.0.0.0"]`
unless the deployment supplies its own startup CMD.

For a direct installation, back up the old executable before copying the
new one. For a package-managed installation, use the original installation
channel unless switching from Linuxbrew to mise as described below. Reopen
shells or refresh their command cache as needed and check `azami --version`
on each host.

If you installed Azami through Linuxbrew and are switching to mise, use the
[mise instructions](../getting-started.md#use-mise-on-linux) to install the same
Azami version as the staged server. In a new shell, check that
`command -v azami` points to the mise installation and `azami --version` matches
the staged build. Follow [step 5](#5-start-the-server-then-clients) for setup
and the Worker service switch. If you use Herdr, start it from that shell.

Update Formation files from `[assignment_defaults]` to `[task_defaults]`
and keep their `version = 1`. Keep original files with the old deployment.
New commands and JSON use the names in the
[CLI conventions](../conventions/cli.md#command-surface).

| Earlier command | v0.0.3 command |
| --- | --- |
| run start/status/end | `team create NAME` / `team show NAME-OR-ID` / `team close NAME-OR-ID` |
| run seat --add | member add ROLE@LABEL |
| run seat --vacate / --reseat | member delete MEMBER / member move MEMBER --role ROLE |
| member current | member show |
| report / inbox | task write / task list |
| task reports (or v0.0.2 assign reports) | task read |
| v0.0.2 assign create/close/cancel | task create/close/cancel |

Update public JSON consumers from `run_id` and `source_run_id` to
`team_id` and `source_team_id`. Consumers from v0.0.2 also use the new
Task-shaped names such as `task_id` and `task_ids`. Use the new deployment's
returned Team and Task IDs. Remove old actor selectors. Member mode resolves
a verified seat, with `--team` to select among Teams. Register the Node once and use the verified window for daily commands.

## 5. Start the server, then clients

Use matching builds with code-only enrollment. Use a separate effective
configuration and data profile for the new origin. Keep the old pending
registration state with its original profile.

Prepare the [code-only Server configuration](server.md#local-enrollment-administration)
for the new HTTPS origin.

On the server host, verify the fresh database destination once more.
Start the matched server and check readiness using the same configuration.

```sh
azami server start --config server-v0.0.3.toml
# In another terminal on the server host:
azami server show --config server-v0.0.3.toml
```

For containers, use the staged image and fresh database configuration to
[start the replacement container](server.md#replace-a-container-or-switch-to-a-published-image).
Check that the running build reported in the startup log matches the staged
artifact. Run readiness checks and enrollment approval inside the Server
container for a container deployment.

[Set the effective client origin](#verify-client-destinations) to the new
deployment in every Worker and CLI context. Preserve the old credentials,
Worker configuration, and launch environment for rollback.

1. Once the new Server is Ready, verify its HTTPS origin. For a private CA,
   [add it to the operating system trust store](../getting-started.md#register-with-a-live-approval-code)
   for the accounts that run Azami.
2. Run `azami node add SERVER` in each Worker account. On the Server host
   or inside its container, use `azami server node add --config server-v0.0.3.toml`
   to approve each
   request through the [registration procedure](../getting-started.md#register-with-a-live-approval-code).
3. Run `azami setup` to install the local agent integrations. On Windows, also
   run `azami plugin install herdr`, then `azami worker restart` if the Worker
   is already running. Registration sets up login startup. For a foreground Worker, use `azami worker stop`
   before running `azami worker start`. Carry forward the required deployment file,
   working directory, and terminal adapter socket. Keep old Workers stopped
   and preserve their credentials until the rollback window closes.
   v0.0.3 does not read or remove the old Client credential in macOS Keychain or
   Linux Secret Service. After the rollback window closes, delete the `azami`
   service entry whose account starts with `client:` with your system's
   credential manager. v0.0.3 also ignores `AZAMI_TOKEN`. Remove it from
   scripts and shell profiles at the same time.
4. Check `azami node show` on each Node and run `azami --json pane list`
   from a verified agent window to check the observed panes. Check the
   Server log for each expected Node connection.

Create new Teams with `azami team create NAME` using the updated Formation
definitions. Use the new Team IDs and seats before resuming agents.

## Verify client destinations

Set an explicit `server_url` for the intended origin in the shared
configuration read by each Worker and CLI. Check both the user and system
configuration. Remove or update any `AZAMI_SERVER_URL` override in the
Worker launch context, management service or wrapper, requesting terminal,
and agent panes. The environment overrides shared files. An explicit
setting takes precedence over the saved Worker origin, even after a
successful `azami node add SERVER`. The managed Worker on Windows is the
exception. It uses its registered origin until you register it again.
[Configuration precedence](../configuration.md)

Use the intended binary and the actual user, HOME, and XDG context on each
host. Run `azami config show` in each CLI context and check the
`server_url` value and source. For a managed Worker, verify the new
registration uses the intended shared files and launch environment.
Confirm the effective Worker destination after startup by matching its
Node ID to a fresh connection on the intended server. Use an authorized
read on that deployment to verify the CLI before resuming agent commands.

## Replace a development build

Verify that the new build is approved to reuse the Ledger before switching.
The mainline build accepts only a Ledger with the matching v0.0.3 baseline
version and checksum. Keep a deployment using the earlier chain on its
matching build until an approved fresh cutover. See
[ADR 0013](../adr/0013-fresh-ledger-release-cutover.md#baselines-at-the-cutover).

If no decision exists or the Ledger is incompatible, follow the
[backup procedure](#back-up-the-ledger-for-every-cutover-or-replacement)
and select a separate empty database as in step 4. Keep the prior
deployment and Ledger available for recovery.

For verified reuse, resolve uncertain commands with the original binary,
keep a verified backup, and stop the old processes before switching the
components. Point the replacement at the approved database. Preserve its
configuration, Worker enrollments, and saved Receipts. After readiness,
check the existing Teams, seats, and outstanding Tasks using their actual
IDs, including historical prefixes. Refresh installed skills and correct
stale agent instructions without resending Deliveries. Resolve any failed
checks before resuming agents. Use a rollback build that can reopen the resulting Ledger.

For a staggered replacement that adds read-only direct-delivery
reconciliation, start the new Server before reconnecting Workers that
implement it. The Server holds reconciliation offers for connected Workers
that lack the new capability, and can still send ordinary first offers.
New Workers rely on the updated Server to distinguish an uncertain
submission from a confirmed pre-input refusal. When rolling back the Server,
stop those new Workers first and reconnect matching Workers.

When an older Worker build must use an explicit Worker deployment file,
remove `[worker].display_name` from that file before starting the build.
Older Workers ignore the default name file and preserve any name already
stored by the Server. An older Server needs both the applied migration
history and support for all active Event versions. For example, an owned
Codex Delivery can use new Event versions that activate during reader
registration, even before readiness or the first Task. If the previous
build cannot open the Ledger, restore a verified pre-activation backup to a
separate database and account for writes made after that backup.

### Roll back a dedicated Codex launch

An older CLI and Worker may reject a fresh dedicated Codex window that is
still open after rollback. Its seat is still recorded in the Ledger. Before
switching, make sure the conversation has saved history and record its thread ID
from `/status` in Codex.
After switching, exit Codex and run `azami agent create codex -- resume THREAD_ID`
from the same terminal shell with the same Codex profile. Use
`azami member show --team TEAM-ID` to verify the original seat before resuming
Task and Message commands.

A fresh conversation without saved history may return `No saved session found`.
Keep the newer launch available until the conversation has saved history, or
recover the seat explicitly after switching. Follow the
[Member seat recovery procedure](../seated-run-commands.md#restore-a-members-seat).
If the seat belongs to the coordinator, use the
[coordinator seat recovery procedure](../seated-run-commands.md#restore-the-coordinators-seat).

## Roll back deliberately

Pause commands and settle any uncertain operations with their originating
build. Stop the v0.0.3 Workers and server. Preserve the v0.0.3 database and
client state separately for later inspection.

To return to v0.0.2, use its saved configuration, Ledger, and matching
server, Workers, and CLI. Restore its verified backup into a separate
destination if the original Ledger is unavailable. Verify the recovery
cutoff and obtain acceptance of any records lost since that backup before
restoring. Start the old server on its original origin and check readiness
with the old binary. [Set the effective client origin](#verify-client-destinations)
back to the original origin in the Worker and CLI contexts, including
explicit settings and overrides. Start the v0.0.2 Workers under their original user accounts and HOME/XDG
settings, with the preserved credentials. Check a fresh connection for each expected
old Node in the old server log. Use the v0.0.2 CLI in the configured
Operator terminal to verify the expected Nodes and panes before resuming
agent commands. Follow the
[v0.0.2 pane verification procedure](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/operations/server.md#L90).
