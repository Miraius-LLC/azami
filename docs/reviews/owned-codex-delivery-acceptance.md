# Installed owned Codex Delivery acceptance

Use this runbook for 2.4 and 3 of the [owned Codex Delivery tasks](../../openspec/changes/deliver-tasks-to-owned-codex/tasks.md).
Keep one evidence set per OS and candidate. Use a separate eligible coordinator.
Record any unavailable function as blocked and any missed observation as unverified.

## Rehearse with scripted providers

From the checkout on Linux or macOS, use Bun, Rust and OpenSSL, and obtain the shared heavy-check slot.

```sh
target=$(mktemp -d /var/tmp/azac-build.XXXXXX)
CARGO_TARGET_DIR="$target" run-heavy-check -- bun docs/reviews/fixtures/owned-codex-acceptance/run.ts rehearse /var/tmp
```

The runner exercises separate fixtures for provider frames and console behavior,
scoped Task tools, Messages, cancellation, deferred recovery and Receipt continuity.
It also starts and restarts a loopback TLS Server with its own SQLite Ledger.
On Linux, test fixtures use `/dev/shm`. Save the output as scripted rehearsal
evidence, then delete the disposable build directory. The runner cleans its
test and Server directories. Installed qualification requires the actual sessions below.

## Prepare an installed run

Use disposable OS logins or VMs, including on the coordinator, for native
credential stores and service-manager isolation. Put the absolute directories
of the candidate Azami, Herdr and providers on PATH. Use a separate provider
login in each disposable profile and record Azami and provider versions,
console, OS and backend. Keep the previous and replacement binaries available.

On the Linux or macOS Server machine, initialize once:

```sh
script="$PWD/docs/reviews/fixtures/owned-codex-acceptance/run.ts"
fixture=$(bun "$script" init /var/tmp)
bun "$script" shell "$fixture" "$AZAMI_BIN_DIR" azami server start --config server.toml
```

Use `bun "$script" shell "$fixture" "$AZAMI_BIN_DIR"` in each Unix trial
terminal. It gives the terminal a fresh home, runtime, config and Herdr
session. Keep this profile and working directory for the fixture.

```sh
azami server check-ready --config server.toml
azami server trust-export "$AZAMI_SERVER_URL" --config server.toml > trust.json
azami worker trust-import trust.json
azami login "$AZAMI_SERVER_URL"
```

