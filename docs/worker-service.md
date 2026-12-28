# Start a Worker at macOS login

Follow [approval-code registration](getting-started.md#register-with-a-live-approval-code)
to configure the Worker at login. If a foreground Worker is already
running, follow [Install and inspect](#install-and-inspect).

This guide covers manual installation and maintenance of the LaunchAgent
for your macOS user. For Linux, see the [systemd Worker guide](worker-service-linux.md).

For a coordinated CLI, Worker, and Server update from an earlier
development build, follow the [upgrade procedure](operations/upgrade-v0-0-3.md).
Finish unresolved writes with the original CLI before replacing it.

## Install and inspect

Finish current work before stopping a foreground Worker with Ctrl+C.
Keep the same HOME and XDG runtime context. If Herdr integration is enabled,
record its socket before stopping the Worker and put the absolute path in the
[trusted user configuration](configuration.md#user-settings):

```toml
[plugins.herdr.worker]
enabled = true
socket = "/absolute/saved/herdr.sock"
```

```sh
azami node add SERVER
azami node show
```

The installer detects an existing receipt lock and leaves the foreground
Worker running. With the adapter enabled, a new service selects the socket
in the approved adapter settings first, then `[worker].provider_socket` in
the deployment file, then the
[default socket](configuration.md#share-the-local-herdr-endpoint) if discoverable.
It verifies the selected endpoint with a read-only request and prints the
executable, configuration, working directory, and selected socket. Shell
socket overrides apply to foreground invocations. To supply a deployment file:

```sh
azami node add SERVER --config /absolute/path/worker.toml
```

Relative sockets in the deployment file resolve from its directory. The
service saves the selected absolute socket. If Herdr is unavailable at login,
the Worker waits for it at that socket and recovers seats and delivery when
it starts.

To change the saved socket, update `[plugins.herdr.worker].socket` in the
trusted user configuration, start Herdr at the new socket, and run
`azami worker restart`. Verify the socket with `azami node show`.
`azami node delete` removes the service and forgets the local registration.
Receipt files remain. A later `azami node add SERVER` requires a new approval.

Install preserves the invoked executable entry, including a Homebrew
symlink. To choose a different executable explicitly:

```sh
azami node add SERVER --executable /opt/homebrew/opt/azami/bin/azami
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
azami node show
azami worker restart
azami node show
```

To switch development builds, follow the
[coordinated replacement procedure](operations/upgrade-v0-0-3.md#replace-a-development-build).
Verify that the replacement can reuse the existing Ledger. Start the
matching server before restarting Workers or resuming CLI sessions.

When the service supports switching the Worker without a full restart, it
keeps the receipt socket open, pauses new deliveries, and lets the old
Worker finish. The server must confirm that any pending sends can safely
be offered again. The replacement forwards Receipts saved during the
switch, which can finish even if the installer disconnects. When available,
status shows separate PIDs for the service supervisor and the Worker handling
delivery.

On macOS and Linux, if the delivery child exits unexpectedly, the live
supervisor waits for the operating system to confirm and reap it. The
supervisor attempts recovery once with the same verified executable and Node,
while keeping saved Receipts. A stop, restart, or replacement takes precedence.
Recovery never repeats admitted or uncertain input. If recovery fails or the
child exits again, check `azami node show` and the Worker logs, then run
`azami worker restart`.

An older single-process registration needs an explicit `azami worker restart`
once the matching components are staged. This restart stops the receipt listener.
Keep old hook executables available as long
as the installed hook configuration invokes them.

Restart checks the executable, sends SIGTERM to the owned job, waits up to
30 seconds for exit, then starts it once. The launchctl startup request has a
20-second limit, allowing for launchd's default ten-second spawn throttle. A timeout leaves the registration
and files intact and starts no replacement. There is no force-kill option.
The managed host keeps its receipt listener open until its delivery child
exits, including when a service stop request times out.
Status separates the selected executable's `--version` from the current
host's small `running-build.json` startup record. Log retention does not
remove this record. The service supervisor keeps its build when the Worker process changes.
Missing or invalid startup evidence is
`unknown`; it is never replaced with the selected executable's version.

Process state, Herdr availability, and server connection are separate.
Managed delivery readiness reflects the last verified control handshake.
Use the existing Worker diagnostics and your normal Formation workflow to
confirm ongoing end-to-end operation.

To label the current registration, see [Set a Worker display name](configuration.md#set-a-worker-display-name).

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
azami node delete
```

Uninstall gracefully stops the owned Worker and moves its LaunchAgent and
ownership record into private recovery directories. It never deletes the
moved files, including edits made through an open descriptor after the move.
The result lists the retained paths (`retained_files` in JSON). Keep them
until you have inspected their contents. A failure after the first move
reports the recovery directory; no automatic cleanup removes its contents.
Creation also refuses to replace a file that appeared while Herdr was being
verified. Interrupted operations retain their recovery evidence.

The selected local credential and origin are cleared after service removal.
Receipts, configuration, logs and the small build record remain.
Repeating uninstall is safe. OS logout/shutdown can impose its own deadline;
the CLI's no-force-kill guarantee does not control power loss or OS termination.
A service created by an earlier unreleased definition format must be
uninstalled with that build before installing this one; edited or obsolete
definitions are never silently adopted. In particular, a definition that starts
`azami worker` must be removed with the previous binary before switching to
`azami worker start`. If the binary was already replaced, `node show`
reports a definition conflict and directs you to use the previous binary
for `node delete`, then the new binary for `node add SERVER`. Do not
edit the owned plist or manifest to bypass the check.

## Return to a foreground Worker

Record the saved socket, config and runtime context from `azami node show`.
Stop the managed process while preserving its enrollment:

```sh
azami worker stop
azami node show
```

Once the managed process is confirmed stopped, use the same HOME and
XDG runtime context in the intended Herdr session:

```sh
AZAMI_WORKER_PROVIDER_SOCKET=/absolute/saved/herdr.sock azami worker start
```

Keep that terminal open and use Ctrl+C to stop it. If the service used a
nondefault deployment file, use `azami worker start --config /absolute/worker.toml`.
Managed stop and restart use the saved service definition.
Stop the foreground Worker before logging out or restarting the managed
Worker. The login definition and enrollment remain available.

## Receipt during a Worker outage

If a Worker exits with status 14 after the Server connection drops during
a Receipt report, run `azami node show` and restart the same
installed Worker with `azami worker restart`. Inspect the original
Delivery's Receipt before deciding how to proceed. Do not send its input
again. A managed Claude launcher can remain running through this Worker
failure.

## Screen examples

Paths and PIDs below are illustrative. `--lang ja` selects Japanese;
`--json` returns the same observations as structured fields. Install's
preview goes to stderr and the final result goes to stdout.

```text
$ azami --lang en node add SERVER
Worker login service plan:
  executable: /absolute/bin/azami
  Herdr: /absolute/herdr.sock (HERDR_SOCKET_PATH)
  working directory: /absolute/home
  config: (default)
The terminal adapter responded. This socket will be saved. (HERDR_SOCKET_PATH)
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
Next: azami node show; azami worker restart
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
Logs: tail -n 100 '/absolute/home/Library/Application Support/azami/org.azami.worker/stderr.log'
tail -n 100 '/absolute/home/Library/Application Support/azami/org.azami.worker/startup.log'
Next: azami node add SERVER
```

<a id="manual-loginreboot-acceptance"></a>

## Verify Worker startup after login or reboot

Use these steps with a build that supports the login service. Reboot
verification requires a real macOS login session.

1. Record the foreground Worker's socket before Ctrl+C. Finish current work,
   keep Herdr running, and stop the foreground Worker yourself. Run
   `azami --version`, set the recorded socket in the approved adapter
   settings, then run `azami node add SERVER`. Check the displayed executable
   and socket match your installation.
2. Run `azami node show`. Record the selected and running versions,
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

See [Saved PATH and Codex delivery](configuration.md#saved-path-and-codex-delivery)
for installation, PATH changes, and how to check Codex availability.

### Reboot verification

A [manual macOS reboot test](reviews/worker-autostart-macos.md#reported-reboot-and-login)
confirmed that the Worker started at login, existing seats recovered after
Herdr reopened the agent panes, and Tasks and Results completed a round trip.

The same login exposed a service status parsing problem that hid the PID
and running version. Unknown status must never be treated as stopped for
restart or uninstall. The parser repair has automated fixture coverage. Its status output after
a real login has yet to be verified.
