# Server deployment

For a first Run with SQLite, follow [Getting started](../getting-started.md).
Use this guide to start the server with PostgreSQL, connect a Worker over
HTTPS, or deploy the reference Docker Compose configuration.

## Database and startup

Use one database per deployment. For a direct installation, use SQLite on a
persistent, writable path or connect to PostgreSQL. For Supabase, supply its
direct PostgreSQL connection URL. Keep database credentials in protected
configuration.

To replace the server, stop the previous process and start the new
version with the same deployment configuration. On an existing ledger,
startup automatically applies migrations declared to be bounded and
additive, such as new tables or nullable columns. Expansion and contract
changes are separated into different releases. See
[migration compatibility](../adr/0005-storage-and-speed.md#migrations-and-version-compatibility).

The startup migration budget includes lock acquisition. PostgreSQL uses
lock and statement timeouts, and SQLite uses a busy timeout. If the
budget expires, startup reports `ledger_migration_timeout` in the server
log and stays unready. An unsuccessful migration rolls back. After
checking database availability and contention, retry startup or restart
the previous compatible binary with the same configuration. A successful
additive migration also permits that binary to reopen the ledger.

If a release requires an explicit migration, review its upgrade instructions
and back up the ledger first. Use the same deployment configuration for
migration and startup:

```sh
azami server migrate --config server.toml
azami server --config server.toml
```

Check readiness from the server host with
`azami server --config server.toml --check-ready`. Run the check inside the
server container for container deployments. The command calls `/readyz` on
the loopback health listener. The probe succeeds after startup while the
server has a current Ledger reader lease and a Ledger query completes
within the probe deadline. If the check fails after startup, inspect the
server log for database reachability and reader renewal errors. A later
probe can succeed if the database recovers while the server is still
serving. If the server exits after a failed renewal, restore database
access and start it again. The `/livez` endpoint reports process
responsiveness independently of the Ledger. If the probe reports
`readiness_starting` or another failure, use the
[CLI recovery guidance](../conventions/cli.md#failure-codes-and-recovery).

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

For a hosted database, use its direct connection URL and required TLS
settings. Add the [Operator token digest](../getting-started.md#start-a-local-server)
to the same server configuration before enrolling Workers or using the
Formation CLI. Start with `azami server --config server.toml`, then run
`azami server --config server.toml --check-ready` on the server host.
If the log requests an explicit migration, follow the backup and
migration steps above.

## Configuration files

Server startup and migration read `/etc/azami/config.toml`, then
`azami/config.toml` under an absolute `XDG_CONFIG_HOME` or
`$HOME/.config`. These files contribute listener settings from the
version 1 `[server]` table. Existing unversioned server-only files
remain readable. See [user-file migration](../configuration.md#migrate-an-unversioned-server-only-user-file)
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
The server applies its environment and listener flags afterward. The
container's `PORT` still changes only the API listener port.

Deployments using the v0.0.1 working-directory lookup should move
`.azami/config.toml` to a protected location outside the repository and
pass its path to both startup and migration. Verify readiness with the
same file. See [repository policy](../configuration.md#repository-policy)
for workflow and verification settings.

## Metrics

Scrape `http://127.0.0.1:7421/metrics` from the server host, using the
configured health port if it differs. For a container deployment, run the
scraper in the server's network namespace. The endpoint exposes readiness
and ledger reachability counters without querying the database on a scrape.
See [Metrics](../architecture/metrics.md#available-server-metrics) for
the counter names and labels.

## Remote access

A non-loopback API listener requires TLS and bearer authentication. Use a
full PEM certificate chain and its matching private key. The certificate
must cover the DNS name in the client's origin and chain to a public CA
trusted by Azami. Keep the API and loopback health listeners on separate
ports.

### Connect a Worker on another machine

1. On the server host, choose the API address reachable from the Worker
   machine. In the protected server configuration, set `listen` to that
   address and port, set `tls_cert` and `tls_key` to the PEM file paths,
   and set `client_token_sha256` to the
   [Operator token digest](../getting-started.md#start-a-local-server).
   Set `database_url` explicitly for this server. Start it and check
   readiness on the server host.
2. In the Operator terminal, replace the example origin with the
   certificate's DNS name and the API port. Use your private token file
   and keep standard output attached to the terminal.

   ```sh
   origin=https://server.example.com:7420
   azami worker pairing "$origin" < operator-token
   ```

   Transfer the one-time pairing input to the Worker securely.
3. On the second machine, install azami and
   [prepare the agent and Herdr](../getting-started.md#enroll-and-start-a-worker).
   Set `origin` in the Worker terminal to the same HTTPS origin. Run
   `azami worker join "$origin"` and give the pairing input on standard
   input. Start the Worker, then check
   `azami --json run panes` from the Operator terminal with the same
   origin and the Client token. Match the pane's Node ID to the one
   printed during pairing.

If TLS verification fails, check the DNS name, certificate validity, and
full certificate chain. If enrollment fails, confirm the origin matches
the one used for pairing, including its port, and check whether the
pairing input expired or was already used. See
[CLI failure codes and recovery](../conventions/cli.md#failure-codes-and-recovery).

## Docker Compose reference

Use [deploy/compose.yaml](../../deploy/compose.yaml) on a Linux amd64 Docker
host with an external PostgreSQL service and persistent database storage.
Obtain the release image reference, including its version tag and SHA-256
digest, before preparing a deployment.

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
| `AZAMI_API_PORT` | Container API port, default `7420` |

Compose mounts the TOML file at `/run/azami/server.toml` and mounts the PEM
directory at `/run/azami/tls`. Both mounts are read-only. Supply the
`database_url`, `tls_cert`, `tls_key`, and the applicable
`client_token_sha256` or `worker_token_sha256` digests in the deployment
TOML. Use container paths for `tls_cert` and `tls_key`.
Use the public CA's full certificate chain for the fully qualified hostname
in the client's HTTPS URL. Grant UID/GID 10001 access to the TOML, certificate,
and key, and restrict access to the configuration and private key.

The default host bind makes the API available to a local forwarder. To
expose it directly to authorized remote clients, set `AZAMI_API_HOST` to
the host IP on the intended network. An external TCP forwarder can pass
TLS through to azami, preserving certificate validation, HTTP/2 ALPN, and
bearer authentication. Tailscale Serve in raw TCP forwarding mode is one
example. The host operator is responsible for obtaining and renewing the
certificate, preserving key permissions, and restarting the server to load
renewed files.

Start from the repository root, or copy the Compose file to the deployment
host and pass its path to `-f`.

```sh
docker compose --env-file deployment.env -f deploy/compose.yaml pull
docker compose --env-file deployment.env -f deploy/compose.yaml up -d
```

Compose checks readiness inside the container. Only the API port is
published. Stop or replace the container without removing the external
PostgreSQL ledger. For a rollback, select the previous release tag and digest
and follow that release's database compatibility instructions.

### Build and run from source

From a checkout of the desired release, build the image from the repository
root. Use the same server TOML and certificate directory as above. The
following example assumes an absolute `config_path` and `tls_dir`, with
PostgreSQL reachable from the container.

```sh
docker build --platform linux/amd64 -f apps/azami/Dockerfile -t azami:local .
docker run --rm --name azami \
  --env AZAMI_CONFIG=/run/azami/server.toml \
  --mount "type=bind,source=$config_path,target=/run/azami/server.toml,readonly" \
  --mount "type=bind,source=$tls_dir,target=/run/azami/tls,readonly" \
  --publish 127.0.0.1:7420:7420 azami:local
```

In another terminal, check readiness with
`docker exec azami azami server --check-ready`.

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

Before enabling publication, the owner must configure the
`server-image-publish` GitHub environment with required owner review, a
deployment restriction to the default branch, and administrator bypass
disabled. Set the repository variable `AZAMI_ENABLE_IMAGE_PUBLISH` to
`true` after approval. The publish job also requires an approved review
for that environment in the run's GitHub approval history before it can
log in to the registry. The checked image artifact expires after one day.
Dispatch a new run if the artifact expires or publication fails.
GHCR may create the package as private. Public visibility and an anonymous pull of
the recorded tag and digest are separate release checks.

The [deployment specification and acceptance checklist](../../openspec/changes/define-central-server-deployment/)
track validation in a fresh deployment, including the native Worker
connection and ledger durability.
