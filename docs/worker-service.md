# Start a Worker at macOS login

The unreleased macOS Worker commands manage one LaunchAgent for your user.
Enroll the Worker and start Herdr first, following
[getting started](getting-started.md#enroll-and-start-a-worker). Linux Worker
and server service installation are later stages and are not available yet.

## Install and inspect

If a foreground `azami worker` is running, stop it yourself with Ctrl+C in
its terminal after finishing the work you intend to keep running. The
installer detects the existing receipt lock, explains this step, and never
stops that Worker. Use the same HOME and XDG runtime context as your normal
Worker and Member commands.

```sh
azami worker install
azami worker status
```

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
A repeat install with identical inputs reports the existing state without
restarting a loaded service. Changed installation inputs require uninstall
then install. An interrupted install retains its ownership record for an
explicit retry. Unknown, edited or symlinked service files are conflicts;
Azami never adopts them automatically.

## Replace a daily development build

For a compatible update at the same stable executable entry:

```sh
azami worker status
# Build or install the compatible replacement at the same entry.
azami worker restart
azami worker status
```

Restart checks the executable, sends SIGTERM to the owned job, waits up to
30 seconds for exit, then starts it once. A timeout leaves the registration
and files intact and starts no replacement. There is no force-kill option.
Status separates the selected executable's `--version` from the current
Worker's small `running-build.json` startup record. Log retention does not
remove this record. After replacing a file, the old process keeps
its old version until restart. Missing or invalid startup evidence is
`unknown`; it is never replaced with the selected executable's version.

Process state, Herdr availability, and server connection are separate.
This first version has no local server-connection probe, so readiness and
server connection remain `unknown`. A running process or available Herdr is
not proof of a server connection. Use the existing Worker diagnostics and
your normal Formation workflow to confirm end-to-end operation.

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
writer until restart while the pipe keeps draining. Shutdown does not wait
for a blocked writer; queued diagnostics can be lost. This is best-effort
local diagnosis, not an audit ledger. Delivery never waits on the disk log
writer. The startup build record is written separately before delivery.
launchd's fallback stdout/stderr go to `/dev/null`; the managed Worker owns
bounded logging after startup validation. Use a build supporting these
service commands, rather than an older binary with no managed-log support.

Neither service definition nor ownership record contains credentials. The
service clears inherited application variables and supplies only HOME, a
fixed system PATH, the selected socket, configured XDG config/data/runtime
paths and its private service-state path. Enrollment stays in the existing
protected credential store.

```sh
azami worker uninstall
```

Uninstall gracefully stops the owned Worker and removes only its verified
LaunchAgent and ownership record. Before deleting a definition, it moves it
into a private recovery directory and checks the moved bytes. A concurrent
edit is restored without replacing a newer file at the original path. If
restoration is impossible, the error reports the retained recovery path.
Do not delete that file until you have compared it with the original.
Creation also refuses to replace a file that appeared while Herdr was being
verified. Interrupted operations retain their ownership record.

Enrollment, receipts, configuration, logs and the small build record remain.
Repeating uninstall is safe. OS logout/shutdown can impose its own deadline;
the CLI's no-force-kill guarantee does not control power loss or OS termination.
A service created by an earlier unreleased definition format must be
uninstalled with that build before installing this one; edited or obsolete
definitions are never silently adopted.

## Return to a foreground Worker

Record the saved socket, config and runtime context from status, then run:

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
azami worker
```

Keep that terminal open and use Ctrl+C to stop it. If the service used a
nondefault deployment file, use `azami worker --config /absolute/worker.toml`.
If the current session does not select the saved socket, use
`AZAMI_WORKER_PROVIDER_SOCKET=/absolute/saved/herdr.sock azami worker`.
No re-enrollment or hook reinstall is needed.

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
Worker status: not_loaded (pid: -)
Installed: false; Enabled at login: false
Selected build: unknown
Running build: unknown
No login service is installed. Enrollment and logs are retained.
Logs: tail -n 100 '/absolute/home/Library/Application Support/azami/org.azami.worker/stderr.log'
Next: azami worker install
```

## Manual login/reboot acceptance draft

This procedure is for the person using the daily Mac, after the integrated
0.0.3-dev build is available. The automated tests do not reboot the Mac.

1. Finish current work, keep Herdr running, and stop the foreground Worker
   yourself. Run `azami --version`, then `azami worker install`. Check the
   displayed executable and socket are the intended daily installation.
2. Run `azami worker status`. Record the selected and running versions,
   PID, saved socket and log command. Run install again and confirm the PID
   is unchanged. Check the normal Formation workflow still works.
3. Reboot the Mac yourself, log in, and run status without starting a
   foreground Worker. Confirm a new PID and the expected running build.
   Login is required; FileVault and the login keychain follow macOS policy.
4. If Herdr is not running yet, confirm provider availability is unavailable,
   then start Herdr at the saved socket. Confirm availability returns and
   the normal Formation workflow works without exports or re-enrollment.
5. For the next compatible daily build, replace the selected executable,
   inspect both versions, restart, and confirm the running build changed.
   Test uninstall/reinstall when convenient; enrollment must remain usable.

Record outcomes, failures and skipped steps in the release acceptance
record. Do not mark reboot or end-to-end acceptance complete based only on
unit tests or the disposable LaunchAgent fixture.
