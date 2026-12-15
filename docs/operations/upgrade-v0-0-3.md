# Upgrade to the Stage 1 Team CLI

## v0.0.3 rollout with Team names

1. Resolve old operations with their original version. Stop writes and back
   up the old ledger and configuration using steps 2 and 3 below.
2. Install matching v0.0.3 Server, Worker, and CLI builds. Configure the
   Server with a new SQLite file or an empty PostgreSQL database and
   initialize it using the [server deployment guide](server.md).
3. Follow step 5 for Server readiness and Worker startup. Pair Workers with
   the fresh Server according to the [setup guide](../getting-started.md),
   then create and verify named Teams with `team create NAME` and `team show`.
4. Keep the original ledger with its matching release for archived Tasks
   and reports. To roll back, stop the new deployment and restart the old
   Server with its original ledger and matching Worker and CLI builds.
   Preserve both ledgers independently.

## Earlier Stage 1 CLI cutover

The remaining procedure covers the pre-naming Stage 1 candidate. It is a
coordinated cutover from v0.0.2 or a pre-cutover 0.0.3-dev build to the Stage 1
Team CLI. Package version alone does not distinguish these development
builds. Verify the approved full commit and command help. Update Server,
Workers, and CLI together, including the Server on a remote host.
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
"$candidate" team create --help
"$candidate" task write --help
"$candidate" member add --help
"$candidate" help setup
```

Check the full commit and clean source state against the approved candidate
for a development build. For a release artifact, verify its published
checksum/provenance instead. `0.0.3-dev` alone is insufficient. Do not continue
if the candidate lacks these commands. Keep the old executable outside the
installation path so replacing it cannot overwrite the rollback copy.

## 2. Resolve old operations before changing the CLI

Pause new writes. Use the **old executable** and its existing credential flow
for these pre-upgrade inspections, not the new Stage 1 candidate:

| Installed old generation | Read commands in that old CLI |
| --- | --- |
| v0.0.2 | `azami status --run RUN_ID`; `azami assign reports TASK_ID --run RUN_ID --as-member MEMBER_ID` |
| Pre-cutover 0.0.3-dev | `azami run status --run RUN_ID`; `azami task reports TASK_ID --run RUN_ID --as-member MEMBER_ID`; `azami member current` |

Use that binary's help and recorded failure guidance if its development commit
predates one of these operations. These old spellings are only for finishing
old work; the Stage 1 CLI does not accept or redirect them.

Resolve every uncertain creation, report or membership operation with the
original CLI, command ID, actor, input and ordered selections **before** replacing
it. Membership changes use a new seating intent version. General writes still
match the original command ID and recorded content. A seated retry in Stage 1
requires a current verified seat in the source Team. If that Team has ended, the
CLI refuses the retry before writing. Ask the owning Operator to inspect the
record using `azami team show --operator --team TEAM_ID`.
Empty reports do not prove creation failed. Never create a new ID to bypass an
unknown outcome. Retain the old executable until all such outcomes are resolved;
if resolution is blocked, stop the cutover.

Audit active Member IDs named `self` or `coordinator`: these are reserved selector
words in Stage 1. Resolve affected active work and seating through the old CLI;
do not rewrite stored IDs. Keep exact Team/Task IDs, including `run:` and
`assignment:` prefixes. Complete this audit before updating Formation files,
scripts, installed skills or displayed instructions. Changing Formation bytes
changes creation intent even if its meaning appears equivalent. Other open work
can continue after a compatible coordinated upgrade; completing every Task is
not a storage requirement.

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

### Existing 0.0.3-dev Worker service

v0.0.2 has no Worker service installer. If you already use a macOS or Linux
service from a 0.0.3-dev build, follow the
[macOS](../worker-service.md) or [Linux service guide](../worker-service-linux.md) and use that original executable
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
azami team create --help
azami task write --help
azami help setup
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

Update scripts and agent instructions using the new forms:

| Earlier command | Stage 1 replacement |
| --- | --- |
| run start/status/end | team create/show/close |
| run seat --add | member add ROLE@LABEL |
| run seat --vacate / --reseat | member delete MEMBER / member move ROLE=MEMBER |
| member current | member show |
| report | task write |
| inbox | task list |
| task reports (or v0.0.2 assign reports) | task read |
| v0.0.2 assign create/close/cancel | task create/close/cancel |

There is no replacement for a mixed remove/add plan in one invocation. Delete
uses Member IDs, not the former Role input. Member mode is now the default;
remove actor selectors and use `--team` to narrow verified own seats. `--member`
selects a recipient/target only. Operator-capable actions require `--operator`
explicitly, and scoped Operator reads/writes require explicit targets. Replace
the old Team selector with `--team`, and v0.0.2 `--assignment` with `--task`.

Update public JSON consumers from `run_id`/`source_run_id` to
`team_id`/`source_team_id` and public Run-shaped error names to Team names.
For v0.0.2 also apply Task-shaped fields/codes (`task_id`, `task_ids`,
`member_has_open_tasks`). Numeric exits and retry classifications remain.
Stored Event names, payload fields, database columns, wire contracts and opaque
cursor contents are not migration targets. Existing `assignment:` and `run:`
IDs stay usable; new Task IDs use `task:` and new Team IDs still use `run:`.

Refresh bundled skills with `azami skills install` and `azami skills status` on
each client after binary replacement; preserve edited skills using the printed
conflict/backup guidance. Reinvoke the updated role skill in each agent.
Correct already delivered report instructions to `task write --team … --task …
--kind …` and incoming-work reads to `task list --team …`, keeping the original
work IDs and actual report body. This is for subsequent actions, never for
translating an unresolved old command retry. Worker restart cannot rewrite old
prompts. Do not resend deliveries or recreate Tasks to replace their wording.

## 5. Start the server, then clients

Install and verify the Stage 1 server before using Stage 1 CLI membership
writes. The new client sends seating intent v2; older servers only accept v1.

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

For an existing 0.0.3-dev Worker service, use the saved socket and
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

In the configured Operator terminal, use the same Team ID as before:

```sh
azami --json pane list --operator
azami team show --operator --team 'TEAM_ID'
```

Confirm the intended panes and seats. A pane's `seating.status` explains the
current observation: for `identity_pending`, complete a first turn in that
agent pane before refreshing; for `stale` or `unknown`, inspect the Worker and
pane first. `ready` does not guarantee a later seating write. Existing seats
and Tasks should remain; do not start a replacement Team to check the upgrade.

In the original coordinator pane, retaining its original Team and Member IDs:

```sh
azami member show
azami task read 'TASK_ID' --team 'TEAM_ID'
azami task list --team 'TEAM_ID'
```

Use an existing ID unchanged, even when it starts with `assignment:`. Verify
reports and outstanding work, then resume agents with the corrected Stage 1
instructions. Do not send a synthetic report just to test the deployment.
Use Member mode in agent panes. Run Operator-only operations in the configured
Operator terminal with explicit --operator; a rejection never switches authority. Values that
start with `-` use equals syntax, such as `--acceptance='--example'`; diagnostics
never echo submitted values. Compare `member show` with the original
Team and Member before continuing. With multiple seats, select the intended
one explicitly; with none, ask for seating rather than obtaining Operator
credentials. Writes require one verified acting seat; use --team to narrow it. Wait, close
and cancel require their explicit targets even when only one exists. See
[Member discovery](../member-current.md).

## Roll back deliberately

Before rollback, inspect work with the new `team show` and `task read`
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
seating retries work across rollback. Retrying a v2 membership command with a
v1 client can return `ledger_command_conflict`. General writes still compare
recorded content when the original actor can be verified.
If this happens, do not create a new command ID or submit replacement work.
Inspect the recorded Team state and Task history with that version's read
commands to confirm whether the Task already exists before taking further
action.
