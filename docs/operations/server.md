# Server deployment

For a first run, follow [Getting started](../getting-started.md) to build
azami and start it with SQLite on loopback. This guide covers the current
server startup and readiness commands and the reference Docker Compose
configuration. The deployment checklist tracks verification of the running
container. Direct installation as a systemd service is planned.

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
