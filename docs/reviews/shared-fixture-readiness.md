# Shared fixture readiness

This review covers the seven waits that used a fixed sleep and the two
receipt listeners that used socket path creation as readiness. The checks
keep the existing assertions and use an absolute deadline for each wait.

| Case | Required evidence and rejection |
| --- | --- |
| LaunchAgent initial start and restart | A cancellable `launchctl print` supplies the live PID and the matching startup record identifies its build. The wait rejects a probe that never completes, a missing startup record, and a matching PID returned after the deadline. The real fixture also checks that replacing the executable leaves the running build unchanged until restart. |
| SQLite startup with a competing writer | With the writer still held past the contention interval, an independent probe must return HTTP 503 with the starting header. A silent probe, HTTP 200, and HTTP 503 without the header fail this check. After release, HTTP 200 and the committed schema are required. |
| Setup PTY role prompt | The output announces the role prompt before the fixture sends the partial canonical line and EOF. Without a complete line, setup exits with the input-closed error and leaves no saved registration or Worker origin. |
| Reader renewal | The fixture observes transaction finish start before releasing it. The lease deadline stays unchanged until transaction finish; withheld commit or rollback acknowledgement expires the lease and retains the relevant failure classification. |
| Continuation with a competing writer | The writer stays held until the evidence expires. A completion while the writer is held fails the test. After release, the expired attempt must fail before final observation and leave the prior history unchanged. SQLite and PostgreSQL exercise the same contract. |
| Delivery input abandonment | The registered admission supplies the expiry time. The active-lease case refuses abandonment; after expiry the short and full references resolve to one recorded command, and the full-reference replay cannot repeat the lease check. |
| Headless Worker and late Herdr receipt listeners | Both wait for a successful local connect. With no socket, and with a bound socket that has not started listening, the wait expires. The same bound socket succeeds after listen starts. Replacing connect with path existence caused the bound-before-listen assertion to fail. |

Removing the LaunchAgent check after the query made the late probe return
its PID to the test. Treating the SQLite probe timeout as success failed the
missing-response assertion. Both tests passed again after restoring the
checks.

## Repeated verification

Nextest used the `ci` profile, default parallelism, and `--retries 0`.
The test selection included the changed cases and the reader-expiry and
active-admission rejection checks. The macOS selection also ran the
disposable LaunchAgent lifecycle through the GUI bootstrap domain.

| Environment | Runs | Passed per run | Exit per run |
| --- | ---: | ---: | ---: |
| macOS | 2 | 14 | 0 |
| Linux | 2 | 12 | 0 |
| PostgreSQL 19.0 on Linux | 2 | 1 | 0 |

The PostgreSQL runs used a disposable database reachable only through its
Unix socket. The test server was stopped after the second run.
