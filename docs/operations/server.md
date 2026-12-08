# Server deployment

For a first run, follow [Getting started](../getting-started.md) to build
azami and start it with SQLite on loopback. This guide covers the current
server startup and readiness commands and the reference Docker Compose
configuration. The Compose build and running deployment have yet to be
verified. Direct installation as a systemd service is planned.

## Database and startup

Use one database per deployment. For a direct installation, use SQLite on a
persistent, writable path or connect to PostgreSQL. For Supabase, supply its
direct PostgreSQL connection URL. Keep database credentials in protected
configuration.

The server checks ledger compatibility and applies eligible migrations
during startup. If startup calls for an explicit migration, review the
release's upgrade instructions, back up the ledger, and run
`azami server migrate` with the same azami version and database configuration
before starting the server again. For a TOML configuration named
`server.toml`, run:

```sh
azami server migrate --config server.toml
azami server --config server.toml
```

Check readiness from the server host with
`azami server --config server.toml --check-ready`. Run the check inside the
server container for container deployments. The command calls `/readyz` on
the loopback health listener. The probe succeeds after startup while the
server is accepting work and a ledger query completes within the probe
deadline. A ledger outage makes readiness fail, and a later probe can
succeed when the ledger becomes reachable again. The `/livez` endpoint
reports process responsiveness independently of the ledger.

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
certificate and key that the server can read and certificates that clients
trust for the address they use. Supply SHA-256 digests through the server's
token configuration. If you configure both client and Worker tokens, use
separate tokens. Keep the original tokens with their callers. The API listener
and the loopback health listener use separate ports.

## Docker Compose reference

[deploy/compose.yaml](../../deploy/compose.yaml) builds the image from
[apps/azami/Dockerfile](../../apps/azami/Dockerfile) and expects an existing
PostgreSQL service with persistent storage. Before trying the reference
deployment:

1. Put `AZAMI_DATABASE_URL` in a protected `.env` file at the checkout root.
2. Put the PEM certificate and key in an `azami-tls/` directory next to the
   checkout. Grant the container service user (UID 10001) read access. Set
   `AZAMI_TLS_CERT` and `AZAMI_TLS_KEY` in `.env` to the mounted file paths
   under `/run/azami/tls/`.
3. Set the token digest configuration in `.env` using
   `AZAMI_CLIENT_TOKEN_SHA256` and `AZAMI_WORKER_TOKEN_SHA256`.
4. The API defaults to port 7420 in direct installations and the reference
   Compose deployment. To use a different port in Compose, set `PORT` in
   `.env` to keep the published port and server listener aligned.

From the checkout root, the reference startup command is:

```sh
docker compose --env-file .env -f deploy/compose.yaml up --build
```

Compose checks readiness inside the container and publishes only the API
port. Press Ctrl+C to stop the foreground deployment. The ledger remains in
the external PostgreSQL service. The
[deployment specification and acceptance checklist](../../openspec/changes/define-central-server-deployment/)
describe the remaining verification.
