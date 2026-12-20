# Start a Worker at macOS login

For first-time setup with an existing HTTPS Server, run `herdr` in its own
terminal and leave it open. Follow [approval-code registration](getting-started.md#register-with-a-live-approval-code)
and select the Worker service in `azami setup`. If the Worker is already
running in the foreground, use [Install and inspect](#install-and-inspect)
to stop it and move to the service.

This guide covers manual installation and maintenance of the LaunchAgent
for your macOS user. For Linux, see the [systemd Worker guide](worker-service-linux.md).

For a coordinated CLI, Worker, and Server update from an earlier
development build, follow the [upgrade procedure](operations/upgrade-v0-0-3.md).
Finish unresolved writes with the original CLI before replacing it.

## Install and inspect

Before stopping your foreground Worker, record the exact socket from the
command or environment used to start it. If you supplied
`AZAMI_WORKER_PROVIDER_SOCKET` only for that invocation, it is not necessarily
set in another terminal. Keep the same HOME and XDG runtime context too.
After finishing current work, stop that Worker yourself with Ctrl+C. Then
install with the same socket (replace this example with your recorded value):

```sh
AZAMI_WORKER_PROVIDER_SOCKET=/absolute/saved/herdr.sock azami worker install
azami worker status
```

The installer detects an existing receipt lock and never stops a foreground
Worker. If you used only the documented default selection, plain
`azami worker install` preserves that selection.

Install shows the executable, configuration, working directory, and selected
Herdr socket before saving the service. Selection uses, in order,
`AZAMI_WORKER_PROVIDER_SOCKET`, `[worker].provider_socket` in a deployment
file, `HERDR_SOCKET_PATH`, and the
[existing default](configuration.md#share-the-local-herdr-endpoint). The first
selected endpoint must answer a read-only Herdr request. An unavailable
explicit endpoint never falls back to another session. No socket flag is
needed. A deployment file uses the existing placement:

```sh
azami worker --config /absolute/path/worker.toml install
```

Relative sockets in that file remain relative to its directory. Relative
socket environment values are resolved from the installation directory.
The absolute socket is saved, so later logins do not require exports. The
Worker waits with its existing backoff if Herdr starts later, and reconnects
when Herdr returns at the same socket. A different socket requires uninstall
and install with the intended selection; enrollment and receipts remain.

Install preserves the invoked executable entry, including a Homebrew
symlink. To choose a different executable explicitly:

```sh
azami worker install --executable /opt/homebrew/opt/azami/bin/azami
```

A source build can instead select the absolute path to `target/debug/azami`.
Keep that entry available across logins. Do not select a versioned Cellar
path. Default working directory is HOME; `--working-directory DIR` selects
another existing directory. Config sources and enrollment must work without
shell-only server/credential overrides.

The LaunchAgent is `~/Library/LaunchAgents/org.azami.worker.plist`.
It starts once now and once at each GUI login. It does not start before
login, start Herdr, install hooks, or automatically restart after a crash.
Repeating install for an owned registration preserves its executable entry,
configuration, working directory, and Herdr socket. It refreshes the saved
PATH from the invoking terminal. Use `azami worker restart` to start a stopped
registration. If the executable at the saved entry is missing or unusable,
restore it there and repeat install. Conflicting explicit inputs require
uninstall then install. An interrupted install retains its ownership record
for repair. Azami refuses unknown, edited, or symlinked service files.

## Replace a development build

Use matching server, Worker, and CLI builds. To restart the service on the
same build, verify the selected executable before restarting:

```sh
azami worker status
azami worker restart
azami worker status
```

To switch development builds, follow the
[coordinated replacement procedure](operations/upgrade-v0-0-3.md#replace-a-development-build).
Verify that the replacement can reuse the existing Ledger. Start the
matching server before restarting Workers or resuming CLI sessions.

### Convert the parent/child Worker once

For the one-time conversion from a parent/child service, `azami worker
install` leaves the running service active. It reports the need for a
planned restart when it can confirm that the selected build differs.
Run `azami worker restart` to drain active input and accepted Receipts
before stopping. Verify the
same Node and a single service PID. The existing registration, hook path
and spool are reused. New hooks can be interrupted during this planned
stop/start. Keep old hook executables available while the installed hook
configuration still invokes them.

Restart checks the executable, sends SIGTERM to the owned job, waits up to
30 seconds for exit, then starts it once. The launchctl startup request has a
20-second limit, allowing for launchd's default ten-second spawn throttle. A timeout leaves the registration
and files intact and starts no replacement. There is no force-kill option.
Status distinguishes the selected executable's `--version` and the
startup record of the running service. A registered older host can
still report a separate delivery PID through its read-only status.

### Receipt during a Worker outage

The Receipt hook retries a missing socket within its existing 900 ms
budget when the private endpoint directory and its owned
`receipt.lock` file are present. An absent socket without that marker
returns immediately. The lock file remains after a Worker stops, so a
previously used endpoint can spend the same budget while stopped.
The hook submits at most once per connection. The Worker acknowledges
intake after saving the Receipt locally.

A hook that exhausts its budget reports that the Receipt was not
acknowledged and lets the provider continue. If the hook never
connected, the Receipt was not stored. The Server retains the original
Message and Delivery reference. An offer interrupted before a conclusive
outcome stays unknown until evidence confirms it. Check
`azami message list --sent` for the original Message. Reconciliation
looks for the original input or Receipt and can leave the outcome
unknown when evidence is unavailable.

## Logs and removal

Status prints an exact, shell-quoted log command. The private directory is
`~/Library/Application Support/azami/org.azami.worker` (0700). Each stream
has `stdout.log` or `stderr.log`, plus one `.log.1` previous file (0600).
Each file is capped at 1 MiB, for at most 4 MiB of managed diagnostic logs.
Retention runs inside the Worker without a stop or a separate supervisor.
Files stay at stable paths, so use `tail -F` when following across truncation.
The separate `running-build.json` is less than 4 KiB and is checked against
the current PID and process start time. It survives log retention.

A dedicated pipe drain feeds each disk writer through a bounded 128 KiB
queue. When the queue is full, diagnostic chunks are omitted and a later
marker reports omitted bytes when possible. Disk failures disable that
writer until restart while the pipe keeps draining. Shutdown closes the log pipes and waits up to 500 ms in total for queued
diagnostics to finish. A blocked writer or inherited pipe cannot extend this
budget; diagnostics still pending at the deadline can be lost. This is best-effort
local diagnosis, not an audit ledger. Delivery never waits on the disk log
writer. The startup build record is written separately before delivery.
launchd sends early stderr to the private `startup.log`; stdout goes to
`/dev/null`. Status also prints the startup-log command. At each startup,
`startup.log` is truncated if larger than 64 KiB, before service validation
and normal log setup. It contains startup failures, not ongoing diagnostics. Use a build supporting these
service commands, rather than an older binary with no managed-log support.

Neither service definition nor ownership record contains credentials. The
service clears inherited application variables and supplies only HOME,
saved absolute PATH entries, the selected socket, configured XDG config/data/runtime
paths and its private service-state path. Enrollment stays in the existing
protected credential store.

```sh
azami worker uninstall
```

Uninstall gracefully stops the owned Worker and moves its LaunchAgent and
ownership record into private recovery directories. It never deletes the
moved files, including edits made through an open descriptor after the move.
The result lists the retained paths (`retained_files` in JSON). Keep them
until you have inspected their contents. A failure after the first move
reports the recovery directory; no automatic cleanup removes its contents.
Creation also refuses to replace a file that appeared while Herdr was being
verified. Interrupted operations retain their recovery evidence.

Enrollment, receipts, configuration, logs and the small build record remain.
Repeating uninstall is safe. OS logout/shutdown can impose its own deadline;
the CLI's no-force-kill guarantee does not control power loss or OS termination.
A service created by an earlier unreleased definition format must be
uninstalled with that build before installing this one; edited or obsolete
definitions are never silently adopted. In particular, a definition that starts
`azami worker` must be removed with the previous binary before switching to
`azami worker start`. If the binary was already replaced, `worker status`
reports a definition conflict and directs you to use the previous binary
for `worker uninstall`, then the new binary for `worker install`. Do not
edit the owned plist or manifest to bypass the check.

## Return to a foreground Worker

Before uninstalling, record the saved socket, config and runtime context
from status. Keep that socket value for the foreground invocation, then run:

```sh
azami worker uninstall
azami worker status
```

Confirm `Installed: false`, `Worker status: not_loaded` and `pid: -` (JSON:
`installed: false`, `loaded: false`, `pid: null`). If uninstall reports a
stop timeout or conflict, resolve it first; do not start a second Worker.
Once the managed process is confirmed stopped, use the same HOME and
XDG runtime context in the intended Herdr session:

```sh
AZAMI_WORKER_PROVIDER_SOCKET=/absolute/saved/herdr.sock azami worker start
```

Keep that terminal open and use Ctrl+C to stop it. If the service used a
nondefault deployment file, use `azami worker start --config /absolute/worker.toml`.
No re-enrollment or hook reinstall is needed.

If a Worker exits with status 14 after the Server connection drops during
a Receipt report, run `azami worker status` and restart the same
installed Worker with `azami worker restart`. Inspect the original
Delivery's Receipt before deciding how to proceed. Do not send its input
again. A managed Claude launcher can remain running through this Worker
failure.

## Screen examples

Paths and PIDs below are illustrative. `--lang ja` selects Japanese;
`--json` returns the same observations as structured fields. Install's
preview goes to stderr and the final result goes to stdout.

```text
$ azami --lang en worker install
Worker login service plan:
  executable: /absolute/bin/azami
  Herdr: /absolute/herdr.sock (HERDR_SOCKET_PATH)
  working directory: /absolute/home
  config: (default)
Herdr verified. This socket will be saved. (HERDR_SOCKET_PATH)
Worker status: running (pid: 4100)
Installed: true; Enabled at login: true
Selected build: azami 0.0.3-dev (commit abc123; source clean)
Running build: 0.0.3-dev (abc123 clean)
Executable: /absolute/bin/azami
Herdr: /absolute/herdr.sock (available)
Starts after login. Does not respawn after a crash.
Server connection is not observed by this command; inspect Worker diagnostics. A running process alone does not prove it is connected.
Logs: tail -n 100 '/absolute/home/Library/Application Support/azami/org.azami.worker/stderr.log'
tail -n 100 '/absolute/home/Library/Application Support/azami/org.azami.worker/startup.log'
Next: azami worker status; azami worker restart
```

A repeat install shows the same preview and status, omits the new-verification
line, and retains PID 4100. After replacing the binary, status can show:

```text
Selected build: azami 0.0.3-dev (commit def456; source clean)
Running build: 0.0.3-dev (abc123 clean)
```

After restart, the PID changes and running build becomes `def456`. Japanese
status begins with `Worker の状態`, `登録済み`, `ログイン時に起動`,
`選択中の版`, and `稼働中の版`. Uninstall reports:

```text
Retained file: /absolute/home/Library/Application Support/azami/org.azami.worker/recovery/removed-example/org.azami.worker.plist
Retained file: /absolute/home/Library/Application Support/azami/org.azami.worker/recovery/removed-example2/ownership.json
Worker status: not_loaded (pid: -)
Installed: false; Enabled at login: false
Selected build: unknown
Running build: unknown
No login service is installed. Enrollment and logs are retained.
Logs: tail -n 100 '/absolute/home/Library/Application Support/azami/org.azami.worker/stderr.log'
tail -n 100 '/absolute/home/Library/Application Support/azami/org.azami.worker/startup.log'
Next: azami worker install
```

<a id="manual-loginreboot-acceptance"></a>

## Verify Worker startup after login or reboot

Use these steps with a build that supports the login service. Reboot
verification requires a real macOS login session.

1. Record the foreground Worker's socket before Ctrl+C. Finish current work,
   keep Herdr running, and stop the foreground Worker yourself. Run
   `azami --version`, then install with the recorded
   `AZAMI_WORKER_PROVIDER_SOCKET` as shown above. Check the
   displayed executable and socket match your installation.
2. Run `azami worker status`. Record the selected and running versions,
   PID, saved socket and log command. Run install again and confirm the PID
   is unchanged. Check the normal Formation workflow still works.
3. Reboot the Mac yourself, log in, and run status without starting a
   foreground Worker. Confirm a new PID and the expected running build.
   Login is required; FileVault and the login keychain follow macOS policy.
4. If Herdr is not running yet, confirm provider availability is unavailable,
   then start Herdr at the saved socket. Confirm availability returns and
   the normal Formation workflow works without exports or re-enrollment.
5. For a new build, follow the coordinated replacement procedure. Confirm
   the running server and Worker and the selected CLI use matching builds.
   Test uninstall and reinstall on the new build and verify that
   the enrollment remains usable.

Record outcomes, failures and skipped steps in the release acceptance
record. Do not mark reboot or end-to-end acceptance complete based only on
unit tests or the disposable LaunchAgent fixture.

## Saved PATH and Codex delivery

Install saves the invoking terminal's absolute PATH entries, in order. Empty
and relative entries are discarded; no current-directory fallback is added.
Only the existing non-secret environment allowlist is persisted. This keeps
Codex and dependencies such as node available to both LaunchAgent and systemd
Workers without importing shell profiles or credential variables.

Run `azami worker install` from the terminal whose PATH can run Codex. A
changed PATH is saved for the next Worker start without stopping the service.
Run `azami worker restart` to apply it to a running Worker. A stopped Worker
uses it at the next start. The Herdr socket and other settings stay as saved.
Install refuses a PATH with no usable absolute entries.

Install/status show the Codex executable found with the saved environment
and working directory, using delivery's `codex queue --help` capability check.
JSON exposes `codex_executable`, `codex_delivery`, `minimal_service_path` and
`codex_repair_commands`; null executable/unavailable means Codex-window
delivery cannot work, although registration may proceed. A ready executable
is not proof of a live session or successful delivery. Confirm actual delivery
from the registered Worker before relying on the service.

### Reboot verification

A [manual macOS reboot test](../openspec/changes/autostart-services/tasks.md#current-macos-acceptance-boundary)
confirmed that the Worker started at login, existing seats recovered after
Herdr reopened the agent panes, and Tasks and Results completed a round trip.

The same login exposed a service status parsing problem that hid the PID
and running version. Unknown status must never be treated as stopped for
restart or uninstall. The parser repair has automated fixture coverage. Its status output after
a real login has yet to be verified.
