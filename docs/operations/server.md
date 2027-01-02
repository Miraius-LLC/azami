# Server deployment

This guide uses Azami v0.0.3. Use the
[v0.0.2 operations guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/operations/server.md)
with v0.0.2. When upgrading from an earlier build, resolve uncertain writes
with the original CLI and follow the [upgrade procedure](upgrade-v0-0-3.md).
Use deployment files from the same version as the executable.

For a first Team with SQLite, follow [Getting started](../getting-started.md).
Use this guide to start the server with PostgreSQL, connect a Worker over
HTTPS, or deploy a container on a Linux host.

## Database and startup

Use one database per deployment. For SQLite, use a persistent path in a
writable directory on a local filesystem. Run one Server per SQLite Ledger.
Startup enables write-ahead logging (WAL) after verifying or initializing
the Ledger. Keep its `-wal` and `-shm` sidecars in the same directory. Use
the [backup and verification procedure](upgrade-v0-0-3.md#back-up-the-ledger-for-every-cutover-or-replacement)
before switching builds or databases.

Use PostgreSQL 19 for a PostgreSQL deployment. Keep the connection URL
private. [Configure and start PostgreSQL deployments](#start-with-postgresql).

### Stop or restart a local Server

On Linux and macOS, run these commands on the Server host as its service
user. Use the same deployment file and Ledger environment as the running
Server. These commands require a Ready Server with local enrollment
administration configured. Use the service manager, container runtime,
or send SIGTERM to the foreground process when those commands are unavailable.

```sh
azami server stop --config server.toml
azami server restart --config server.toml
```

For a foreground Server, stop drains requests and exits. Restart drains
requests and starts the executable installed at the original launch path,
with the same arguments, environment and working directory. A replacement at
that path is used. If the executable cannot start during the check before
draining, the running Server keeps serving. The response acknowledges the request.
If no Server is running, stop and restart report it without waiting for one to start.
Check the process or logs for shutdown and use `azami server show` for readiness.
If startup reports that another Server is already running, use
`azami server show` with the same deployment configuration before starting
another process with that local enrollment directory.

Under a service manager, its restart policy still applies when the Server
exits. Use the service manager to leave the service stopped or change its
settings. For containers, use the container runtime to stop, restart, or
replace the container. A command issued inside a container with access to
the private socket controls only that Server process. Its restart uses the
same container and image.

### Replace the server

For the public v0.0.3 [upgrade](upgrade-v0-0-3.md), use a fresh Ledger and
matching server, Worker, and CLI builds. Archive the old deployment first.
Reuse a development Ledger only when the replacement build explicitly supports it.
Verify a backup before switching and use a separate empty database if
reuse is uncertain. Startup checks the migration version, checksum, and
required baseline schema before opening an existing Ledger.

For a development Server-only replacement with approved Ledger reuse:

1. Keep Teams open and leave Workers and agent sessions running. Stage the
   pinned replacement at the existing origin and use an already verified
   backup. If a new backup is required, stop the source Server and any
   other Ledger writers, then [capture and verify it](upgrade-v0-0-3.md#back-up-the-ledger-for-every-cutover-or-replacement)
   before switching. Test both the new build and the build you would roll
   back to against a disposable copy. Check the older build after startup and
   representative writes, including any Event version it activates. If
   only a compatible roll-forward build can read the resulting Ledger,
   prepare that build before switching.
2. Send the previous Server a normal shutdown signal and wait for it to
   exit. Start the staged Server at the same origin with the approved
   Ledger and existing enrollment. Keep one Server accepting requests.
3. Check Server readiness, authenticated API access, and Worker reconnection
   with a current observation. The new subscription can reoffer eligible
   Deliveries that still lack input permission. Workers forward saved
   hook Receipts using their original Command IDs. Verify that normal
   work and its evidence converge before declaring the replacement healthy.
4. If a command's outcome is uncertain, inspect the original Task,
   Report, or Delivery before retrying with the same identity and input.
   See [Report recovery](../conventions/cli.md#report-recovery). Use the
   verified fallback for the current Ledger if replacement fails.
   Restoring a pre-switch backup recovers the earlier state and requires
   a separate decision about writes accepted after that backup.

A single-server replacement has a request gap. The
[development replacement trial](../experiments/server/develop-server-swap.md#results)
observed command failures and an incompatible previous reader even with
automatic Worker recovery. Verify the zero-failure criterion for the
intended deployment before treating the procedure as unattended.

### Upgrade from v0.0.1 to v0.0.2

For the historical in-place upgrade and restore policy, use the
[v0.0.2 operations guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/operations/server.md#upgrade-from-v001-to-v002).

### Startup migrations

The v0.0.3 Server initializes baseline 0001 on a separate empty
SQLite or PostgreSQL destination. Startup verifies the current baseline
before opening it. Startup refuses an incompatible, unrelated, or
incomplete database. A matching baseline can still open an older
deployment's Ledger, so verify the separate destination for v0.0.3
before starting.
See the [Ledger cutover decision](../adr/0013-fresh-ledger-release-cutover.md)
before replacing an existing deployment.

Startup uses one 11-second deadline for database connection, locks,
checks, and baseline SQL. PostgreSQL checks that its baseline estimate
fits the remaining time and applies the remaining time to lock and
statement timeouts. SQLite inspects the destination after
`BEGIN IMMEDIATE` and uses the remaining time for inspection and SQL.

If the deadline expires before commit begins, startup awaits rollback,
reports `ledger_migration_timeout`, and stays unready. Once commit or
rollback begins, the Server awaits the result outside the deadline. If
a commit acknowledgment is lost, the Server checks the same destination
under the migration lock on a new connection or the next invocation.
Follow the [cutover recovery procedure](upgrade-v0-0-3.md#roll-back-deliberately)
to return to the previous Ledger and its original build.

When startup cannot use its settings, it exits with status 78 and names the
configuration file or setting, with the line where available. It never shows
the values. Correct the setting and run `azami server show config` with the same
startup settings. When the API or health check port is in use, startup reports
`listener_address_in_use` with the port and exits with status 1. Stop the
program that uses it or choose another port.

When startup reports
`ledger_unavailable`, use its `cause` and retry guidance to check the Ledger
connection. See [failure codes and recovery](../conventions/cli.md#failure-codes-and-recovery).

For `ledger_unrecognized`, check the configured file or schema and preserve
the existing data. To start a fresh Ledger, select a new SQLite file path
or an empty PostgreSQL schema. PostgreSQL pins the selected schema for
initialization and runtime. In the standard default search path an
accessible same-named role schema takes precedence over `public`. If an
explicitly selected schema is missing or inaccessible, correct the
connection settings before retrying.
For `ledger_reader_incompatible`, a newer Server has activated records that
this version cannot read. Start that Server version or a later one on the same
Ledger. The refused startup does not change the Ledger.

For `ledger_generation_incompatible`, open the old Ledger with the Server
release that wrote it. Select a separate empty destination for v0.0.3. For `ledger_history_invalid`, verify the database setting and
recover from a verified backup if the history has changed. SQLite performs
normal journal recovery when opening a database.

Review the release upgrade instructions and back up the Ledger before replacing
the Server. Startup applies supported migrations using that deployment's
configuration before reporting readiness:

Start the Server in one terminal and check it from a second terminal on
the same host, using the same configuration and environment.

```sh
azami server start --config server.toml
```

```sh
azami --json server show --config server.toml
```

A successful check returns `result.readiness: "ready"`.

### Coordinator guide migrations in earlier development builds

Use the original development build for SQLite migration 0016 or PostgreSQL
migration 0012. The [historical migration rehearsal](https://github.com/Miraius-LLC/azami/blob/81a3aa72b8736e1f9409259e75e1fa386f02f11e/docs/operations/server.md#rehearse-coordinator-guide-migrations)
records the procedure and restore checks for those Ledgers.

### Roll back detailed delivery deferrals

For an approved Ledger reuse, verify that the fallback supports all
activated Event versions. Reader agreement can activate
`delivery_deferred` v3 or v4 and `message_notice_retry_scheduled` v2
before the first event of that version is written. To return to a build
that cannot read the current Ledger, use the
[backup restore procedure](#restore-a-ledger-backup) and reconcile writes
made since the backup.

### Check readiness

Check readiness from the server host with
`azami server show --config server.toml`. Run the check inside the
server container for container deployments. The command calls `/readyz` on
the loopback health listener. The probe succeeds after startup while the
server has a current Ledger reader lease and a Ledger query completes
within the probe deadline. The 30-second reader lease normally renews
every 10 seconds. Each probe allows one second for the Ledger query. After startup, check the server log for database
reachability and reader renewal errors when the probe fails. A later
probe can succeed if the database recovers while the server is still
serving. If the server exits after a failed renewal, restore database
access and start it again. The `/livez` endpoint reports process
responsiveness independently of the Ledger. If the probe reports
`readiness_starting` or another failure, use the
[CLI recovery guidance](../conventions/cli.md#failure-codes-and-recovery).

A fatal renewal logs one `ledger_reader_renewal_failed` event with a failure
code, the last observed stage, and the elapsed time and starting budget when
known. A wait at `commit` identifies this renewal's last stage. It does not
establish that the database committed or that a nearby slow SQL warning came
from the renewal. A failed transaction body can instead stall at `rollback`.
The server process exits with status 1 for fatal renewal failures.

For a container, check the Docker daemon that ran the affected container. Use
its ID and the time window from the shutdown log:

```sh
docker events --since '2026-12-14T07:09:40Z' --until '2026-12-14T07:10:00Z' \
  --filter type=container --filter container=CONTAINER_ID --filter event=die
```

Match the timestamp and read the event's `exitCode`. If the matching event or
exit code is missing, the container exit status is unknown. The current state
of a restarted container only describes the current run.
See [Docker's event reference](https://docs.docker.com/reference/cli/docker/system/events/).

Run `azami server show` in the target server's loopback environment with its effective
configuration. `AZAMI_HEALTH_PORT` overrides the file's `health_port`. For
example, with the container's server configured to listen on health port 17421:

```sh
docker exec -e AZAMI_HEALTH_PORT=17421 CONTAINER_ID \
  azami server show --config /run/azami/server.toml
```

A successful probe confirms the current lease and database response. If the
listener has already closed, inspect the server log for the shutdown reason.

After a replacement, check that the Worker has reconnected and that
the intended panes have current observations before assigning new work.
A running process in `azami node show` does not establish connectivity.
Use its log guidance to find `worker_reconnected` after
`worker_connection_lost` for the same process and incident. Then use
`azami --json pane list` from a verified window to check current
observations. Check Delivery evidence separately for any work in flight.

### Start with PostgreSQL

Provision a PostgreSQL 19 database for Azami. Give its database role
access to the database and permission to create the Ledger tables and
indexes in the target schema. Use a persistent database for a deployment
you want to keep. Take a backup before upgrading an existing Ledger.

Use the [standalone server configuration](#configuration-files) and set
`database_url` to the PostgreSQL connection URL. This loopback example
uses a placeholder password. Protect the file and supply the actual
database credentials through your deployment's protected configuration.

```toml
listen = "127.0.0.1:7420"
health_port = 7421
database_url = "postgres://azami:REPLACE_ME@127.0.0.1:5432/azami"
```

For PostgreSQL on another host, use its direct connection URL and verify
the server's identity. Set `sslmode=verify-full` and specify the trusted
CA file with `sslrootcert`. Use the database server's certificate name
in the URL. For example, replace the host, password, and CA path in:

```toml
database_url = "postgresql://azami:REPLACE_ME@db.example.com:5432/azami?sslmode=verify-full&sslrootcert=/etc/azami/postgres-ca.pem"
```

Keep the CA file readable by the Azami server process. For a container,
use the mounted CA path as seen inside the container. Without an explicit
mode, SQLx defaults to `prefer` unless `PGSSLMODE` overrides it. That
default can fall back to plaintext even when the Azami API uses HTTPS.
This release retains the existing default because forcing verification
at startup would prevent existing deployments without the matching CA
and certificate name from starting. Configure verification explicitly
for remote databases before deploying.

Percent-encode reserved characters in the URL's user name, password, and
query values. Keep the URL out of command arguments and shared logs.

To use the Formation CLI, add the [API certificate and key](#remote-access)
and [local enrollment settings](#local-enrollment-administration) to the
same file. Enrollment requires HTTPS even on loopback. Follow the
[startup and readiness checks](#startup-migrations).

### Diagnose a slow Ledger writer

The Server logs `ledger_writer_slow` for acquisition waits and holds of at least one second on SQLite and PostgreSQL. Compare `entry`, `phase` and `elapsed_ms` across records using `timestamp_unix_ms`, the time the interval ended.
An acknowledged hold ends with `commit` or `rollback`. When `elapsed_lower_bound` is true, the Server could not observe that boundary. The diagnostic omits database values and can be dropped if the log queue is full.

For each record, the observed interval runs from approximately
`timestamp_unix_ms - elapsed_ms` through `timestamp_unix_ms`.
A system clock adjustment during the interval can shift the start.
A `hold` from 10,000 to 11,500 ms overlaps an `acquire` from 10,200
to 11,550 ms, so the hold's `entry` is a candidate for that wait.
Compare records from the same Ledger. Successive short holds,
holds without an observed end, and missing records can leave the
holder unknown. Confirmed timestamps reflect when the Server received
the database response.
The timers cover SQLite `BEGIN IMMEDIATE` and PostgreSQL's transaction
advisory lock. Pool checkout, PostgreSQL's migration session lock,
and implicit writes such as a Worker display-name update are outside
these timers.

When native Delivery runs out of time before input, find
`native_delivery_deadline` in the Worker log by `delivery_id`. Its
`stage` is the last step reached. `before_adapter` means the Worker
received Begin's acknowledgement and timed out before calling the input
adapter. A `permit_remaining_ms_at_ack` of zero means less than one
millisecond remained. If the record says `admission_unconfirmed`, follow
its check command before resending. A macOS Claude foreground retry that
exhausts its own budget appears in the selection diagnostic while time
remains in the overall Delivery budget.

For each Bind or Begin interval, add `bind_start_offset_ms` or
`begin_start_offset_ms` to `started_at_unix_ms`, then add `bind_ms` or
`begin_ms` to get the end. The durations include the RPC round trip.
Begin also includes any existing admission retries. Compare each interval
with Server `ledger_writer_slow` entries of the matching operation. For
example, a Begin from 10,120 to 11,920 ms overlaps a Server interval
from 10,300 to 11,700 ms with `phase=acquire` and an `entry` ending in
`::append_delivery_input_with_guard`. That entry is a candidate for the
wait. Bind uses the shared `append_command_with_admission` entry.
The Server records have no Delivery ID, so
concurrent requests can overlap. Only use the overlap to narrow candidates
when the clock difference is known and materially smaller than the
overlap. A missing writer record leaves the cause open because waits
under one second and dropped records are absent. A null Worker timing
means the step or acknowledgement was absent. The Worker diagnostic
omits input text, credentials, and pane contents.

## Configuration files

Server startup and inspection read `/etc/azami/config.toml`, then
`azami/config.toml` under an absolute `XDG_CONFIG_HOME` or
`$HOME/.config`. These files contribute listener settings from the
version 1 `[server]` table. Existing unversioned server-only files
remain readable. See [global TOML migration](../configuration.md#migrate-unversioned-global-toml)
to convert an existing file to the shared format.

```toml
version = 1

[server]
listen = "127.0.0.1:7420"
health_port = 7421
```

An explicit deployment file is applied after the global files. Select
it with `--config` or `AZAMI_CONFIG`. The command option takes
precedence and the selected file must exist. The deployment file
retains the standalone server format, with listener keys at the root.
The deployment's working directory is the base for relative SQLite and
PEM paths. Absolute paths make the same file easier to use from another
terminal or service.

| Setting in the deployment file | Override | Default |
| --- | --- | --- |
| `listen` | `AZAMI_LISTEN` or `--listen`. Use `--bind-address` to replace only the host. `PORT` replaces the port even when a listener flag is set. | `127.0.0.1:7420` |
| `health_port` | `AZAMI_HEALTH_PORT` | `7421` on IPv4 loopback |
| `tls_cert`, `tls_key` | `AZAMI_TLS_CERT`, `AZAMI_TLS_KEY` | Unset. Supply both for HTTPS. |
| `database_url` | `AZAMI_DATABASE_URL` | `sqlite://azami.db?mode=rwc` for a loopback API. Other binds require an explicit URL. |

The reference image sets `AZAMI_REQUIRE_POSTGRES=1` and requires a
PostgreSQL URL. Its command supplies `--bind-address 0.0.0.0`.

Deployments using the v0.0.1 working-directory lookup should move
`.azami/config.toml` to a protected location outside the repository and
pass its path to startup. Verify readiness with the
same file. See [repository policy](../configuration.md#repository-policy)
for workflow and verification settings.

Tuning keys belong at the root of the explicit deployment file. Keep
their defaults unless you have a measured reason to change them.

| Key | Default | Scope |
| --- | ---: | --- |
| `formation_entry_capacity` | 1024 | Separate limits for delivery-write proofs, other shared-entry proofs, open Report readers, and running delivery writes including wake retries. A full group returns a temporary failure. |
| `member_credential_ttl_ms` | 1800000 | Member credential lifetime. Accepts 1–7200000 ms. |
| `worker_lease_timeout_ms` | 20000 | Worker lease duration. Must exceed the Worker's heartbeat interval. |
| `delivery_input_lease_ms` | 5000 | Native input admission lease. Accepts 1–60000 ms. |
| `delivery_input_grace_ms` | 1000 | Grace after the native input lease. Accepts 0–60000 ms. |

## Metrics

Scrape `http://127.0.0.1:7421/metrics` from the server host, using the
configured health port if it differs. For a container deployment, run the
scraper in the server's network namespace. The endpoint exposes readiness
and ledger reachability counters without querying the database on a scrape.
See [Metrics](../architecture/metrics.md#available-server-metrics) for
the counter names and labels.

## Remote access

A non-loopback API listener requires an explicit database URL, TLS, and
[local enrollment administration](#local-enrollment-administration). Use a
full PEM certificate chain and its matching private key. The certificate
must cover the DNS name in the client's HTTPS origin. Keep the API and
loopback health listeners on separate ports. Worker credentials are issued
through enrollment.

### Connect a Worker on another machine

Install matching Azami builds on the Server and for each OS account
that will request or approve enrollment or connect to the Server.

1. On the Server host, set the reachable API address and port in `listen`,
   and the certificate and private key paths in `tls_cert` and `tls_key`.
   Set `database_url` explicitly and configure
   [local enrollment administration](#local-enrollment-administration). Start the Server and
   [check readiness](#check-readiness) on its host. Use the same HTTPS
   origin, including any nondefault port, on the requesting and approving
   machines. The commands below use `https://server.example.com:7420`.
2. Follow [approval-code registration](../getting-started.md#register-with-a-live-approval-code)
   from the account that will run the Worker. That guide covers private CA
   trust, request approval, and registration recovery.
3. Use `azami node show` to verify the [managed service](../worker-service.md#install-and-inspect).
   To run a foreground Worker instead, stop the managed Worker first.
   [Open Codex for seating](../getting-started.md#open-codex-for-seating)
   and check the window from that conversation:

   ```sh
   azami --json pane list
   ```

   On macOS or Linux, match the pane's Node ID to the one reported during
   enrollment. On Windows, check the Node ID with `azami node show` and look
   for the pane marked `"is_self": true`. Check
   [Worker logs](#read-worker-logs) if the expected pane does not appear.

For TLS failures, check the DNS name, certificate validity, certificate
chain, and operating-system trust in the private CA for the exact origin.

After enrollment, you can [set a Worker display name](../configuration.md#set-a-worker-display-name)
so coordinators can identify the machine from an authorized Member seat.

#### Worker connection notices

When stdout and stderr are both terminals and JSON mode is off, the Worker
prints `Worker connected and running. Keep this terminal open. Press Ctrl+C
to stop.` after its connection and local initialization succeed. Keep that
terminal open while the Worker is needed. If it cannot connect initially,
it says `Worker is not connected yet. Retrying automatically.` and gives the
same keep-open guidance once.

After a connection interruption, the Worker retries automatically. It prints
`Worker connection interrupted. Waiting for a stable connection.` once,
then `Worker connection restored and running.` after the latest initialized
connection remains up for two seconds. Diagnostic logs still show the
individual transport events. Press Ctrl+C to stop; `Stopping Worker...`
means shutdown has begun and pending work may still be draining. The process
exit and existing diagnostics indicate the outcome. These notices use your
selected English or Japanese display language. Redirecting either output
stream or using `--json` suppresses the notices without changing diagnostics.
No service is installed automatically.

#### Read Worker logs

The Worker writes connection diagnostics to standard error. A foreground
Worker shows them in its terminal. For a managed process, use the launcher's
standard-error capture. Azami does not create a Worker log file by default.
To append diagnostics to a file from a shell, run:

```sh
azami worker start 2>>worker.log
```

Look for JSON events at the `info` level:

- `worker_connection_lost` records when an established connection ended and
  gives a safe `reason` code.
- `worker_reconnect_attempt` records the attempt number and the completed
  `backoff_ms`. It is emitted for attempts 1, 2, 4, 8, and so on.
- `worker_reconnected` records when a new Delivery subscription opened and
  how long the Worker was disconnected in `disconnected_ms`.

Each record has a `timestamp_unix_ms` value. The duration uses a monotonic
clock. The records omit server addresses and credentials.

## Deploy a container

The Compose reference and long-running `docker run` example below use
`unless-stopped` so the server returns after Docker restarts, including a
host reboot when Docker Engine starts at boot without login. A manually stopped container
stays stopped. Resume it after maintenance. One-off configuration and
DNS-check containers do not use this policy. Docker Desktop starting
at login is not login-free boot; arrange Engine startup and database/mount
availability on the server host. Always check readiness after startup.
See [Docker restart policies](https://docs.docker.com/engine/containers/start-containers-automatically/).

Use a Linux amd64 Docker host that can reach an external PostgreSQL 19
database. Prepare the [database and schema permissions](#start-with-postgresql)
before starting the container. The image binds to all container
interfaces, so both startup paths require the
[direct TLS and bearer authentication configuration](#remote-access),
even when the published host port is bound to loopback. For remote
access, publish the API on an address reachable by the intended clients.

When publishing on a specific host address, wait until that address is
assigned before starting the container. For example, on a systemd host,
use `Wants=` and `After=` for the service that configures the address, and
use a bounded `ExecStartPre=` check that succeeds only when the address
is present. If the container runtime starts the container at boot, put
the wait before the runtime starts. A port bind failure can prevent the
container from starting, leaving its restart policy inactive.

Before starting the Server, set `db_host` to the host name from
`database_url`. Use the lookup below to check that name on the container
network. Loopback (`127.0.0.1` or `localhost`) inside a container refers
to that container. Use a database hostname reachable from the container,
even when the database runs on the Docker host.

Keep the deployment TOML, certificate files, registry settings, host
addresses, and credentials in protected files outside the source checkout.
Mount the standalone TOML at `/run/azami/server.toml` and the PEM directory
at `/run/azami/tls`, both read-only. Use the container paths in the TOML
for `tls_cert` and `tls_key`. Grant the container's UID/GID 10001 read
access to the files and traversal access to their directories. Restrict
access to the TOML and private key. Publish only the API port.

For a container using PostgreSQL with `sslmode=verify-full`, place the
database server's trusted CA certificate in the host PEM directory
mounted above. For example, put `postgres-ca.pem` there and set
`sslrootcert=/run/azami/tls/postgres-ca.pem` in `database_url`. Keep
the database host name consistent with its certificate and grant the
container user read access to the CA certificate.

Set `enrollment_admin.runtime_directory` to `/run/azami/admin` for
either startup path. Both examples mount that directory as a private
tmpfs for UID/GID 10001.

For both startup paths below, follow the server log in a separate
terminal. Wait for `Server listening` from the current startup, then
run the readiness probe. Stop following the log with Ctrl+C. If the
process exits or logs a startup error before listening, investigate
using the [startup guidance](#check-readiness).
After a host reboot, run the `azami server show` probe for your
startup path below from inside the running container.

After readiness succeeds, set `AZAMI_SERVER_URL` in the requesting terminal
to an HTTPS origin using the certificate's DNS name and the client-facing
port. Use the same origin for the Worker. When publishing on loopback,
arrange for the certificate name to reach that bind from the local
client or use a TCP forwarder.

For a private CA, follow [the system trust step](../getting-started.md#register-with-a-live-approval-code).

Follow [approval-code registration](../getting-started.md#register-with-a-live-approval-code).
Approve from inside the running container using its
[local administration endpoint](#local-enrollment-administration). Use
`azami node show` on the Worker host to check the installed service.

### Docker Compose reference

Use [deploy/compose.yaml](../../deploy/compose.yaml) with the published
release image. Obtain the version tag and SHA-256 registry digest
from the release image reference. While a published image is pending,
follow [Build and run from source](#build-and-run-from-source).

Set these values in a Compose interpolation file, such as `deployment.env`.
Use the registry repository, tag, and 64 hexadecimal digits from the release
image reference.

| Variable | Value |
| --- | --- |
| `AZAMI_IMAGE_REPOSITORY` | Registry and repository, without the tag or digest |
| `AZAMI_IMAGE_TAG` | Release tag |
| `AZAMI_IMAGE_SHA256` | Digest without the `sha256:` prefix |
| `AZAMI_SERVER_CONFIG` | Absolute path to the server's TOML file |
| `AZAMI_TLS_DIR` | Absolute path to the PEM certificate and key directory |
| `AZAMI_API_HOST` | Host IP for the published port, default `127.0.0.1` |
| `AZAMI_API_PUBLISHED_PORT` | Host API port, default `7420` |
| `AZAMI_API_PORT` | Container API port, default `7420`. Keep it distinct from the configured health port. |

The default host bind makes the API available to a local forwarder. To
expose it directly to authorized remote clients, set `AZAMI_API_HOST` to
the host IP on the intended network. An external TCP forwarder can pass
TLS through to Azami, preserving certificate validation, HTTP/2 ALPN, and
bearer authentication. Tailscale Serve in raw TCP forwarding mode is one
example. The Server administrator is responsible for obtaining and renewing the
certificate, preserving key permissions, and restarting the server to load
renewed files.

Use the Compose file from the release checkout or copy it to the
deployment host. Point `-f` and `--env-file` at the files on that host.
Use the same Compose project for each release replacement.

```sh
compose_server() {
  docker compose --env-file deployment.env -f deploy/compose.yaml "$@"
}
compose_server config --quiet && compose_server pull server
```

Check the database host name from a one-off container for the `server`
service.

```sh
compose_server run --rm --no-deps --pull never --entrypoint getent server hosts "$db_host"
```

If the lookup fails, configure reachable DNS or add an `extra_hosts`
entry for `server` in a protected Compose override outside the checkout.
When using an override, add its `-f` option after the base file in
`compose_server`. Repeat the lookup before continuing.

Before stopping the previous Server, validate the deployment configuration with
the replacement image:

```sh
compose_server run --rm --no-deps --pull never -T server show config --bind-address 0.0.0.0
```

Use an empty Ledger for first startup. For a replacement, continue once
the old Server is stopped and you have verified the backup as described in
[container replacement](#replace-a-container-or-switch-to-a-published-image).
Compose probes readiness inside the container.

```sh
compose_server up -d --no-build --pull never server
compose_server logs --follow server
```

After `Server listening` appears, check readiness.

```sh
compose_server exec -T server azami server show
```

### Restore a Ledger backup

Stop the original Workers and all Server writers. Keep the original Ledger
and Worker state. Use the [backend-specific backup and restore commands](upgrade-v0-0-3.md#back-up-the-ledger-for-every-cutover-or-replacement)
to restore to a separate destination. Point the matching Server build at
that destination and verify the records with Workers still stopped.

For an older backup, compare original Command IDs and receiver-side
evidence for work after the cutoff. If the source could still deliver
after the cutoff, also wait until five minutes have elapsed **since the
cutoff** so a restored pending private Message notice can expire. Reconcile
other Deliveries separately. Keep uncertain Commands and Deliveries for
inspection before creating any replacement work.

Before reopening an unplanned restore to clients, complete the
[enrollment recovery reset](#enrollment-after-server-replacement-or-restore).
For a planned restore with a final backup after shutdown and no unresolved
delivery, verify the restored copy and reconnect its existing Workers.
Restarting on the same Ledger needs neither a restore nor a reset.

### Local enrollment administration

On Linux or macOS, create a canonical, absolute runtime directory with
mode `0700`, owned by the account that runs the Server. Add the
`enrollment_admin` table to the protected explicit deployment file.
Set `runtime_directory` to that directory, `https_origin` to the public
HTTPS origin used by requesters, and `bootstrap_sha256` to the 64-digit
hexadecimal SHA-256 digest of a separate bootstrap credential. Keep this
value in the protected Server file. To generate a fresh digest, run
`openssl rand -hex 32 | openssl dgst -sha256` in a private terminal and
copy the 64 hexadecimal digits.

```toml
[enrollment_admin]
runtime_directory = "/absolute/private/azami-admin"
https_origin = "https://server.example.com:7420"
bootstrap_sha256 = "REPLACE_WITH_64_HEXADECIMAL_DIGITS"
```

Use the same Server account and deployment file when administering
enrollment. An incorrect UID, deployment file, instance, or origin
cannot administer the registry. Local processes with the same effective
UID share this authority. Separate service UIDs are required where
deployments need an OS-enforced account boundary.

```sh
azami server node add --config server.toml
```

For the release container, give UID and GID 10001 a private writable
runtime directory, such as a tmpfs mounted with
`uid=10001,gid=10001,mode=0700`. Keep the deployment file and TLS mounts
read-only and use `docker exec --user 10001:10001` to run the local
administration command inside that container. Publish only the regular
HTTPS API. The Server fails before Ready if the private endpoint cannot
be established.

Use `azami server node list --config server.toml` to inspect active Nodes,
their saved display names and active coordinator seats, and open registration
requests. Use `azami server node cancel ATTEMPT_ID --config server.toml` to
cancel a registration request. Use `azami server node delete NODE --config server.toml`
to revoke a Node. Run the printed `azami member move` commands from new windows
on enrolled Nodes to recover the affected coordinator seats.

During a Server replacement, the `azami server node` commands wait up to 10 seconds
for the same deployment to return. If it does not, retry the command after
`azami server show` reports that the Server is ready.

### Enrollment after Server replacement or restore

Enrollment by approval code requires verified TLS and a Server administrator
who can approve the request. A server restart expires unapproved codes by default.
Run the same `azami node add SERVER` command again to
request a fresh code. Requests already approved can still complete, and
active credentials remain valid.

After deliberately creating a fresh Ledger at the same HTTPS origin,
run `azami node delete` on each affected Worker account. The
command removes the local login service and the saved credential for that
origin without contacting the Server. Follow the displayed `azami node add SERVER`
command and approve the new enrollment to restore the login service. New Receipts use the new Node's queue, and evidence for
the previous Node remains in its own queue.

Use `azami node add SERVER --replace` for credential replacement
on a reused Ledger when the previous credential still proves the Node.

To keep unapproved codes valid across restarts or planned server
replacements, set `enrollment_code_key` in the protected deployment
configuration. This is the secret the server uses to look up approval
codes. Use 32 random bytes encoded as 64 hexadecimal digits. The Ledger
stores only the key ID. Set this key before initial startup or during a
planned replacement. Keep the same key and bootstrap configuration to
retain unapproved requests across that replacement.

For a planned replacement, stop all writers and transfer the final Ledger
or a verified copy made after shutdown. Carry the protected configuration
forward and record the source, target, and verification in the replacement
record. Restarting against the same Ledger needs no recovery setting.

When restoring a backup outside a planned replacement, stop every Server that
uses the same Ledger before starting recovery. Run only one Server in
recovery mode until the reset has completed. Running multiple Servers
against a shared Ledger is outside the scope of the initial release.

1. Set `enrollment_recovery_required = true` in the protected deployment
   file before starting the replacement. Set a fresh
   `enrollment_admin.bootstrap_sha256`. Keep Workers stopped.
2. Run `azami server node delete --all --config server.toml` locally. A
   confirmed response means the reset committed. A matching retry after
   a lost reply confirms that same reset. The reset revokes restored
   Client and Worker registrations and closes pending approvals. Team history remains in the Ledger.
3. Clear `enrollment_recovery_required` and restart with the same
   replacement bootstrap configuration. Startup refuses to reopen a
   registry awaiting reset. Verify that a restored credential is refused
   and record the result before re-enrolling devices. Previously retired
   bootstrap authorities are refused on subsequent resets.

If startup refuses the enrollment settings, the message gives the setting
to correct and JSON reports one of these causes.

| Cause | What to do |
| --- | --- |
| `enrollment_reset_required` | Complete the steps above from step 1. |
| `enrollment_reset_bootstrap_mismatch` | Restore the `bootstrap_sha256` used for the reset. |
| `enrollment_bootstrap_reused` | Restore the current `bootstrap_sha256`, or set the digest of a new credential. |

### Build and run from source

Before a release image is published, build from a clean checkout on a
Docker host with Buildx. Set `revision` to the approved full commit ID
and `artifact_dir` to an existing protected directory outside the
checkout. Run the following from the repository root.

```sh
(
  set -eu
  umask 077
  test "$(git rev-parse HEAD)" = "$revision"
  test -z "$(git status --porcelain --ignored)"
  image_tag="azami-server:git-$revision"
  docker buildx build --platform linux/amd64 --load \
    --file apps/azami/Dockerfile \
    --label "org.opencontainers.image.revision=$revision" \
    --build-arg "AZAMI_BUILD_COMMIT=$revision" \
    --build-arg AZAMI_BUILD_SOURCE_STATE=clean \
    --tag "$image_tag" .
  docker image inspect --format \
    '{{.Id}} {{.Os}}/{{.Architecture}} {{.Config.User}} {{index .Config.Labels "org.opencontainers.image.revision"}}' \
    "$image_tag"
  docker image save --output "$artifact_dir/azami-server.tar" "$image_tag"
  cd "$artifact_dir"
  sha256sum azami-server.tar > azami-server.tar.sha256
)
```

Transfer the archive and checksum to a protected directory on the Docker
host over an authenticated channel such as SSH. Send the commit ID,
image ID, and archive checksum in the deployment record so the receiving
operator can verify the transfer. The archive contains the image layers.
Keep the deployment TOML and PEM files out of the build context and
transfer them separately through protected configuration.

On the deployment host, change to the directory containing the archive
and checksum file. Compare the received checksum with the deployment
record, then verify the file and load the image. Set `revision` from the
record before inspecting the image.

```sh
sha256sum --check azami-server.tar.sha256 &&
  docker image load --input azami-server.tar &&
  docker image inspect --format \
    '{{.Id}} {{.Os}}/{{.Architecture}} {{.Config.User}} {{index .Config.Labels "org.opencontainers.image.revision"}}' \
    "azami-server:git-$revision"
```

Verify the loaded image ID and commit against the deployment record,
and verify that the output includes `linux/amd64` and `10001:10001`.
For a development build, also confirm that the executable reports the same
commit with `docker run --rm --pull=never --entrypoint azami IMAGE_ID --version`.
A stable version prints only its version number.
Set `image_id` to the verified image ID, including the `sha256:` prefix.
Set `config_path` and `tls_dir` to the absolute paths prepared above.
Set `enrollment_admin.runtime_directory` in the Server TOML to
`/run/azami/admin`, the private runtime mount used below.
Set `api_host` to the host IP reachable by authorized clients and
`published_port` and `api_port` to the host and container API ports.
Choose a unique `container_name` for this replacement so the previous
stopped container can be retained for rollback.

```sh
run_local_image() {
  docker run --pull=never --platform linux/amd64 \
    --env AZAMI_CONFIG=/run/azami/server.toml \
    --env "PORT=$api_port" \
    --tmpfs /run/azami/admin:uid=10001,gid=10001,mode=0700 \
    --mount "type=bind,source=$config_path,target=/run/azami/server.toml,readonly" \
    --mount "type=bind,source=$tls_dir,target=/run/azami/tls,readonly" "$@"
}
```

Check the database host name from the local image.

```sh
run_local_image --rm --entrypoint getent "$image_id" hosts "$db_host"
```

If the lookup fails, configure reachable DNS or pass `--add-host` with
the database host mapping before `"$image_id"` in each `run_local_image`
call. Repeat the lookup with the updated settings before continuing.

Validate the candidate using the same bind override as the image. For an
existing deployment, first follow
[container replacement](#replace-a-container-or-switch-to-a-published-image).
Once the previous Server is stopped, start the candidate and follow its
log. This path uses the local image without accessing a registry.

```sh
run_local_image --rm "$image_id" show config --bind-address 0.0.0.0
```

```sh
run_local_image -d --restart unless-stopped --name "$container_name" --stop-timeout 12 \
  --publish "$api_host:$published_port:$api_port" "$image_id"
docker logs --follow "$container_name"
```

After `Server listening` appears, check readiness.

```sh
docker exec "$container_name" azami server show
```

### Replace a container or switch to a published image

1. Before stopping the current Server, validate the staged configuration
   with the new image. Verify the local archive or pull the release tag and
   digest first. Use the candidate's deployment file, TLS and runtime
   mounts, environment, service account, and API listener overrides.

   Run `show config --bind-address 0.0.0.0` from the
   [Compose procedure](#docker-compose-reference) or the
   [local image procedure](#build-and-run-from-source). Correct every
   reported issue before stopping the old Server. Preflight checks the
   listener settings, API PEM files, enrollment runtime directory and
   socket path, and Ledger connection settings. It reads any explicit
   PostgreSQL CA file used for certificate verification. Check port
   availability separately. Preflight leaves the Ledger unopened. Use
   `azami server show` after startup to confirm connectivity and readiness.

   Choose the applicable replacement procedure:
   - For the [public v0.0.3 cutover](upgrade-v0-0-3.md), follow its client
     shutdown, archive, and fresh Ledger steps.
   - For [approved development Ledger reuse](#replace-the-server),
     keep Teams open, leave Workers and agents running, and use an already
     verified backup. If you need a new backup, stop the source Server and
     other Ledger writers for [the backup capture](upgrade-v0-0-3.md#back-up-the-ledger-for-every-cutover-or-replacement).
     Prepare and test the fallback reader before switching.
2. Stop the source container with `compose_server stop server` or
   `docker stop "$old_container_name"` and confirm it exited. Start the
   staged image at the intended HTTPS origin with the approved database
   and [code-only Server configuration](#local-enrollment-administration).
   Follow the [startup migration policy](#startup-migrations).
   When switching from a local archive to a published image, use the
   Compose startup steps above for the replacement.
3. Check container readiness and run `azami server node list` through the
   local administration socket. For a fresh deployment, register a Node
   with `azami node add SERVER` and approve it with `azami server node add`
   on the Server host. For an approved development Ledger replacement,
   [check Worker recovery](#replace-the-server) with existing Worker state.
4. If the replacement fails, capture its logs and stop it. For the
   public cutover, follow [the cutover rollback procedure](upgrade-v0-0-3.md#roll-back-deliberately)
   using the preserved Ledger and matching deployment.
   For development replacements, start the verified fallback reader
   for the current Ledger at the same origin. For Compose, pin that
   fallback's image tag and digest. For a local image, start the verified fallback image with the
   matching deployment configuration. If recovery requires a backup
   restore, follow the approved restore procedure for that backup.

### Verify and publish a release image

The [image check workflow](../../.github/workflows/server-image-check.yml)
builds Linux amd64 images for release tags or by manual dispatch, then checks
the Compose inputs and runs the container against disposable PostgreSQL.
The workflow has no registry write permission.

The [image publish workflow](../../.github/workflows/server-image-publish.yml)
is a separate manual workflow on the repository's default branch. Its
`publish` input defaults to false. It builds and tests the selected release
tag with the same check workflow. A publish run uploads the image that
passed the smoke test and records its tag and registry digest in the job
summary.

After the release tag's image check passes, dispatch **Publish server image**
from the default branch with that tag and `publish=true`. Review the current
run's image check before approving the deployment. The publish job is
skipped unless `AZAMI_ENABLE_IMAGE_PUBLISH` is `true`. It checks for
explicit approval for the protected `server-image-publish` environment in
the run's GitHub approval history before logging in to the registry. Dispatch a fresh run if publication fails or if the
checked image artifact expires after one day. A rerun cannot publish.

Anonymous pulls require a public package. Before deployment, pull the
release tag on a Linux amd64 Docker host with no GHCR credentials. Compare the repository digest with the job summary
and pull the full `tag@sha256:digest` reference using the same unauthenticated
client. Use that verified reference when staging the replacement.

The [deployment specification and acceptance checklist](../../openspec/changes/define-central-server-deployment/)
track validation in a fresh deployment, including the native Worker
connection and ledger durability.

## Identify a running server or Worker

Starting with v0.0.3, each server or Worker launch writes a `build_identity`
JSON record to standard error. It contains only role, PID,
`started_at_unix_ms` (milliseconds since the Unix epoch, UTC), package
version, commit, and source state. It does not include a token, server URL,
or deployment configuration. A clock before the Unix epoch yields a null
time. Readiness, migration and enrollment commands do not emit this record.

For launches whose stderr was saved, inspect the retained startup record:

```sh
rg '"event":"build_identity"' server.log worker.log
```

For a managed process, inspect its existing service journal or
`docker logs CONTAINER` and match the role, PID and startup time. Log
retention is the Server administrator's responsibility. The startup record describes
the running binary even if the executable on disk is later replaced.
Another invocation of `azami --version`, including inside the container,
describes that newly invoked executable, not an already running process.
If the matching startup record is absent, the running build is **unknown**;
no restart or remote lookup is implied. This does not change Team status,
wire versions, or Ledger compatibility.
