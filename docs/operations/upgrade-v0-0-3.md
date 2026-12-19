# Upgrade to v0.0.3

The v0.0.3 cutover starts with a fresh Ledger and matching server, Worker,
and CLI builds in both public and daily development deployments. Keep the v0.0.2 Ledger with its matching deployment. Use the
[development replacement procedure](#replace-a-development-build) for a
build that supports reusing its Ledger. Merging baseline support does not
authorize replacing the daily deployment. Approve the cutover window,
effective destination, and rollback point before switching it.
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
| v0.0.2 | `azami status --run RUN_ID` and `azami assign reports TASK_ID --run RUN_ID --as-member MEMBER_ID` |
| Earlier v0.0.3-dev | Use the old binary's help to locate Team status and Task reports. |

## 3. Stop clients, then back up the server

On each client host, pause the agents and stop its Worker. On the server
host, stop the server and confirm exit before taking a consistent backup.
For foreground processes, use Ctrl+C and wait for exit. For managed
services, use the existing manager and suspend automatic restart for the
replacement. Keep old deployment settings and backups private.

If the old Worker is installed as a login service, record its
executable, configuration, working directory and Herdr socket. Use the
old executable to run `azami worker uninstall` and `azami worker status`.
Require `installed: false`, `loaded: false`, and `pid: null` in JSON
before continuing. Resolve uninstall errors with that same executable.
After cutover, use the [endpoint inspection](inspect-endpoints-after-cutover.md)
before retiring old local Worker, hook, or configuration paths.

### Back up the Ledger for every cutover or replacement

Create a backup and verify it by restoring to a separate disposable
database before installing the new build.

#### Create the backup artifact

For a direct SQLite deployment, in the server's working directory, set
`ledger_file` to the file selected by the existing database configuration.
Use a new backup directory. If `mkdir` fails, choose another name before
continuing. These commands require the SQLite CLI:

```sh
ledger_file='[absolute path to the existing SQLite ledger]'
umask 077
test -f "$ledger_file" && mkdir azami-cutover-backup &&
  sqlite3 "$ledger_file" ".backup 'azami-cutover-backup/ledger.sqlite'"
```

For PostgreSQL, use the deployment's existing authenticated backup
connection (without putting a password in argv):

```sh
export PGDATABASE='[existing deployment database name]'
umask 077
mkdir azami-cutover-backup &&
  pg_dump --format=custom --file=azami-cutover-backup/ledger.dump
```

PostgreSQL must already use the deployment's normal authenticated host and
user configuration. Require the backup command for your backend to succeed.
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
    --exit-on-error --dbname="$restore_db" azami-cutover-backup/ledger.dump
```

Never name the production database as the restore-test target. Require both
commands to succeed and retain the trial database until the backup is
accepted. If either backend's backup or restore check fails, stop here and
repair it before installing.

Keep Workers disconnected from the disposable restore. For an actual
recovery, follow [the restore procedure](server.md#restore-a-ledger-backup).

## 4. Install matching v0.0.3 builds

On the server host, copy the deployment configuration for v0.0.3 and
select a **different, empty database** explicitly. Preserve the old
configuration and database for v0.0.2.

If this deployment starts on the first fresh-Ledger build, wait for that
Server to report Ready on the empty database. Before installing its
replacement, verify a backup and stop the first Server cleanly. Start the
replacement on the same baseline and verify readiness and an authenticated
read. Keep the reader activation metadata written by the first startup
with the Ledger.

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
  Ledger is refused by the v0.0.3 baseline. A different deployment can
  still have a matching v0.0.3 baseline. Verify the destination separately
  from readiness.

Install the staged server artifact and the matching Worker and CLI on
every client host. Update launchers to `server start` and `worker start`
and probes to `server check-ready`. For a container, keep ENTRYPOINT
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
the staged build. Start Herdr from that shell, then follow
[step 5](#5-start-the-server-then-clients) for setup, hooks, and the Worker
service switch.

Update Formation files from `[assignment_defaults]` to `[task_defaults]`
and keep their `version = 1`. Keep original files with the old deployment.
New commands and JSON use the names in the
[CLI conventions](../conventions/cli.md#stage-1-command-surface).

| Earlier command | v0.0.3 command |
| --- | --- |
| run start/status/end | `team create NAME` / `team show NAME-OR-ID` / `team close TEAM-ID` |
| run seat --add | member add ROLE@LABEL |
| run seat --vacate / --reseat | member delete MEMBER / member move ROLE=MEMBER |
| member current | member show |
| report / inbox | task write / task list |
| task reports (or v0.0.2 assign reports) | task read |
| v0.0.2 assign create/close/cancel | task create/close/cancel |

Update public JSON consumers from `run_id` and `source_run_id` to
`team_id` and `source_team_id`. Consumers from v0.0.2 also use the new
Task-shaped names such as `task_id` and `task_ids`. Use the new deployment's
returned Team and Task IDs. Remove old actor selectors. Member mode resolves
a verified seat, with `--team` to select among Teams. Use explicit
`--operator` and target selectors for Operator commands.

## 5. Start the server, then clients

Use matching builds with code-only enrollment. Use a separate effective
configuration and data profile for the new origin. Keep the old pending
registration state with its original profile.

Prepare the [code-only Server configuration](server.md#prepare-the-code-only-server-configuration)
for the new HTTPS origin.

On the server host, verify the fresh database destination once more.
Start the matched server and check readiness using the same configuration.

```sh
azami server start --config server-v0.0.3.toml
# In another terminal on the server host:
azami server check-ready --config server-v0.0.3.toml
```

For containers, use the staged image and fresh database configuration to
[start the replacement container](server.md#replace-a-container-or-switch-to-a-published-image).
Check that the running build reported in the startup log matches the staged
artifact.

[Set the effective client origin](#verify-client-destinations) to the new
deployment in every Worker and CLI context. Preserve the old credentials,
Worker configuration, and launch environment for rollback. In the new
profile's shell, remove the inherited token with `unset AZAMI_TOKEN` before
requesting enrollment. In PowerShell, use `Remove-Item Env:AZAMI_TOKEN -ErrorAction SilentlyContinue`.

1. Once the new Server is Ready, verify the new HTTPS name and port and
   import trust for its private CA if required. Request the first Client
   enrollment code at that origin. A local administrator on the Server
   approves the request. Complete enrollment and save the Client credential.
2. Run `azami --json config explain` in the Operator terminal. Confirm
   that `server_url` is the new origin and `credential_source` is
   `keyring` or `protected_file`. Then run `azami team list --operator` to
   verify an authenticated read.
3. Enroll the Workers at the new HTTPS origin using code approval.
   Verify each Worker context uses the new origin. Review the previous
   Worker enrollment and seating before changing the client context.
   Keep the old Node registrations and credentials for rollback. Keep the
   old Workers stopped and defer revoking the old Nodes until the rollback
   window closes.
4. Run `azami setup` in each client account to refresh the local agent
   integrations. Select managed service installation in setup for a
   Worker using the default service settings. For a managed Worker with
   explicit settings, leave that option unselected. Use the
   [macOS](../worker-service.md#install-and-inspect) or
   [Linux](../worker-service-linux.md#move-a-foreground-worker-to-the-service)
   managed install procedure with the recorded settings. Carry forward the
   deployment file, working directory, and Herdr socket, and select the
   matching new executable at the intended path. For a foreground Worker,
   leave managed service installation unselected and run `azami worker start`.
   Use [the first Team procedure](../getting-started.md) to verify
   pane readiness and seating. Check that the new Server logs a connection
   for each enrolled Node and that `azami --json pane list --operator`
   shows the expected Nodes and panes.

Create new Teams with `azami team create NAME` using the updated Formation
definitions. Use the new Team IDs and seats before resuming agents.

## Verify client destinations

Set an explicit `server_url` for the intended origin in the shared
configuration read by each Worker and CLI. Check both the user and system
configuration. Remove or update any `AZAMI_SERVER_URL` override in the
Worker launch context, management service or wrapper, Operator terminal,
and agent panes. The environment overrides shared files. An explicit
setting takes precedence over the saved Worker origin, even after a
successful `worker join` or `worker recover`.
[Configuration precedence](../configuration.md)

Use the intended binary and the actual user, HOME, and XDG context on each
host. Run `azami config explain` in each CLI context and check the
`server_url` value and source. For a managed Worker, verify the new
registration uses the intended shared files and launch environment.
Confirm the effective Worker destination after startup by matching its
Node ID to a fresh connection on the intended server. Use an authorized
read on that deployment to verify the CLI before resuming agent commands.

## Replace a development build

Verify that the new build is approved to reuse the Ledger before switching.
If no decision exists or the Ledger is incompatible, follow the
[backup procedure](#back-up-the-ledger-for-every-cutover-or-replacement)
and select a separate empty database as in step 4. Keep the prior
deployment and Ledger available for recovery.

Resolve uncertain commands with the original binary. For the
`5ad5c2d4` baseline-only Ledger, follow the
[code-only authentication migration](server.md#code-only-authentication-migration)
for stopped backup, restore verification, startup, and rollback. For
other approved replacements, keep a verified backup, stop the old
processes, and point the staged components at the approved Ledger.
Prepare a verified fallback for the resulting Ledger before switching.

Preserve Worker enrollments and saved Receipts. After readiness, check
the existing Teams, seats, and outstanding Tasks using their actual IDs,
including historical prefixes. Refresh installed skills and correct
stale agent instructions without resending Deliveries. Resolve any
failed checks before resuming agents.

When an older Worker build must use an explicit Worker deployment file,
remove `[worker].display_name` from that file before starting the build.
Older Workers ignore the default name file and preserve any name already
stored by the Server. A pre-baseline Server cannot open the v0.0.3
baseline, and the baseline Server refuses the preceding migration history.
Use the verified compatible Ledger during rollback.

## Roll back deliberately

Pause new commands and settle uncertain operations with their originating
build and Command IDs. If any outcome stays unknown, retain its original
deployment context and obtain acceptance before reverting. Verify the
v0.0.3 Workers, Server, and automatic restarts have stopped. Preserve the
v0.0.3 database and client state separately for inspection.

Read archived Ledgers with their corresponding Server build. Keep their
Event rows out of the fresh Ledger. The current baseline reader rejects
older standalone Report and seating records.

To return to the preceding deployment, use its saved configuration,
saved Client and Worker credential and pending enrollment state, service
definitions and restart policy, Ledger, and matching Server, Worker, and CLI
builds. Restore its verified backup into a separate
destination if the original Ledger is unavailable. Verify the recovery
cutoff and obtain acceptance of any records lost since that backup before
restoring. Start the old server on its original origin and check readiness
with the old binary. [Set the effective client origin](#verify-client-destinations)
back to the original origin in the Worker and CLI contexts, including
explicit settings and overrides. On each Worker host, run
`azami worker recover OLD_ORIGIN` with the v0.0.2 executable under the
original user account and HOME/XDG settings. Require exit 0 before
continuing. This verifies the preserved credential against the old server
and restores the saved origin. If recovery fails, stop and inspect that
version's diagnostics before doing any enrollment. Start the Workers with
the v0.0.2 foreground command. Check a fresh connection for each expected
old Node in the old server log. Use the v0.0.2 CLI in the configured
Operator terminal to verify the expected Nodes and panes before resuming
agent commands. Follow the
[v0.0.2 pane verification procedure](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/operations/server.md#L90).
