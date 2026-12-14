# Central Server Deployment

## Purpose

Give operators a predictable way to start, observe, and replace the central
server while keeping its ledger durable.

## ADDED Requirements

### Requirement: Supported deployment paths
The project SHALL provide Docker as the primary deployment path through the
`apps/azami/Dockerfile` and `deploy/compose.yaml`. It SHALL provide direct
installation with a systemd unit as the secondary path. Both paths SHALL
start the central server through `azami server start` using one `azami` binary.
The image build SHALL use the repository root as its build context.
`deploy/compose.yaml` SHALL be the reference deployment template.

#### Scenario: Start with Docker Compose
- **WHEN** an operator starts the documented Docker Compose deployment
- **THEN** Compose starts the server with `azami server start` from the Azami image

#### Scenario: Start as a system service
- **WHEN** an operator starts the installed systemd unit
- **THEN** the unit starts the server with `azami server start` from the installed binary

### Requirement: Versioned server image delivery
The reference Compose deployment SHALL consume a Linux amd64 image pinned
by release tag and SHA-256 digest. The operator SHALL be able to select the
host API address and port and provide the server TOML and certificate
directory through read-only mounts. The project SHALL document building and
running the image from source.

#### Scenario: Deploy a pinned image
- **WHEN** the operator supplies the release tag, digest, and deployment inputs
- **THEN** Compose starts that image and publishes only the configured API port

#### Scenario: Verify or publish a release image
- **WHEN** the image check builds a release tag for Linux amd64
- **THEN** it tests the container without writing to a registry
- **AND** a separate manual workflow can publish the tested image only after
  explicit opt-in and approval, and records its tag and digest

### Requirement: Self-contained server image
The image SHALL include the Azami binary and all runtime dependencies needed
by the server. The host SHALL need only a compatible container runtime.
The deployment SHALL provide environment-specific settings and credentials
through environment variables and configuration inputs. The image SHALL
support startup independent of host paths, host-installed services, and any
specific hosting platform.

#### Scenario: Run the same image on a different host
- **WHEN** an operator starts the image on a host with a compatible runtime
  and provides the deployment settings and external PostgreSQL connection
- **THEN** the server runs without host-installed Azami tools, host services
  specific to Azami, or files required at particular host paths

### Requirement: API transport and authentication
API requests SHALL require authentication. Azami SHALL terminate TLS on
non-loopback API listeners in accordance with ADR 0003.

#### Scenario: Access the API from outside loopback
- **WHEN** a client connects to a non-loopback API listener
- **THEN** Azami terminates TLS and only authenticated requests can use the API

### Requirement: HTTP liveness and readiness
A separate configurable health listener SHALL serve `/livez` and `/readyz`
over plain HTTP on `127.0.0.1` without authentication and omit connection details.
In a container, this listener SHALL be reachable only from its own loopback.
Liveness SHALL reflect process responsiveness. Readiness SHALL require
completed startup migrations and acceptance of work. It SHALL check ledger
reachability within the probe budget on each request. Compose SHALL use
`/readyz` on the health port.

#### Scenario: Server is ready
- **WHEN** startup has completed, the server can accept work, and the ledger is reachable within the probe budget
- **THEN** both health endpoints return a successful status

#### Scenario: Readiness while the server starts
- **WHEN** the loopback health listener receives a readiness request during startup
- **THEN** `/readyz` returns HTTP 503 with `azami-readiness: starting`

#### Scenario: Server responds while the ledger is unavailable
- **WHEN** the server is responsive but the ledger is unreachable
- **THEN** `/livez` succeeds and `/readyz` returns a non-success status
  without exposing connection details

#### Scenario: Recover readiness after losing the ledger
- **WHEN** the ledger becomes unreachable after successful startup and later recovers
- **THEN** readiness fails within the probe budget during the outage and succeeds again without restarting the server

#### Scenario: Health responses are restricted to loopback
- **WHEN** the container is running with the API exposed
- **THEN** the two health endpoints respond without credentials on the
  container's loopback health port
- **AND** connections through the API listener or from outside the container
  cannot reach the health listener

### Requirement: Local server metrics

The server SHALL expose OpenMetrics at `/metrics` on the loopback HTTP
health listener without credentials. The API listener SHALL NOT expose
metrics. Each server process SHALL use one registry. Counter labels SHALL
have fixed keys and finite values and SHALL exclude identifiers.

#### Scenario: Scrape without checking the ledger

