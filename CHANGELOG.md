# Changelog

> See the Git history for older details.

## Unreleased

### Upgrading from v0.0.1

- The server no longer automatically reads `.azami/config.toml` from the
  working directory. Before upgrading a deployment that relied on that
  lookup, move the file to a protected location and select it with
  `--config` or `AZAMI_CONFIG`. Use the same configuration for startup,
  migration, and readiness checks so the server continues to use the
  intended listener and ledger. See [server configuration files](docs/operations/server.md#configuration-files).
- During server replacement, startup applies bounded additive Ledger
  migrations, such as new tables or nullable columns, within its migration
  budget. If the budget expires, the migration rolls back and the server
  stays unready. Schema changes that remove or rewrite existing data belong
  in a separate release. See [database and startup](docs/operations/server.md#database-and-startup).
- Stop the v0.0.1 server and back up the Ledger before starting v0.0.2.
  Once v0.0.2 writes events that v0.0.1 cannot read, switching binaries alone
  cannot roll back the upgrade. To return to v0.0.1, stop the v0.0.2 server
  and restore the pre-upgrade backup. See [upgrade and rollback instructions](docs/operations/server.md#upgrade-from-v001-to-v002).

- On Apple silicon macOS and x86-64 Linux, Homebrew now installs Azami
  from a public release archive and verifies its SHA-256. Installing or
  upgrading with Homebrew no longer requires a Rust toolchain. If your
  tap still uses SSH, follow the [Homebrew upgrade instructions](docs/getting-started.md#use-homebrew)
  to switch it to HTTPS.

### Server operations

- The server now allows up to 2 seconds to drain in-flight requests during
  shutdown, down from 9 seconds. The
  [paired drain measurements](docs/experiments/server/server-replacement-drain.md#signal-to-replacement-readiness)
  on SQLite and PostgreSQL 19 predate the change that closes Worker
  Delivery subscriptions at the start of shutdown.
- Follow the [container deployment guide](docs/operations/server.md#deploy-a-container)
  to run the server on a Docker host with PostgreSQL 19 and direct TLS,
  and to stage, verify, and roll back a replacement. Both the Compose and
  standalone Docker instructions show how to check database hostname
  resolution from a container with the server's network settings. When
  the container publishes on a specific host address, start it only after
  that address is assigned, then confirm readiness after a host reboot.

### Formation

- Inspect the Herdr panes reported by enrolled Workers
  with `azami run panes` before starting a Run. Use `azami run start`
  to seat Members from a Formation file, and `azami run seat` to change
  seats or swap two Roles in one operation. Refresh and confirm a stale
  seating plan. If the agent session is still pending, complete one turn
  in that pane, then refresh seating. To recover a recorded seating result,
  repeat the same Run, explicit `--command-id`, and selection. For commands
  recorded with intent tracking, the server checks the original selection
  before resolving current pane labels. A changed selection with the same
  ID is rejected.
- From a Worker-verified pane, the coordinator can give a Member work
  with `azami assign` and accept a result with `azami assign close`.
  Members in verified panes can read notices with `azami inbox` and
  submit reports with `azami report`. Use `azami assign reports` to read
  recorded reports for an Assignment you can access, with pagination
  and JSON output. Report bodies expire 30 days after their recorded Event
  time on both backends. The Ledger retains the Events and command results.
- Allow the Operator or current coordinator to cancel an open Assignment
  with a reason after unresolved Delivery input is resolved.
- Use SQLite or PostgreSQL 19 for the Formation Ledger. Both backends
  support Run, Assignment, Delivery, and report history.
- The server revalidates the Member's seat when the Run advances during
  credential issuance. For ordinary Assignment and Report updates, it
  applies only the newly committed Events, shortening the Ledger write
  lock on SQLite and PostgreSQL. See the
  [Member credential decision](docs/experiments/decisions/member-credential-seat-replay.md).
- Use `azami status --run` to see counts of seated Roles and open
  Assignments and the latest pending, deferred, and abandoned Delivery
  notices. Status JSON also includes Delivery counts. The notices explain
  why input is unresolved or deferred and include the Operator's
  explanation for an abandonment. JSON gives stable reason codes.
- For an unknown Claude Code Delivery outcome, status and inbox explain
  how to approve the original held Message once, check Receipts if the
  dialog may have expired, and recover the same Assignment without
  resending based on silence. See
  [Claude Code native Delivery approval](docs/architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).
- Native Assignment Delivery includes the Run, recipient Member, and
  Assignment IDs at the start of the prompt, along with a result Report
  command that reads its body from standard input. The header also gives
  the `azami inbox` command for that Run and Member. In the terminal, the
  inbox shows the Assignment's recorded allowed paths and acceptance
  conditions. See [the first Run guide](docs/getting-started.md#start-a-formation-run).
- `azami assign` rejects a new command ID that is blank or contains
  control characters, such as a line break, before saving the Assignment.
  If such an ID was stored earlier, the Worker defers that Delivery with
  a reason and continues with later Deliveries. See
  [undeliverable command IDs](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-reject-an-assignment-command-id-that-cannot-be-delivered).
- Status and inbox show recorded Receipts within the caller's access.
  Receipt JSON includes the ledger Event ID, stage and source codes, and
  the observation and recording times when available. Receipts recorded
  after a Run ends carry an `after_run_end` flag.
- Workers obtain permission before sending input to the current pane
  session. An unresolved input attempt can block Assignment closure,
  handover, or Run end. Once the lease and grace period expire, the
  Operator can use `azami run abandon-input` with the Delivery ID and a
  reason to record the outcome as unknown. A rejection before the deadline
  can show the earliest time to abandon input. End the Run separately with
  `azami run end` once it meets the closure conditions.

### Workers and agent hooks

- Workers automatically reconnect and resume their Delivery subscriptions
  after server replacement. The server now closes Delivery subscriptions
  cleanly at the start of shutdown so earlier compatible Workers can
  reconnect without upgrading at the same time.
  See [server replacement](docs/operations/server.md#replace-the-server).
- Worker logs record connection loss, selected reconnect attempts, and
  the elapsed time until the Delivery subscription reopens. See
  [Worker connection diagnostics](docs/operations/server.md#read-worker-logs).
- When the Worker reconnects after server replacement and verifies the
  same destination, the server reoffers eligible Deliveries whose input
  was never admitted. The Operator can leave the original Assignment in
  place. An open subscription rescans for late commits and changed
  reservations. An uncertain input attempt still requires reconciliation.
  See [Delivery recovery](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-recover-an-offer-after-replacing-the-server).
- The Worker durably saves validated hook Receipts before acknowledging them.
  After a Worker or server restart, it resends a saved Receipt with the
  original Delivery ID and Receipt command ID. The replay leaves the agent's
  input untouched. See [Receipt recovery](openspec/changes/establish-formation-run-lifecycle/specs/formation-run-lifecycle/spec.md#scenario-recover-a-locally-accepted-hook-receipt-after-a-worker-restart).
- Pair a Worker with a server using a one-time input through
  `azami worker pairing` and `azami worker join`. Operators can revoke
  a Worker with `azami worker revoke`. An enrolled Worker reconnects to
  the server and resumes reporting pane observations when Herdr returns.
- Worker startup and Member commands use the server address saved by
  `azami worker join` when no server address is configured. An explicit
  address takes precedence and uses only the Worker credential enrolled
  for that server. If enrollment saved the credential but could not
  save the origin, run `azami worker recover SERVER` to verify the
  saved credential and restore the origin for that server.
- An enrolled Worker can deliver to an eligible Codex session queue
  through Herdr. On Linux and macOS it can also use a Claude Code session socket.
  The Worker defers delivery when it has no eligible route. A completed
  transport write leaves the outcome unconfirmed until matching hook
  evidence is recorded for the verified native session.
- The Worker defers a Codex queue Delivery whose final message would
  exceed 128 KiB before admitting input, instead of reporting a route
  failure. Status and inbox suggest a shorter body or reading the
  original Assignment with `azami inbox`. Claude Code session sockets are
  not affected. See [oversized Codex queue payloads](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-defer-an-oversized-codex-queue-payload-before-input-admission).
- On macOS, the Worker can deliver to a verified Claude Code session
  when its foreground also includes an Apple-signed `caffeinate` child.
  See [macOS process verification](docs/experiments/decisions/macos-claude-process-identity.md#executable-path).
- After Claude Code restarts in the same pane, the Worker checks the
  session against Claude Code's own process registration before input on
  Linux and macOS. If the seated session no longer matches or cannot be
  confirmed, the Worker defers the Delivery with a reason instead of
  sending input that Claude Code would drop. Registrations written with a
  group-writable mode are accepted inside a private sessions directory.
  See [reused panes](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-check-the-live-claude-code-identity-in-a-reused-pane).
- When the Worker cannot observe the destination before input admission,
  Delivery notices report `observation_unavailable` and direct you to
  check the Worker and target pane. See
  [unavailable observation](openspec/changes/add-message-delivery/specs/message-delivery/spec.md#scenario-report-unavailable-observation-before-input-admission).
- Inspect the Worker's structured `native_delivery_deferred` log for the
  stage and reason when a native Delivery route is deferred. See
  [Delivery failure codes and recovery](docs/conventions/cli.md#failure-codes-and-recovery).
- Use `azami install hooks` to add delivery receipt hooks to Claude Code
  and Codex while preserving existing hooks. If Claude Code was configured
  and the Codex update fails, the command reports which change took effect.
  Prompt submission continues if a receipt hook fails or times out.
- Use `azami uninstall hooks` to remove Azami delivery receipt hooks from
  Claude Code and Codex while preserving other hooks and settings.
- Hook installation marks Azami's handlers so later install and
  uninstall operations preserve unrelated hooks. Homebrew installs can
  use the stable launcher so Receipts continue across upgrades. Install
  and uninstall verify legacy hook ownership against the executable
  before changing those entries and warn when an unverified hook is
  preserved. See [Delivery receipt hooks](docs/architecture/agent-and-shell-integration.md#delivery-receipt-hooks).
- The installed Codex hook sends Receipts to the Worker socket selected
  at installation, even if the Codex App Server lacks the Worker's
  `XDG_RUNTIME_DIR`. Reinstall and review the hook after moving the
  socket. See [Codex hook setup and diagnostics](docs/architecture/agent-and-shell-integration.md#delivery-receipt-hooks).
- On Unix, the Worker and agent hooks use
  `$XDG_RUNTIME_DIR/azami-hooks/receipt.sock` when the runtime directory is
  absolute, or `/tmp/azami-<UID>-hooks/receipt.sock` otherwise. If the path
  exceeds the Unix socket limit, Worker startup and `azami install hooks`
  report it and suggest a shorter runtime directory or the default.
  Installation checks the path before changing hook settings.
- During a rolling ledger upgrade, the Worker stays connected when an older
  reader prevents a Delivery event from being recorded. The Worker logs the
  refusal and continues handling later deliveries and receipts.

### CLI and configuration

- Display help and version information without starting the asynchronous
  runtime. Short-lived commands such as `azami config explain` and
  `azami status` start fewer background threads.
- Choose English or Japanese for CLI help and human-readable diagnostics.
  Use `--json` to read supported results and structured errors, including
  an error code, retry guidance, and a suggested next step.
- Run `azami config explain` to see effective settings and their sources
  without contacting the server. Set the server address and display
  language in a versioned user configuration file. The explanation can
  show the credential source and omits token values, storage paths, and
  credential identifiers. It does not report the provider socket used by
  a Worker or Member command. Follow [the Herdr endpoint lookup](docs/configuration.md#share-the-local-herdr-endpoint)
  to trace that socket.
- Configuration and client transport use the same origin rules. Use an
  HTTPS origin or an HTTP origin with a loopback IP literal.
- The release guidance points to the CLI for Run setup and seating
  while the Herdr Formation picker is unavailable. See
  [starting a Formation Run](docs/getting-started.md#start-a-formation-run).
- Formation help shows Member status with `--as-member`, Assignment
  summaries and repeatable acceptance conditions, report lookup, and
  command ID examples for recovering uncertain results.
- Protocol incompatibility diagnostics direct you to compare versions
  and update through the original installation channel. See
  [installation and updates](docs/conventions/cli.md#installation-and-updates).

### Distribution

- The release workflow publishes GitHub artifact attestations for the
  public Linux and macOS archives. Use `gh attestation verify` to verify an
  archive's build provenance against the release workflow and tag. See
  [release asset verification](docs/release.md#release-assets).

### Fixes

- Linux and macOS release archives now include third-party license texts
  and notices that were missing from the v0.0.1 archives.
- During server replacement, an eligible `azami report` retry preserves the
  original command ID and report intent. The result can be recovered even
  if the first response was lost. Member preparation, submission, and
  recovery share one client deadline, 30 seconds by default. If the
  diagnostic supplies a manual retry command, pass the original Report
  body on standard input. See [Report recovery](docs/conventions/cli.md#report-recovery)
  and [client deadlines](docs/configuration.md#set-the-client-unary-deadline).
- After an uncertain Run write or a Run command ID conflict, the CLI
  directs you to `azami status --run` before you try another write.
  Formation commands explain how to configure a missing server address,
  and seating diagnostics refer to the seated Member when a Role changes
  hands.
- Member commands identify timeouts while checking the local Herdr
  session, including when checking it again before issuing a Member
  credential. Server calls keep their own deadline and diagnostics.
- Worker enrollment, pairing, and revocation consistently reject
  unsupported server addresses before reading credentials. Worker
  enrollment and startup report invalid connection timing before obtaining
  credentials.
- When the Herdr pane state keeps changing during a snapshot, the Worker
  bounds its refresh attempts and waits before subscribing again.
- Readiness checks distinguish a server that is still starting
  (`readiness_starting`, exit status 16) from a failed probe
  (`readiness_check_failed`, exit status 4). The server library preserves
  typed probe failures for health client setup, transport, and unexpected
  HTTP status. The CLI logs the cause and uses the same error code and retry
  guidance for failed probes. Readiness also requires a current Ledger
  reader lease.
- Server startup and explicit migration report Ledger connection failures
  as `ledger_unavailable` with a typed cause and retry guidance. The
  diagnostic keeps the database URL and credentials private. Migration
  failures use specific codes and recovery steps, and suggested commands
  preserve the deployment file selected by `--config` or `AZAMI_CONFIG`
  and instruct users to restore any original `AZAMI_DATABASE_URL`
  override without printing its value. See
  [failure codes and recovery](docs/conventions/cli.md#failure-codes-and-recovery).
- Startup and explicit migration reject a restored SQLite or PostgreSQL
  Ledger whose Event table is missing despite an applied migration. Use
  a complete backup to recover from `ledger_schema_incomplete`. See
  [restored Ledger validation](openspec/changes/define-central-server-deployment/specs/central-server-deployment/spec.md#scenario-a-restored-ledger-lacks-the-event-table).
- SQLite ledger command conflicts and migration rejections finish rolling
  back before returning the error, releasing the write lock for the next
  operation.

### Documentation and development

- The [README](README.md#one-formation-across-many-machines) shows how
  Workers on several machines join one Formation through a shared Ledger
  and links the live cross-machine Run and server replacement evidence.
  Contributors can regenerate the figures with
  [`cargo xtask figures`](docs/development.md#regenerate-figures).
- The [agent setup guide](docs/getting-started.md#enroll-and-start-a-worker)
  describes Claude Code inbound choices and links the
  [`crossSessionInbound` policy and Receipt checks](docs/architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).
- Public documentation uses [Azami as the product name](docs/conventions/naming.md),
  with lowercase spelling for commands, crate names, and paths.
- The repository checks skip generated protocol bindings when checking
  filenames. The [tooling configuration](.config/develop-tools.json) pins
  develop-tools 0.6.32.
- The [PostgreSQL test workflow](docs/development.md#continuous-integration)
  requires explicit opt-in for disposable test databases and validates the
  targets before running PostgreSQL tests.
- The [experiment contract](docs/experiments/README.md#experiment-contract)
  covers performance and latency trials, including related prototypes,
  investigations, and diagnoses. Preregister the trial and its criteria
  before measuring. Record the outcome and evidence, including unsuccessful
  attempts and baseline-only observations, and ship each decision with its
  matching [generated index entry](docs/experiments/improvements/README.md).

### Known limitations

- Codex native delivery passes the Message body and correlation token
  in process arguments. Other OS users on the same host may see both
  with `ps`. Do not use this route on hosts shared with other OS users.

## 2026-12

These December 6–7 development entries describe the
[v0.0.1 baseline](docs/release/v0-0-1.md).

- **Reduce development build work**: Set `debug = 1` for the development profile. Keep the existing Rust cache policy in CI after comparing it with a shared key.

- **Update serde_json for security fixes**: Use serde_json 1.0.157 in builds from the locked dependencies.

- **Define the public plugin hook contract**: Register server-start callbacks using the `azami-plugin` crate.

- **Expose server metrics on loopback**: Scrape readiness and ledger reachability counters from the local health listener.

- **Reject credentials before writing ledger events**: Reject events containing recognized credentials and omit the submitted text from the error.

- **Reduce SQLite ledger replay overhead**: Decode selected columns by position to reduce the work of reading events before replay.

- **Publish release archives and checksums**: Download the Azami executable for x86-64 Linux or Apple silicon macOS and verify its SHA-256 checksum.

- **Validate ledger migrations before startup**: Inspect ledger metadata before writing, apply eligible migrations, and report when a migration needs explicit execution.

- **Freeze the v1 ledger payload**: Store a versioned event payload so the SQLite ledger can read existing lifecycle events as the domain types evolve.

- **Make SQLite command retries idempotent**: Return the original result for a matching command ID and report a conflict when the ID is reused for different work.

- **Check server readiness against the ledger**: Report ready after database initialization and verify ledger reachability on subsequent probes.

- **Keep the API port consistent in Compose**: Use the configured API port inside and outside the container.

- **Report stable CLI failures**: Return distinguishable failure codes and exit statuses for server startup, readiness, and migration.

- **Persist and replay Formation lifecycle events**: Store Run, Member, and Assignment lifecycle events in SQLite and rebuild state in ledger order.

- **Model Assignment handover**: Transfer an open Assignment explicitly and preserve its history as a seat changes hands.

- **Parse versioned Formation files**: Define roles, a coordinator, and assignment defaults in TOML with source diagnostics for invalid input.

- **Add the central server container**: Run the server in the reference Docker Compose deployment with PostgreSQL.

- **Assemble one Azami executable**: Use one command line for server startup, migration, and help.

- **Connect to SQLite and PostgreSQL**: Use one configured database per deployment, including a direct PostgreSQL connection for Supabase.
