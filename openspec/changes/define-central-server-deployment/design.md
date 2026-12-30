# Design

## Context

Before this change, the image started `azami serve` with an explicit listener
argument, and Compose supplied the database URL inline. The new deployment contract gives both entry points
the same startup settings and service behavior. See [the proposal](proposal.md)
and [the deployment spec](specs/central-server-deployment/spec.md).

## Goals / Non-Goals

**Goals**

- Share startup, configuration resolution, and storage initialization between
  Docker Compose and systemd.
- Let operators replace the process or image while keeping the ledger at its
  configured location.

**Non-Goals**

- Worker installation and orchestration across multiple servers.

## Decisions

### Run the same server command in both environments

The image and systemd unit invoke `azami server start` under an unprivileged service
identity. Service managers handle process supervision and collect stdout.
Keep structured server logs on stdout so both routes use the same logging
contract. Provision the persistent storage with access for the service user.
Keeping separate launch scripts would duplicate startup and configuration logic.

### Package the server in a portable image

Include the binary and its runtime libraries, trust roots, and probe tools
in the image. The host supplies a compatible container runtime. Deployment
inputs supply settings, credentials, and access to external PostgreSQL.
Accept those inputs through environment variables and configuration files
whose sources are chosen by the deployment. The image owns any paths that
its process uses inside the container. Server startup requires no Azami
tools or services installed on the host.

### Resolve settings before starting the server

