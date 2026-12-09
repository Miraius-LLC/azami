# Worker connection lifecycle

## Question

Does a paired Worker retain its Node while replacing a connection or restarting
the server? Can a scheduled stop stop delivery admission and let the next start
connect without a new pairing input? The Worker connection budget is p95 below
250 ms, from handshake start to stream readiness on a warm single-host fixture.

## Fixture

The tests use an enrolled Worker, SQLite on a local filesystem, and a real
loopback server. The standard tests exercise one-time registration, Operator
authorization, durable restart, lifetime fencing, and automatic connection on
the next Worker start. An incompatible heartbeat is rejected after enrollment
and the Worker retains its saved credential for the next start. The CLI
resolves the credential through the shared store for its Worker scope and
server origin. The saved default origin contains only a URL. The CLI fixture
also confirms that an unsafe credential file yields recovery guidance.
The server registry test offers messages directly to the active stream and checks that replacement, expiration, and stream closure
fence the old generation. Message execution and receipt reconciliation use
their own acceptance fixtures.

The latency case uses the fixture in `apps/azami/tests/cli_smoke.rs`.
It records 30 sequential new connection generations after three warm-ups,
including the shared client's negotiation and stream open. Setup, enrollment,
and server startup are outside the timing window. Start each sample with the
same Worker credential and resource report. Abort the run on any failure,
unexpected Node, or missing stream. The baseline has the wire contract and no
live registration or Worker stream, so it has no comparable duration.

```sh
cargo test --locked -p azami-storage --test worker_registrations
cargo test --locked -p azami-server workers::tests
cargo test --locked -p azami --test cli_smoke worker_enrollment
cargo test --locked -p azami --test cli_smoke worker_connect_latency -- --ignored --nocapture
```

The loopback runs describe local SQLite behavior. Remote TLS,
PostgreSQL restart, and delivery receipt latency are separate measurements.

## Observations

The executable suite passed 23 tests with the opt-in latency case excluded
from the default run. The separate latency case passed all 30 measured
connections after three warm-ups. The minimum was 3.163 ms, p50 4.291 ms,
p95 7.860 ms, and maximum 8.598 ms. Each sample returned the enrolled Node.
The run used the Rust debug test profile on shared Linux with SQLite, one
local server, and one sequential client. Background load was uncontrolled,
so the result is specific to this fixture. The fixture met the 250 ms
connection budget.
