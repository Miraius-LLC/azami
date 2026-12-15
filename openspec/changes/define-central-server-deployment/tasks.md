# Tasks

## 1. Shared server startup

- [ ] 1.1 Expose `azami server start` and document its options. Verify the command
  starts from TOML with supported environment overrides and honors `PORT` in
  a container.
  - [x] Resolve the API port from `PORT` after loading TOML and verify the
    override with the native executable.
- [ ] 1.2 Load database connection settings from deployment configuration and
  apply forward-only migrations through the selected adapter. Exercise
  bounded startup and `azami server migrate`, including a failure with
  redacted diagnostics and a rollback to the previous image after migration.
- [ ] 1.3 Write structured logs to stdout and expose the HTTP health endpoint.
  Test `/livez` separately from `/readyz` when the ledger is unavailable.
  Verify that both probes follow the selected topology and that remote
  listeners enforce ADR 0003.
  - [x] Implement the loopback probes and stdout logging. Verify native
    startup, probe separation, and API TLS and authentication behavior.

- [ ] 1.4 Drain on SIGTERM and document the shutdown grace period. Verify
  that Worker streams close, in-flight requests finish or reach recoverable
  ledger state, and the process exits within ten seconds.
  - [x] Stop accepting connections, withdraw readiness, and verify that the
    native process exits within ten seconds on SIGTERM.

- [x] 1.5 Expose loopback OpenMetrics and verify readiness and ledger
  probe counters, including startup and loss of ledger reachability.

## 2. Deployment packaging

- [ ] 2.1 Configure `apps/azami/Dockerfile` and `deploy/compose.yaml` to run
  `azami server start` under an unprivileged identity. Document the read-only
  configuration mount and external PostgreSQL. Keep database credentials in
  the deployment configuration. Document the setup
  path and verify the port override, `/readyz` probe, and log capture.
  - [x] Configure the image to run as an unprivileged user and add a
    Compose readiness probe on the loopback health port.
  - [x] Check that the standalone image build uses the repository root as
    context, that the ignore file is beside the Dockerfile, and that
    the Dockerfile COPY sources resolve from the build context.
  - [ ] Deploy a digest-pinned image on a Docker-capable Linux amd64 VM and
    verify that the mounted TOML and PEM files are accessible to UID 10001.
    Verify the documented source build from the repository root.
  - [ ] Run the isolated Linux amd64 image check for the selected release tag
    and capture the Compose, readiness, authentication, HTTP/2, and shutdown
    results.
  - [ ] After release approval, verify that the published tag resolves to the
    recorded digest and that the image can be pulled anonymously.

- [ ] 2.2 Provide and document the direct install and systemd unit. Verify
  that the unit can access the installed binary and that the non-root service
  honors `EnvironmentFile` overrides and logs to the journal.

## 3. Deployment acceptance

- [ ] 3.1 Run both documented deployments from a fresh installation and check
  that each becomes ready, can write a ledger record, and can read the same
  record after replacing the container or reinstalling the service.
- [ ] 3.2 Replace a container with active Worker and client connections. Verify
  that both reconnect and repeated reconciliation creates no duplicate
  ledger effects.
- [ ] 3.3 Measure cold startup with an up-to-date PostgreSQL schema against
  the documented startup window. Run a migration that exceeds the window
  as a separate step and verify that the replacement still meets the window.
- [ ] 3.4 Add an image contract test to CI using `docker run`. Verify that
  the image listens on the default API port 7420 and honors a supplied
  `PORT`. Verify that `/readyz` follows ledger availability after startup
  and that SIGTERM causes exit within ten seconds without a forced kill.
- [ ] 3.5 Upgrade a ledger from each supported pre-contract baseline. Verify
  that the migration command preserves ledger records and applied migration
  history when it initializes compatibility metadata.
- [ ] 3.6 Start against an empty PostgreSQL database, then repeat with an
  interruption during initialization. Verify that restart recovers under
  the migration lock and reports ready only after initialization completes.
- [x] 3.7 Configure the API and health listeners with the same effective port.
  Verify that startup exits with the port-conflict error before binding
  either listener.
- [ ] 3.8 Verify the loopback health listener in the running container. Check
  that the Compose probe follows the configured health port and that the
  host and API listener cannot reach the health endpoints.
  - [x] Verify native loopback probe responses and separation from the API,
    including an unavailable database.
- [ ] 3.9 Once the PostgreSQL Formation Ledger is available, run the same
  Formation and supported migration acceptance cases on SQLite and PostgreSQL 19.
  Once Supabase offers PostgreSQL 19, include its direct connection in acceptance.
  Verify the resulting Ledger state, replay, and preserved history across the
  supported upgrades.
- [x] Test readiness across simulated ledger connection loss, recovery, and
  timeout. Check the Compose port expressions and exercise the image's
  PostgreSQL-only configuration through the server and migration commands.