From the second fixture shell run `azami server admin approve --config server.toml`
and compare the origin and displayed verification phrase. In the requesting
shell use `azami worker join "$AZAMI_SERVER_URL" --code`, then approve with
`azami approve "$AZAMI_SERVER_URL"` from the Operator shell. Give additional
Workers their own profile and registration for the same fixture origin.
Follow the [Herdr and Worker walkthrough](../getting-started.md#register-with-a-live-approval-code)
for panes and the separate coordinator. Use the supported coordinator path
in a pane named `lead` and a new shell pane named `receiver`.

| Receiver OS | Worker and receiver commands |
| --- | --- |
| Linux | In the fixture profile run `herdr --session "$HERDR_SESSION"`. In a second fixture shell run `herdr status server --json`, confirm the named session, and use its socket in `AZAMI_WORKER_PROVIDER_SOCKET="$socket" azami worker start`. Run `azami agent run codex --team TEAM-ID` in the new receiver pane with the intended Team ID. |
| macOS | Use the same Unix commands from the disposable login with the installed build and real terminal. |
| Windows 11 x64 | In a standard user's disposable interactive login, use matching native Azami, Herdr and Codex. Use the exact fixture origin through a loopback forward to the Unix Server. In PowerShell set `$env:AZAMI_SERVER_URL = 'https://localhost:PORT'` to that origin and `$env:CODEX_HOME = Join-Path $HOME 'azami-acceptance-codex'`. Transfer only `trust.json`. Run `azami.exe worker trust-import .\trust.json` and `azami.exe worker join $env:AZAMI_SERVER_URL --code`, and approve from the fixture Operator. Run `azami.exe worker start` and `azami.exe agent run codex` in separate panes of the same Herdr session. Use the Unix coordinator. |

Confirm the current Node, generation and owned launch in the picker.
Seat the receiver before its first prompt. A manual-only capability
negotiation, including on Windows, blocks automatic qualification.
Record manual Task list and Result separately if they work.
Before the Worker replacement case on Unix, move the trial Worker to
its managed service under the disposable login. Use the
[Linux](../worker-service-linux.md#move-a-foreground-worker-to-the-service) or
[macOS](../worker-service.md) guide. Finish this setup before starting
the in-flight workload, and record the host and child status.

## Run the workload

Run the following in the coordinator pane. Use immutable Team, Member
and Task IDs from the responses. For each later Task use a new Command ID
and the instructions in the table. Reconcile any unknown write with its
original Command ID on the same Ledger before advancing.

```sh
azami --json team create owned-acceptance --formation formation.toml --seat 'lead=lead@lead' --seat 'receiver=receiver@receiver' --command-id acceptance-team
azami --json team show --team owned-acceptance
azami --json task create --team "$team" --member "$member" --summary 'Calculate 2 + 2, then list your Tasks and report the result.' --acceptance 'Result is 4 for this Task.' --command-id acceptance-first
azami --json task read "$task" --team "$team" --history
azami --json task close "$task" --team "$team" --command-id acceptance-first-close
```

Use the result of `task create` to set `task` before running read and
close. A distinct cancellation Task can use the summary
“Wait for the coordinator's acceptance decision and leave files unchanged.”
Keep at least one Task open with a question and an answer for each
replacement case. Record the last known Command and Delivery IDs before
changing any process.

| Check | Operation | Evidence required |
| --- | --- | --- |
| 2.4 First and deferred Task | Send at idle, then send a second Task with an unsent draft or active turn. End that condition without a nudge. Exercise eligible stock Codex and Claude traffic alongside a manual pane. | First launch had zero prompts before seating. Each eligible Task creates one automatic provider turn and one correlated Receipt. The receiver lists its Task and records one Result; the coordinator reads it and closes the Task. The deferred Task submits zero times before idle and once after. Manual panes receive zero automatic input. |
| 3.1 Same-Task Message round trip | Ask the receiver within an open Task to get a value from the lead before reporting. Use `azami --json message read --team "$team" --history` and reply with `printf '%s\n' 'Acceptance value is 4' \| azami --json message write member --member "$member" --team "$team"`. Read and close the original Task after the Result. | One question and one reply with expected actors. The reply wakes the idle receiver, which reports on the original Task. Record Progress or the documented Message path. If scoped Messages are unavailable, mark the row blocked and leave the Task history intact. |
| 3.2 Cancellation | Run idle, active turn and unresolved approval cases using `azami --json task cancel "$task" --team "$team" --reason 'Acceptance reason' --command-id "$cancel_id"`. Repeat with stale placement and unknown prior submission. | The same reason arrives once at idle and remains pending while busy, with no automatic approval or interruption. It comes through at idle without a nudge. Record coordinator pending, deferred and unknown states. Stale placement and unknown prior submission produce no new input. |
| 3.3 Worker replacement | Keep one owned Delivery in flight. Where supported, run `azami worker install --executable "$replacement_binary"` in the disposable managed-Worker login. Capture `azami --json worker status` before and after. Leave Server and Codex running. | Same host, listener and owned launch; new child/build and Worker generation. Original Task and Messages stay usable. Proven unsent work can continue once. An unknown outcome remains subject to reconciliation with no retransmission. Foreground restart or reseating does not qualify live child continuity. |
| 3.3 Server replacement | With another in-flight owned Delivery, drain and stop the disposable Server. Start the replacement with `azami server start --config server.toml` in the same fixture directory. Leave Worker and Codex running. | Same origin, Ledger and owned launch. Record Ready and Worker reconnect. Preserve original Task, Messages and Delivery identity, including late Receipt reconciliation and zero duplicate input. |
| 3.3 Fresh launch and reboot | Independently restart Codex and reboot the receiver with an open Task and Messages. Authorize reseating on each fresh launch. Reconcile the old Ledger in the [cutover rehearsal](../operations/upgrade-v0-0-3.md). | New launch identity, explicit seating, same open Task and Messages. Continue only proven unsent work and keep any unknown effect on its original Ledger. |
| 3.4 Coordinator workflow | Repeat from Team creation to Task, Messages, cancellation, Result read and close with the approved coordinator workflow. | Save the coordinator decision and console version with automatic and manual results. Stock retirement stays gated on the platform and scope decisions. |

For each row save the synthetic CLI JSON and the terminal trace, including
provider turn IDs or frame counts where available. A Receipt by itself
does not establish the provider write count. For replacement use a provider
or Receipt trace to locate the in-flight boundary and record exact identities.
Record the idle path separately from the running-turn and approval paths.
The lower-level frame-order, typing, suspend and loss cases in sections
1 and 2.1–2.3 retain their own acceptance criteria.

From outside the fixture shell, capture read-only Ledger evidence by immutable Team ID:

```sh
bun "$script" ledger "$fixture" "$team" > acceptance-ledger.json
```

Compare Task, Command, Delivery and Receipt IDs, event order and Command
ranges before and after each replacement. Sanitize evidence before sharing.
Keep codes, verification phrases, keys and private configuration outside captures.

Stop the fixture providers, Herdr, Worker and Server. Uninstall a managed
Worker through the normal command under the disposable login. Retain the
selected evidence outside the fixture, then discard the fixture, its DB,
the disposable login or VM and the disposable build outputs.