Follow [explicit server deployment files](../archive/2026-12-30-add-shared-config/design.md#select-the-server-deployment-file-explicitly)
for file selection, environment settings, and listener precedence. Mount the
deployment TOML in Compose and use `EnvironmentFile` for systemd environment
overrides. Keep database values out of command-line arguments and diagnostics.

The image uses `--bind-address 0.0.0.0` to preserve the configured port.
Reject an invalid port or an API and health port conflict before binding
either listener.

### Use separate liveness and readiness probes

Serve `/livez` and `/readyz` as plain HTTP on a separate listener bound
to `127.0.0.1`. The probes need no credentials and return only an HTTP
status. Liveness stays independent of the database. Readiness requires
completed initialization, a live database connection, and a server that
is accepting work. The health port defaults to `7421` and is configurable
with `health_port` in TOML or `AZAMI_HEALTH_PORT`. Compose runs
`azami server show` inside the container. The command resolves
the same health port as the server.

Retain the pool that completed startup migrations. Once the server is
accepting work, each readiness request runs a ledger query through that pool
with a one-second deadline. The probe returns 503 during initialization or
shutdown, or when the query fails or times out. A later request can succeed
when connectivity returns. Liveness stays independent of the pool.

The API listener authenticates requests and terminates TLS inside Azami
on non-loopback addresses. Follow
[ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md) for
certificates, including on a tailnet. Compose publishes only the API port.
Test TLS on the API separately from the loopback HTTP probes.

### Scrape server metrics on the health listener

Serve OpenMetrics text at `/metrics` on the loopback health listener.
The endpoint uses plain HTTP and needs no credentials. For a container
deployment, a scraper can share the server's network namespace.

Use one registry per process. Count completed `GET /readyz` responses by
their final status. Count ledger probe outcomes at the existing database
check. Startup and shutdown can make readiness unavailable without running
a ledger probe. A probe timeout counts as an unavailable ledger check.
Scraping the counters does not query the database.

### Keep Compose as the reference template

Use `deploy/compose.yaml` to deploy the Linux amd64 release image with a
version tag and a SHA-256 digest. Keep the [source build instructions](../../../docs/operations/server.md#build-and-run-from-source)
explicit and use the repository root as the build context. BuildKit reads
`apps/azami/Dockerfile.dockerignore` for that build.

Supply a deployment TOML file and a PEM directory through read-only
mounts. UID 10001 needs access to the mounted inputs. The TOML supplies the
certificate and key paths, token digests, and the direct connection URL to
external PostgreSQL with persistent storage. The operator selects the
published host IP and port independently of the internal API port. The
health port stays inside the container.

Use a publicly trusted certificate for the client-facing hostname and
terminate TLS in Azami. A TCP forwarder can pass the TLS connection through
without handling credentials. The deployment operator renews the certificate
and restarts Azami to load the renewed files.

### Verify images before publishing

Build the Linux amd64 image on release tags or by manual dispatch in a
workflow with read-only repository access. Check the Compose model and smoke-test the
image against disposable PostgreSQL. Verify HTTP/2 over TLS, bearer
authentication, readiness, and graceful shutdown.

Keep image publication separate from cargo-dist. The manual publish
workflow uses the same check for the selected release tag. Export the
tested image from the verification job so the publish job can load that
image without rebuilding it. Keep registry writes behind the explicit
publish input and a release reviewer's approval recorded for the GitHub
deployment environment.
Record the registry
digest with the version tag to identify the artifact for deployment.

### Keep the container stateless

Keep the container's ledger in PostgreSQL outside the server container.
The reference image selects a PostgreSQL-only database policy for both
server startup and explicit migration.
Compose can run PostgreSQL as a separate service with its own persistent
volume. A direct installation can use a persistent directory for SQLite or
connect to PostgreSQL. In all cases the storage adapter owns schema changes,
and one database holds the deployment's ledger. Use a direct installation
with systemd and persistent SQLite for the
[ADR 0007 Phase 1 acceptance run](../../../docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance).
The Docker deployment has its own acceptance checks against external
PostgreSQL.

### Keep startup fast and upgrades reversible

Bind the health listener after validating configuration and listener
security. Keep readiness unsuccessful during startup. The adapter acquires
the database's migration lock within the startup budget, validates known
history, and checks all pending migrations before applying any. For an existing
ledger, a migration is eligible to run at startup only when its metadata
marks it startup-safe and its documented bound fits within the remaining
budget. Treat unclassified migrations and migrations that raise the minimum
compatible generation as requiring the separate command. Exit unready with
instructions to run that command if the lock or migration plan cannot fit.

For a new database with no Azami tables, migration history, or compatibility
record, validate the fresh database migration plan under the same lock.
Audit its startup bound separately from the upgrade plan, since it has
no existing records to backfill. Include steps that would raise the minimum
on an existing ledger. After confirming the plan fits the remaining budget,
initialize the minimum to the running image's generation and apply that plan
before reporting ready. The documented fresh installation uses this path
without a separate command. A migration error or timeout stops startup.
An interrupted initialization must complete or be recovered under the lock
before readiness, without reclassifying a partially initialized database as
empty.

Run the separate command with the same image version and database settings
before starting the replacement for longer migrations. The command uses the
same migration lock and re-reads applied history under it. Startup reports
ready only after the lock is released, required migrations are present, and
the ledger is usable. While the listener remains responsive during startup,
`/livez` continues to succeed.

Migrations are forward-only. Expand tables or columns and preserve reads
and writes for both image versions. Backfill as needed. Contract in a later
release only after that release's predecessor no longer needs the old
structure.

Store a minimum compatible server generation in a stable database metadata
record that every supported image can read. Each image declares its own
generation. Keep that generation unchanged across compatible releases.
An incompatible migration raises the database minimum before it exposes the
incompatible schema. Update the minimum and schema in the same transaction
where possible. If they cannot share a transaction, commit the higher minimum
first and keep the database unavailable to application traffic until the
migration has completed and its history is consistent.

Startup compares the minimum against its generation under the migration
lock before it applies migrations or becomes ready. Accept newer applied
migration IDs only when the minimum is valid and no greater than the image's
generation. A missing minimum with migration history, invalid metadata,
a minimum above the image's generation, and invalid history or checksums for
known migrations all prevent startup. Return a stable error code and identify
the applicable next step: run the separate migration command for a verified
pre-contract baseline, use a compatible release, or follow the documented
recovery procedure.

For an existing SQLite or PostgreSQL ledger, use the separate migration
command to initialize missing compatibility metadata. Under the database
migration lock, verify that the applied history exactly matches the
supported pre-contract baseline for that adapter, including success and
checksums. Preserve every applied migration and its checksum. Initialize
the minimum to the generation assigned to that baseline before applying
later migrations. Refuse an unknown or invalid history and an existing
malformed compatibility record without changing either. The release that
introduces the contract must test the upgrade from each supported baseline.
If its predecessor cannot open the resulting database, treat that upgrade
as a compatibility exception for existing deployments.

For a compatible upgrade, verify that the preceding image starts against the
upgraded database, reads and writes the persisted ledger formats that can
occur during the rollback window, and reads or rebuilds projections. See
[ADR 0005](../../../docs/adr/0005-storage-and-speed.md).

For a compatibility exception, identify the incompatible versions and
migration in the release notes. Require a ledger backup and retirement of
the incompatible old servers before migration. Document how to verify the
upgraded service and how to recover, including when recovery requires a
backup restore. State that reverting the image tag alone cannot roll back
the release.

### Drain work before stopping

Start the ten-second shutdown budget when the server receives SIGTERM.
Stop accepting new connections and explicitly close long-lived Worker streams.
Allow finite requests to finish or leave recoverable ledger state within the
remaining budget. Give the Compose process a stop grace period longer than
the server's budget so it can exit before the runtime forces termination.
Stream connections end with the old process. Workers and clients
reconnect to the replacement. Workers try promptly and reconcile outstanding
deliveries against the ledger. Replaying an operation must leave its recorded
effect unchanged. See
[ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md).

### Preserve work and intake across compatible replacement

The current Compose and systemd reference deployments bind the public API
port directly. Their replacement scenarios cover durable state and automatic
reconnection. When a deployment supports Runs, the replacement restores
active Runs and outstanding work from the ledger, and Workers reconnect and
reconcile under [ADR 0004](../../../docs/adr/0004-delivery-and-state.md#updates-and-leases).

Phase 4 shipment coordination builds on that recovery contract. The public
API continues accepting work during compatible replacement and a retry with
the same command ID preserves one durable effect. Checks continue on their
Workers and shipment coordination resumes from the last verified durable
step. Progress recorded by the replacement survives delayed results from
the previous server. The compatibility exception above applies when the old
and new releases cannot share the ledger schema.

A separate OpenSpec change in the shipment phase will select the handoff
mechanism based on how the deployment and shipment workflows are used.

## Risks / Trade-offs

- Probe configuration can drift from the health listener. The probe command
  uses the same settings as the server and runs inside the container.
- A missing volume or incorrect storage ownership can prevent startup.
  Verify access as the service user before declaring readiness.
- A failed startup migration delays availability. Surface the failure with
  connection details redacted and keep the database available for recovery.

## Migration Plan

1. Preserve the existing ledger and take a backup before upgrading its schema.
2. Move the database connection settings into the deployment TOML or set
   them in the service environment, and update the launch configuration
   to `azami server start`.
3. For a verified pre-contract ledger, back it up, stop the old server,
   and run the separate migration command to initialize compatibility
   metadata. Run any other migrations that require the separate command
   before starting the replacement. Verify readiness, automatic reconnection,
   and access to existing records.
4. For a compatible schema, roll back by switching to the previous image tag
   and keeping the migrated database. For an incompatibility documented in
   the release notes, use that release's recovery procedure.

## Open Questions

- How should long-lived Worker streams behave when the container runtime can
  scale the service to zero?
- Can a TLS-terminating reverse proxy forward gRPC over h2c while preserving
  the certificate and authentication requirements in ADR 0003? Measure this
  path before supporting it. Deployments that need a probe from outside the
  container also need a defined endpoint and authentication policy.
