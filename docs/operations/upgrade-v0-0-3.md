# Upgrade from v0.0.2 to the v0.0.3 command set

This is the coordinated cutover for the Task rename and noun-based CLI,
including a develop build after those changes land. Update server, Workers,
and CLI together. A client build does not replace a remote server.
The client machine below hosts the CLI, Worker and agent panes; repeat
client steps on every such machine. On a single host, keep the same order.

## 1. Prepare artifacts on both machines

Prepare artifacts from the same approved full commit for each machine's OS
and architecture. Record executable/image digests and retain old binaries,
images, launchers and configuration. For an unpublished server image, use
[build and run from source](server.md#build-and-run-from-source) to build,
transfer, verify and load it on the server machine. Do not substitute an
incompatible client executable or identify the build by package version alone.
Stage everything before stopping the deployment.

The commands below use a direct installation and the existing deployment
configuration. Replace bracketed paths and IDs before running them. Run
server steps on the server host and client steps on every Worker/CLI host;
use separate terminals for foreground services. For a container deployment,
use the linked container replacement commands at steps 3–5, with the same
stop/backup/install/readiness order. Do not start a second server.

On each host, select the staged executable built for that host:

```sh
candidate='[absolute path to staged azami]'
"$candidate" --version
"$candidate" server start --help
"$candidate" worker start --help
"$candidate" task create --help
```

Check the full commit and clean source state against the approved candidate
for a development build. For a release artifact, verify its published
checksum/provenance instead. `0.0.3-dev` alone is insufficient. Do not continue
if the candidate lacks these commands. Keep the old executable outside the
installation path so replacing it cannot overwrite the rollback copy.

## 2. Resolve unknown creations on the client machines

Pause new work. Before upgrading, use the original v0.0.2 toolchain:

```sh
azami status --run 'RUN_ID'
azami assign reports 'ASSIGNMENT_ID' --run 'RUN_ID' --as-member 'COORDINATOR_ID'
```

Replace these ID placeholders with the original recorded IDs. Empty reports
do not prove creation failed. Resolve every unknown Run or Task creation
using the original command ID, original input and original toolchain, following
its failure guidance. Never mint another command ID or recreate work to
bypass uncertainty. If the original identity cannot be recovered, stop and
investigate. **Do not edit the Formation file until these outcomes are resolved.**
Changing its raw bytes changes Run-start intent even when its meaning looks
unchanged. Closing every Task is not a prerequisite for storage compatibility.

## 3. Stop clients, then back up the server

On each client machine, stop agents from issuing commands and stop Workers.
On the server machine, stop the server and take a consistent Ledger backup
with the database's tools. Use SQLite's consistent backup procedure or a
stopped database with the required journal state; do not copy a live database
arbitrarily. For PostgreSQL use its consistent backup/restore procedure.
Verify restorability and protect the backup. An isolated trial database is
not this backup. Preserve original Formation files and configuration.
See [server replacement](server.md#replace-the-server) and
[container replacement](server.md#replace-a-container-or-switch-to-a-published-image).

For foreground processes, press Ctrl+C in each Worker terminal, wait for
exit, then do the same in the server terminal. For managed services, stop
through the existing service manager and suspend automatic restart for the
replacement. Confirm exit before backing up. Do not kill an unrelated process.

### Existing 0.0.3-dev login service only

v0.0.2 has no Worker service installer. If you already use the macOS login
service from a 0.0.3-dev build, follow the
[Worker service guide](../worker-service.md) and use that original executable
before replacing it:

```sh
azami worker status
# Record the selected executable, config, working directory and saved Herdr socket.
azami worker uninstall
azami worker status
```

Keep the same HOME and XDG context. Require `Installed: false`,
`Worker status: not_loaded` and `pid: -` (JSON: `installed: false`,
`loaded: false`, `pid: null`) before proceeding. On timeout or conflict,
stop the upgrade and resolve it with that version; do not launch another
Worker or replace the binary while the old job may still run.

### Back up the Ledger for every upgrade

For a direct SQLite deployment, in the server's working directory, set
`ledger_file` to the file selected by the existing database configuration.
Use a new backup directory; `mkdir` failing means choose another name before
continuing. These commands require the SQLite CLI:

```sh
ledger_file='[absolute path to the existing SQLite ledger]'
umask 077
test -f "$ledger_file" && mkdir azami-cutover-backup &&
  sqlite3 "$ledger_file" ".backup 'azami-cutover-backup/ledger.sqlite'" &&
  cp azami-cutover-backup/ledger.sqlite azami-cutover-backup/restore-check.sqlite &&
  sqlite3 azami-cutover-backup/restore-check.sqlite 'PRAGMA integrity_check;'
```

Require `ok`. Keep the backup and the original deployment configuration
private and retain them through acceptance. For PostgreSQL, use the deployment's
existing authenticated backup connection (without putting a password in argv):

```sh
export PGDATABASE='[existing deployment database name]'
umask 077
mkdir azami-cutover-backup &&
  pg_dump --format=custom --file=azami-cutover-backup/ledger.dump
```

Here PostgreSQL must already use the deployment's normal authenticated host
and user configuration. Create a new disposable database on the restore-test
server, then restore the dump. Replace the deliberately non-routable example
host with the isolated restore-test server, and select its port and dedicated
restore-only role. Both commands explicitly use that same destination;
`createdb` also selects its maintenance database instead of inheriting the
production `PGDATABASE` above. These commands require permission to create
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

## 4. Install the coordinated candidate

On the server machine, install the staged server artifact. On each client
machine, install the matching Worker and CLI. Preserve origin, credentials
and configuration. Update launchers to `server start` and `worker start`,
and readiness probes to `server check-ready`. Container ENTRYPOINT remains
`["azami", "server"]`; startup CMD becomes `["start", "--bind-address", "0.0.0.0"]`.
Startup CMD overrides must include `start`; `server migrate` remains a separate action.
For an existing 0.0.3-dev login service, leave it uninstalled during replacement;
reinstall it in step 5 after server readiness, rather than editing its saved
LaunchAgent or using restart across incompatible service definitions.

For an unmanaged direct binary installation, on each host set the existing
installation directory. It must be writable by the installing user; retain
the original executable first. Do not apply this block to a package-manager
symlink or a running executable. Use the original package manager for those
installations, selecting the same approved version, then perform the identity
checks below.

```sh
install_dir='[absolute directory containing the installed azami]'
rollback_binary='[new absolute backup path for the old azami]'
test -f "$install_dir/azami" && test ! -L "$install_dir/azami" &&
  test ! -e "$rollback_binary" &&
  cp -p "$install_dir/azami" "$rollback_binary" &&
  install -m 755 "$candidate" "$install_dir/azami"
```

Require success before continuing. On the server and every client host,
reopen shells or refresh their command cache as needed, then:

```sh
azami --version
azami server start --help
azami worker start --help
azami task create --help
```

Match the identity checked in step 1. Do not pair an already enrolled Worker
again: its saved credential and origin survive this command rename. If a
credential actually needs recovery, follow
[Worker enrollment recovery](../conventions/cli.md#setup-and-remote-access);
`worker pairing`, `join`, `recover`, and `revoke` keep their command names.
Interactive join still hides the pasted pairing input, and an interruption
after Enter can leave enrollment completed remotely.

Only after unknown creations have been resolved, on the machine holding
the Formation file replace `[assignment_defaults]` with `[task_defaults]`.
Keep `version = 1`, IDs, roles and coordinator unchanged. Files without the
defaults table need no edit; keep the original file for rollback.

Update client scripts from `assign` to `task create/close/cancel/reports`,
`status` to `run status`, `run panes` to `pane list`, and hook installation
commands to `hooks install/uninstall`. Change report's `--assignment` to
`--task`. Update JSON readers and registered error-code consumers to Task
names (`task_id`, `task_ids`, Task-shaped nested fields, and codes such as
`member_has_open_tasks`); no legacy aliases are provided. Numeric exit codes
and retry classifications stay unchanged, as do stored Event payloads,
database columns and protocol names. New Task IDs use `task:`.
Preserve exact stored IDs, command IDs, report bodies and reasons;
old `assignment:` IDs remain valid. Never rewrite stored Events.

Before resuming agents, correct already displayed report instructions from
`--assignment` to `--task`, retaining the original ID and all other options.
Restarting a Worker does not rewrite those prompts. Do not resend Deliveries
or create replacement Tasks merely to change their displayed text.

## 5. Start the server, then clients

On the server machine, start the upgraded server and check readiness there:

```sh
azami server start --config server.toml
# In another terminal on the server machine:
azami server check-ready --config server.toml
```

Use the deployment's actual configuration path. For containers follow the
linked container procedure instead of launching a second server. After
readiness succeeds, choose exactly one Worker startup path. For foreground
use, start each client machine's Worker with its existing
configuration, for example `azami worker start --config worker.toml`.
Keep the foreground Worker terminal open. In terminal mode it announces a
ready connection and retries interruptions automatically; redirected output
and JSON suppress these notices. Verify the actual running build through its
startup `build_identity` record, not a new `--version` invocation. See
[running build identity](server.md#identify-a-running-server-or-worker).

For an existing 0.0.3-dev macOS login service, use the saved socket and
installation settings instead of starting a foreground Worker. With the
upgraded executable selected, for example:

```sh
saved_herdr_socket='[absolute Herdr socket recorded before uninstall]'
AZAMI_WORKER_PROVIDER_SOCKET="$saved_herdr_socket" azami worker install
azami worker status
```

If previously selected, also pass the same `--config` before `install`, and
`--working-directory` and `--executable` after it, as described in the
[service installation guide](../worker-service.md#install-and-inspect).
Require a running process and the expected **running** build, not just the
selected executable's version. Status currently leaves server connection
`unknown`: follow its log command to inspect connection diagnostics, then
check the pane observations below. On install or verification failure, stop
here, use `worker uninstall` and `worker status` to confirm the job stopped,
and resolve any timeout/conflict before retrying. Never start a second Worker.

In the configured Operator terminal, use the same Run ID as before:

```sh
azami --json pane list
azami run status --run 'RUN_ID'
```

Confirm the intended panes and seats. A pane's `seating.status` explains the
current observation: for `identity_pending`, complete a first turn in that
agent pane before refreshing; for `stale` or `unknown`, inspect the Worker and
pane first. `ready` does not guarantee a later seating write. Existing seats
and Tasks should remain; do not start a replacement Run to check the upgrade.

In the original coordinator pane, retaining its original Run and Member IDs:

```sh
azami member current
azami task reports 'TASK_ID' --run 'RUN_ID' --as-member 'COORDINATOR_ID'
azami inbox --run 'RUN_ID' --as-member 'COORDINATOR_ID'
```

Use an existing ID unchanged, even when it starts with `assignment:`. Verify
reports and outstanding work, then resume agents with corrected `--task`
instructions. Do not send a synthetic report just to test the deployment.
A missing Operator credential in an agent pane is not repaired by a Member
seat: run Operator commands in the configured Operator terminal. Values that
start with `-` use equals syntax, such as `--acceptance='--example'`; diagnostics
never echo submitted values. Compare `member current` with the original
Run and Member before continuing. With multiple seats, select the intended
one explicitly; with none, ask for seating rather than obtaining Operator
credentials. Later commands still require explicit selectors. See
[Member discovery](../member-current.md).

## Roll back deliberately

Before rollback, inspect work with the new `run status` and `task reports`
commands and resolve unknown creations under the newer toolchain with
unchanged original inputs. Stop agent commands and Workers, then the server.
For a managed 0.0.3-dev Worker, record its status/settings, uninstall with the
currently installed version and confirm `installed: false`, `loaded: false`,
`pid: null` before replacing any executable. A failure stops rollback; do not
start a second Worker.

On the server machine, verify the old binary's Ledger/schema/Event
compatibility. The rename alone requires no restore when the old reader
supports the current Ledger. If restoration is required, preserve candidate
data separately and restore the verified pre-upgrade backup through the
database's restore procedure. Restoration discards records written since
that backup; do not automatically replay or merge them.

Restore old server artifacts/configuration and matching old client
Worker/CLI binaries, launchers, scripts, Formation files and prompt commands.
Start the old server, check readiness with that version's commands, start
Workers, then resume agents. When returning to a service-capable 0.0.3-dev
build, reinstall with that old executable, the recorded socket and original
installation settings, using the install/status sequence above. Verify the
old running build and connection diagnostics before resuming. When returning
to v0.0.2, leave the service uninstalled and start only its foreground Worker
with the saved socket/config (`azami worker`, without `start`); v0.0.2 cannot
install a login service. See [return to a foreground Worker](../worker-service.md#return-to-a-foreground-worker).

Tasks created by the newer version remain readable by the older version,
with their stored `task:` IDs unchanged. Readability does not imply that
creation retries work across rollback: repeating the creation with the same
command ID and input on the older version returns `ledger_command_conflict`.
If this happens, do not create a new command ID or submit replacement work.
Inspect the recorded Run state and Task history with that version's read
commands to confirm whether the Task already exists before taking further
action.

## Planned Team-command cutover: finish old retries first

The Stage 1 Team CLI is a planned subsequent syntax cutover, governed by
[the authoritative command table](../../openspec/changes/rename-run-to-team/design.md#stage-1-authoritative-command-table).
Before adopting that implementation, finish every in-progress retry with the old
CLI, original command ID and original content. New command spellings use a new
intent version; they do not translate or replay old CLI command IDs. Do not create
a new ID to retry an operation whose outcome is unknown. Retain access to the old
CLI until those outcomes are resolved. Stored receipts and historical data remain
readable, but readability is not new-CLI replay compatibility.

Audit existing Member IDs self and coordinator before cutover; these become reserved
selector words. Resolve affected active work using the old CLI rather than rewriting
stored IDs. Follow the implementation's release notes for the actual availability
of the new commands; this planning note does not make them available today.