- **WHEN** a scraper requests `/metrics` on the loopback health listener
- **THEN** the server returns the counters without probing the ledger,
  including while readiness is unavailable

#### Scenario: Count completed readiness responses and ledger probes

- **WHEN** a readiness request completes
- **THEN** a `GET /readyz` response increments
  `azami_server_readiness_checks_total` by its final outcome
- **AND** a ledger probe that ran increments
  `azami_server_ledger_checks_total` by its own outcome
- **AND** both metrics use `outcome` values `ready` and `unavailable`

### Requirement: Configurable server port
The image's default invocation SHALL set only the API listen address to
`0.0.0.0`. In either deployment, the first available API port SHALL win:
`PORT`, a flag that explicitly supplies an API port, Azami API listener
environment setting, resolved TOML, built-in default. `PORT` SHALL leave
the resolved address and the health port unchanged. The health listener
SHALL use its own configured port, different from the effective API port.

#### Scenario: Change the API port without changing the image command
- **WHEN** the default image invocation is used and `PORT` is unset
- **THEN** the API listens on the port from the Azami service environment
  or, when absent there, the port from TOML if specified
- **AND** the Compose healthcheck continues to use the health port

#### Scenario: Runtime provides an API port
- **WHEN** a runtime supplies `PORT` and listener flags, Azami environment
  settings, or TOML specify a different API port
- **THEN** the API listens on the port supplied through `PORT` and the
  Compose healthcheck continues to use the health port

#### Scenario: Change the health port
- **WHEN** an operator changes the health listener port and restarts the server
- **THEN** the Compose healthcheck uses the new loopback health port and the
  API continues to use its effective API port

#### Scenario: Publish the API through the reference Compose deployment
- **WHEN** the operator uses the reference Compose deployment
- **THEN** Compose uses the selected container port for the server and the port mapping target
- **AND** it maps the independently selected host port to that target
- **AND** it defaults each port to 7420 when the operator does not select it

#### Scenario: Reject an invalid runtime port
- **WHEN** `PORT` is present but is outside the range 1 through 65535 or
  cannot be parsed as a port number
- **THEN** startup returns a stable invalid-port error code and exits nonzero
  before binding the listener

#### Scenario: Reject conflicting API and health ports
- **WHEN** the effective API and health ports are the same
- **THEN** startup returns a stable port-conflict error code and exits
  nonzero before binding either listener

### Requirement: Service logs on standard output
The server SHALL write its operational logs to standard output in both
deployment paths.

#### Scenario: Observe startup
- **WHEN** the server logs its startup
- **THEN** the container log stream or the systemd journal captures the entry
  from standard output

### Requirement: TOML configuration with environment overrides
The server SHALL load its base configuration from TOML and apply supported
environment overrides afterward. The reference Docker Compose deployment
SHALL accept an operator-supplied TOML file and a published API port.
systemd SHALL support environment overrides through `EnvironmentFile`.

#### Scenario: Resolve an overridden setting
- **WHEN** TOML defines a setting and the service environment overrides it
- **THEN** the server uses the override for that setting and retains the other
  TOML settings

### Requirement: Unprivileged service identity
The server SHALL run as a non-root user under both Docker Compose and systemd.

#### Scenario: Inspect the running process
- **WHEN** the server is running under either deployment path
- **THEN** its effective user is unprivileged and can access the configured
  storage

### Requirement: Database connection settings from deployment configuration
Both deployment paths SHALL obtain the database endpoint and any required
credentials from the deployment TOML or service environment. Deployment files
checked into the repository SHALL contain no deployed connection values or
credentials.

#### Scenario: Connect to PostgreSQL
- **WHEN** deployment configuration supplies the PostgreSQL connection settings
- **THEN** Azami connects to that database without reading those settings
  from tracked files or exposing them in logs

### Requirement: Database migrations
Startup and explicit migration SHALL serialize schema changes per database.
Startup SHALL stay unready until the plan succeeds within its budget.
For an existing ledger, startup SHALL apply only bounded additive
migrations and keep the compatibility minimum unchanged. When a separate
migration is required, startup SHALL name that command and exit without
applying changes.

#### Scenario: Start against a new database
- **WHEN** the server starts with an empty database that has neither migration
  history nor a compatibility record
- **THEN** under the migration lock, it initializes the minimum compatible
  generation to the running server's generation and applies the fresh
  database migration plan within the startup window, including migrations
  that would raise the minimum on an existing ledger
- **AND** it reports ready once initialization succeeds without a separate
  migration command

#### Scenario: Resume or recover an interrupted initialization
- **WHEN** the server restarts after initialization was interrupted and left
  partial state
