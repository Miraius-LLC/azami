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
Worker's startup build record. After replacing a file, the old process keeps
its old version until restart. Missing or rotated startup evidence is
`unknown`; it is never replaced with the selected executable's version.

Process state, Herdr availability, and server connection are separate.
This first version has no local server-connection probe, so readiness and
server connection remain `unknown`. A running process or available Herdr is
not proof of a server connection. Use the existing Worker diagnostics and
your normal Formation workflow to confirm end-to-end operation.

## Logs and removal

Status prints an exact, shell-quoted log command. The private directory is
`~/Library/Application Support/azami/org.azami.worker` (0700), with
`stdout.log` and `stderr.log` (0600). Startup build identity and existing
Worker diagnostics go to stderr. Neither service definition nor ownership
record contains credentials. The service clears inherited application
variables and supplies only HOME, a fixed system PATH, the selected socket,
and configured XDG config/data/runtime paths. Enrollment stays in the
existing protected credential store.

```sh
azami worker uninstall
```

Uninstall gracefully stops the owned Worker and removes only its verified
LaunchAgent and ownership record. It retains enrollment, receipts,
configuration and logs. Repeating uninstall is safe. Logs have no automatic
rotation in this first version. To archive or remove them, uninstall first,
handle only these two log files, then reinstall. Do not truncate an active
log if you need its startup identity evidence. OS logout/shutdown can impose
its own termination deadline; the CLI's no-force-kill guarantee does not
control power loss or OS termination.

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
