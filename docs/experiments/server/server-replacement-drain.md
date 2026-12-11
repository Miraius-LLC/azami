# Server replacement drain

Preregistered on 2026-12-11.

## Question and decision rule

Does an open Worker Delivery subscription use most of the default nine-second
request drain? Measure the API and health listeners separately and distinguish
their drain time from Ledger reader retirement and replacement startup.

Test the existing nine-second setting and a two-second candidate. Keep a
two-second grace for requests that can finish during drain, followed by the
existing outer shutdown budget. Adopt only if the held-subscription median
improves by at least five seconds in both databases, above the largest A/A
pair difference, and all normal stop, readiness, and recovery checks pass.
A deploy must preserve Delivery and Receipt identities and avoid duplicate
records or injection. Revisit the candidate if any acceptance check fails,
any measured held-subscription trial fails to observe the stream, or A/A
shows more than 500 ms of paired variation. This experiment measures
process replacement from signal to readiness. It excludes build, package
retrieval, backup, and incompatible schema changes.

## Fixture and samples

- Source baseline: `449b1a775471bff27d0bfc233dd666d9676e9383`. Build
  the checked-in `azami` binary in the development profile with the
  instrumented shutdown stages and the same integration fixture in both
  conditions. Record the two build identities and binary digests before
  their respective runs.
- Run sequentially on one Linux x86-64 host against a disposable local
  SQLite file and a disposable PostgreSQL 19 cluster. Use loopback HTTP,
  the same readiness probes, ephemeral ports, and synthetic credentials.
  Check host load at collection time and report shared-host interference.
- Use the `worker_receipts` test binary. The idle condition opens no Worker
  subscription. In the held condition keep a live enrolled Worker's
  Delivery subscription open until the first server exits. Poll readiness
  on the new process until it returns HTTP 200. Use the same origin and
  Ledger in each replacement pair. Check shutdown log phases and both exit
  statuses. Record failed trials and unsupported or unobserved boundaries
  without substituting a successful run.
- Collect two A/A pairs per database and connection condition using the same
  baseline binary. Collect two A/B pairs in A/B then B/A order using the same
  fixture after A/A. The first slot for each connection condition follows an
  unmeasured setup replacement for that database. Treat percentiles from this
  sample as descriptive only. Bound readiness polling and each process
  shutdown to 15 seconds. Run the existing pending Delivery and receipt
  recovery regressions on both databases after changing the grace.