- **THEN** it validates the recorded state under the migration lock and
  resumes the fresh plan from verified progress if the remaining steps fit
  the startup budget
- **AND** it reports ready only once initialization succeeds, or exits
  unready with recovery instructions if resumption is unsafe or exceeds
  the remaining budget

#### Scenario: Upgrade a database with pending migrations
- **WHEN** an operator uses the documented migration procedure for the deployment
- **THEN** the procedure applies the required migrations before the server
  reports ready

#### Scenario: Replace a server with a compatible additive migration
- **WHEN** a replacement starts with a bounded additive migration on an existing ledger
- **THEN** startup applies it within the startup window without a separate migration command
- **AND** the previous compatible binary can reopen the ledger without reversing the migration

#### Scenario: A migration must run before startup
- **WHEN** a server starts against an existing ledger with a pending migration
  that requires the separate command, including one that raises the minimum
  compatible generation
- **THEN** it exits without applying any pending migrations, reports the
  migration command to run, and does not report ready

#### Scenario: Startup is waiting for a migration
- **WHEN** the health listener is responsive during a pending migration
- **THEN** `/livez` succeeds and `/readyz` remains unsuccessful

#### Scenario: A migration fails
- **WHEN** migration fails or the startup migration window elapses
- **THEN** startup reports the failure and does not report ready
- **AND** an unsuccessful migration rolls back its schema, metadata, and history changes

### Requirement: Bounded startup migration waits
PostgreSQL lock and statement timeouts and SQLite busy waits SHALL use
the remaining startup migration budget.

#### Scenario: A database lock exhausts the startup migration budget
- **WHEN** the migration cannot acquire a required lock within the startup budget
- **THEN** the server reports `ledger_migration_timeout` and stays unready
- **AND** it leaves the ledger usable by the previous compatible server once the lock is released

### Requirement: Durable ledger storage
A container deployment SHALL keep its ledger in external PostgreSQL and
SHALL keep essential state off the container's local disk. A direct
installation SHALL use a persistent data volume or external PostgreSQL.
Each deployment SHALL use one database.

#### Scenario: Reject SQLite in the reference server image
- **WHEN** the reference server image is configured with a SQLite URL
- **THEN** startup and explicit migration reject the configuration before opening the database

#### Scenario: Replace the server
- **WHEN** an operator replaces the container or reinstalls the system service
  while retaining the configured database storage
- **THEN** the replacement server opens the existing ledger and can read its
  prior records

#### Scenario: Discard a container and its filesystem
- **WHEN** the runtime discards a server container and starts a replacement
  with the same external PostgreSQL connection settings
- **THEN** the replacement can read the existing ledger without mounting
  storage from the previous container

### Requirement: Bounded graceful shutdown
On SIGTERM, the containerized server SHALL stop accepting new connections
and close Worker streams itself. It SHALL give in-flight work time to
reach a safe stopping point and exit within 10 seconds of receiving SIGTERM.

#### Scenario: Terminate during an active request
- **WHEN** the runtime sends SIGTERM while the server is handling work
- **THEN** the server stops accepting new connections, closes Worker streams,
  and exits within 10 seconds of receiving SIGTERM
- **AND** in-flight work finishes or remains recoverable by the replacement

### Requirement: Prompt container readiness
With configuration and PostgreSQL available and required migrations already
applied, the container SHALL report ready within its documented startup
window. The deployment SHALL provide a separately runnable migration command
for upgrades that would exceed that window.

#### Scenario: Start with an up-to-date database
- **WHEN** a container starts against a reachable database with a current schema
- **THEN** the server reports ready within the startup window

#### Scenario: Apply a long migration before replacement
- **WHEN** an upgrade requires a migration that would exceed the startup window
- **THEN** the operator can complete it before starting the replacement server

### Requirement: Automatic reconnection after container replacement
Workers and clients SHALL reconnect automatically after loss of a server
connection. Workers SHALL begin reconnecting promptly when the stream
closes and reconcile interrupted deliveries against the ledger. Repeating
a reconciled operation SHALL have no additional effect on the ledger.

#### Scenario: Replace a server with active connections
- **WHEN** the runtime replaces a container while Workers and clients are connected
- **THEN** clients and Workers reconnect when the server is ready and Workers
  resume reconciliation without losing or duplicating recorded work

#### Scenario: Restore an active Formation Run after replacement
- **WHEN** a compatible replacement occurs while a Formation Run is active on
  a deployment that supports Runs
- **THEN** the replacement server restores the Run and its outstanding work
  from the ledger
- **AND** Workers reconnect and reconcile without intervention

### Requirement: Continuity during compatible server replacement
Phase 4 deployments SHALL keep accepting work at the same public API
endpoint during compatible server replacement. Retrying an accepted command
SHALL preserve its single durable effect. Active checks SHALL continue on
their Workers. Shipment coordination SHALL resume from the last verified
durable step and preserve newer progress when late results arrive.

#### Scenario: Submit work across the handoff
- **WHEN** a client submits work through the public API during replacement
  and retries with the same command ID if its connection closes before a response
- **THEN** the public API continues accepting work through the handoff
- **AND** the command records one durable effect

#### Scenario: Replace a server during an automated shipment
- **WHEN** a compatible replacement occurs during a shipment with an active check
- **THEN** the check continues on its Worker
- **AND** shipment coordination resumes from verified progress and applies
  each remaining effect once

#### Scenario: Receive a delayed result after shipment resumes
- **WHEN** the replacement records shipment progress and a delayed result
  from the previous server arrives for an earlier step
- **THEN** the shipment keeps the replacement's recorded progress
- **AND** the delayed result leaves completed effects unchanged

### Requirement: Forward-only migrations and image rollback
Migrations SHALL be forward-only. The DB SHALL record its minimum compatible
generation. Startup and the migration command SHALL check it under the
migration lock before writing. They SHALL validate known migrations. For
newer applied IDs, the running release SHALL meet the verified minimum. During a
compatible rollback the previous image SHALL read and write the ledger.
Removals and renames SHALL expand first and contract after the previous
image no longer needs the old structure.

#### Scenario: Roll back the server image
- **WHEN** an operator restores the previous image tag after a compatible upgrade
- **THEN** it starts despite unfamiliar applied migration IDs, reads and
  writes ledger events, and reads or rebuilds projections without reversing
  migrations

#### Scenario: Initialize compatibility metadata for an existing ledger
- **WHEN** an operator runs the separate migration command on a ledger with
  no compatibility record and exactly the known history of its pre-contract
  baseline, with valid checksums and successful migration entries
- **THEN** the command initializes the record for that baseline under the
  database's migration lock before applying any later migrations
- **AND** it preserves the baseline migration history and ledger records

#### Scenario: Refuse startup when compatibility cannot be established
- **WHEN** startup finds that the server does not meet the database's
  minimum compatible generation, finds invalid compatibility metadata,
  or finds a migration history with no recorded minimum
- **THEN** it returns a stable compatibility error code and exits without
  serving or applying migrations
- **AND** it directs the operator to use a compatible release for an older
  server, run the separate migration command for a verified pre-contract
  baseline, or follow recovery instructions for invalid metadata or history

#### Scenario: Reject a migration command from an incompatible release
- **WHEN** the separate migration command acquires the migration lock and
  finds a minimum generation higher than its own
- **THEN** it reports a stable compatibility error, identifies the need for
  a compatible release, and exits without changing metadata or applying
  migrations

#### Scenario: Reject invalid records or unrecognized pre-contract history
- **WHEN** the separate migration command finds malformed compatibility
  metadata or finds no record and a history that differs from the known
  pre-contract baseline
- **THEN** the command reports the validation failure and exits without
  changing compatibility metadata or applying migrations

#### Scenario: A known migration lacks a compatibility declaration

- **WHEN** the executable contains a migration with no compatibility declaration
- **THEN** startup and the separate migration command fail with `ledger_migration_policy_missing` before applying changes

#### Scenario: A restored ledger lacks the event table

- **WHEN** SQLite or PostgreSQL records the ledger event migration as applied but the event table is absent
- **THEN** startup and the separate migration command fail with `ledger_schema_incomplete` and preserve the database for recovery from a complete backup

#### Scenario: Known migration history is invalid
- **WHEN** the database has a known migration with invalid history or checksum
- **THEN** the server refuses to start and reports the validation error

#### Scenario: Remove or rename a column or table
- **WHEN** a release introduces a replacement for a column or table
- **THEN** it preserves the old structure until a later release whose
  predecessor no longer uses that structure

#### Scenario: Compatibility exception
- **WHEN** a release requires a schema change that the preceding image cannot use
- **THEN** the migration raises the database's minimum compatible generation
  before the incompatible schema becomes available
- **AND** the release notes identify the incompatibility, explain when to
  stop old servers and back up the ledger, and document recovery and the
  lack of image-only rollback
