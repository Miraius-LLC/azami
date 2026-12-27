# Start a Worker with the Linux user manager

For first-time setup with an existing HTTPS Server, follow
[approval-code registration](getting-started.md#register-with-a-live-approval-code).
Registration configures the Worker service. If you use Herdr, run `herdr` in
its own terminal and leave it open. If the Worker is already running
in the foreground, [move it to the service](#move-a-foreground-worker-to-the-service).

This guide covers manual installation and maintenance of
`azami-worker.service` in the systemd user manager. It shares the macOS
service's enrollment, provider selection,
ownership, graceful-stop, and running-build contracts.

For a coordinated CLI, Worker, and Server update from an earlier
development build, follow the [upgrade procedure](operations/upgrade-v0-0-3.md).
Finish unresolved writes with the original CLI before replacing it.

## Resume a partial registration

Use a logged-in shell with access to its systemd user manager. A shell with
`umask 022` prevents group-writable directories from being created during
setup or enrollment. If the service reports an existing directory that
other users can write to, confirm it belongs to you and remove group and
other write access on that directory only. If it reports an unsafe adapter
configuration, check the named file if it exists and the parent directory.

When `azami node add SERVER` reports that registration is ready and then
reports a service error, the Node credential is already saved. After fixing
the service issue, run the same `azami node add SERVER` command to finish
installing the service. The existing registration is reused. Check the
result with `azami node show`.

## Move a foreground Worker to the service

Enroll the Worker and start Herdr as described in [getting started](getting-started.md).
Before Ctrl+C, record the exact socket from the foreground invocation,
including any invocation-only `AZAMI_WORKER_PROVIDER_SOCKET` value. Finish
current work and stop that Worker yourself. In the same logged-in user's
HOME, configuration and XDG runtime context, set the recorded socket in the
[approved adapter settings](worker-service.md#install-and-inspect), then run:

```sh
azami node add SERVER
azami node show
```

Install previews and verifies the selected endpoint. With the adapter enabled,
a new service uses the approved adapter socket, the deployment file socket,
or the discoverable default, in that order. A repeat install leaves a stopped
service stopped and a running Worker of the same build in place. To change the
saved socket, update the approved adapter settings and run
`azami worker restart`.

The unit is stored in `$XDG_CONFIG_HOME/systemd/user` (default
`~/.config/systemd/user`). Private ownership, lock, recovery and running-build
records are under `~/.local/state/azami/worker`. Paths must be absolute,
owned/trusted and free of symlinked directory components. Install creates
only its own `default.target.wants/azami-worker.service` symlink, with
no replacement of an existing file. Custom units, masks, drop-ins, changed
unit bytes, different loaded paths and stale manager definitions are
conflicts. Inspect and resolve them yourself; Azami never adopts them.

The unit runs the selected absolute executable entry through `/usr/bin/env -i`
with the saved non-secret allowlist. It neither starts Herdr nor installs
hooks. Keep the same XDG_RUNTIME_DIR used by your foreground Worker. If
Herdr is unavailable when the service starts, the Worker retries its saved,
approved socket. Seats and delivery recover when Herdr starts at that socket.
There is no crash respawn; inspect the failure and explicitly restart.

## Inspect and replace a build

To restart on the same build, verify the selected Worker executable matches
the running server and CLI builds:

```sh
azami node show
azami worker restart
azami node show
```

To switch builds, follow the
[coordinated development replacement](operations/upgrade-v0-0-3.md#replace-a-development-build)
and verify that the new build can reuse the existing Ledger.

`--executable /absolute/path/azami` at install supports a stable Homebrew
entry or a development build. The command also accepts `--working-directory` and
`--config /absolute/worker.toml`.
Selected version comes from the file's `--version`; running version comes
from the host startup record validated against the actual PID and process
start time. Status also reports the Worker delivery process when the service
connection is available. The service supervises the Worker process and
keeps the receipt socket open during a supported application replacement.
A legacy single-process Worker needs an explicit `azami worker restart`
once to enter this mode. See the [managed replacement contract](worker-service.md#replace-a-development-build)
for admission and receipt behavior.

Restart checks ownership and requests a non-blocking systemd stop. After
that request returns, it polls for an inactive process with a 30-second
window checked between observations. Each manager command has a separate
35-second timeout, including inspection and the stop request. The whole
operation can therefore exceed 30 seconds; there is no single end-to-end
30-second deadline. The unit's own `TimeoutStopSec=30` is independent of the
CLI polling window. The unit sets `SendSIGKILL=no`.
A timeout preserves files and starts no replacement. Explicit restart resets
only this unit's failed state before starting it; there is no automatic retry
loop or invocation of `systemctl restart` that could bypass the CLI checks.
The managed host keeps its receipt listener open until its delivery child
exits, including when a service stop request times out.
A manually running Worker is not stopped or duplicated.

### Replace a manual installation

Verify and extract the new archive in a staging directory using the
[release asset instructions](release.md#release-assets). Complete the
[coordinated replacement](operations/upgrade-v0-0-3.md#replace-a-development-build)
when changing builds. Stop the Worker with `azami worker stop`. Use
`azami --json node show` to confirm `"state": "stopped"` and `"pid": null`.
Keep a rollback copy, then place the new archive contents at the same
absolute path so the login service and agent integrations can find them.
Keep the bundled `popup/` directory alongside the binary. Run `azami --version`,
`azami worker restart`, and `azami node show` to verify the selected executable
and running Worker.

To label the current registration, see [Set a Worker display name](configuration.md#set-a-worker-display-name).

## Failures and logs

Both streams go to journal from process creation, including errors before
normal Worker initialization. Status prints this command:

```sh
journalctl --user --unit=azami-worker.service -n 100 --no-pager
```

Add `-f` to follow new entries. Retention is the administrator's journal
policy; Azami does not add macOS log rotation or modify journal settings.
The small private `running-build.json` is independent of journal retention.
No credentials or inherited environment dump are saved in the unit or
ownership record. Manager output is not echoed, because it may contain
unrelated environment values. A typed CLI failure points to status; journal
contains Worker/exec failure diagnostics. If the user bus is unavailable,
run these commands in the intended logged-in session with its user manager.

An interrupted registration retains its manifest and unit. Status shows
partial state; an explicit restart can resume a verified installation.
Uninstall retains evidence if manager unloading is not yet confirmed.

## Linger is your decision

Azami never enables or disables linger. Status reads existing linger when
available; JSON `boot_start` and `login_required` are null if it cannot be
observed. It prints the numeric UID in this optional command:

```sh
loginctl enable-linger YOUR_NUMERIC_UID
```

Review and run the exact line from status only if you want the entire user
manager to run without login. Host policy may require administrator approval.
This affects other user services too; uninstall does not undo it. Herdr,
agent windows and encrypted user storage may still require login. Existing
linger can already make this service start before login; a running Worker
cannot create those missing session resources.

## Upgrade an old registration

A unit installed before the explicit `azami worker start` command contains
an incompatible invocation. Use the previous binary to run
`azami node delete` before replacing it, then use the new binary for
`azami node add SERVER` with the recorded socket in the approved adapter
settings. Deleting the Node forgets the local registration, so a new approval
is required. If the executable was already replaced, status reports a
definition conflict with the same guidance as macOS. Keep the previous
binary available to remove that registration.
Do not edit the unit or manifest to bypass ownership checks. Retired files, receipts and journal remain available.

## Return to a foreground Worker

Run these commands in the same logged-in session as the service. First run
`azami --json node show` and save the values in `result.plan`, including the
executable, working directory, environment, provider socket, and optional
configuration file.

Stop the service and inspect it again:

```sh
azami worker stop && azami --json node show
```

Continue only if both commands succeed and the result shows
`"state": "stopped"` and `"pid": null`. If stopping cannot be confirmed,
leave the foreground Worker off and check the service journal.

In the command below, replace the example values with the saved ones.
Quote each replacement as one shell argument, for example
`'HOME=/saved/O'\''Brien'` for `HOME=/saved/O'Brien`.
Include each entry from `plan.environment`. Omit the socket assignment or
the `--config` option if the corresponding saved value is null.

```sh
cd '/saved/working-directory' &&
  /usr/bin/env -i 'HOME=/saved/home' 'PATH=/saved/path' \
    'AZAMI_WORKER_PROVIDER_SOCKET=/saved/provider.sock' \
    '/saved/bin/azami' worker start --config '/saved/worker.toml'
```

Keep this terminal open. Ctrl+C stops the foreground Worker. The local
registration and login startup setting are retained. Stop the foreground
Worker before restarting the service or ending the login session.

<a id="disposable-linux-acceptance-procedure-not-executed-on-macos"></a>

## Live Linux verification

Install, approval-code registration, login startup, same-build replacement,
and removal were verified in an Ubuntu 22.04 x86-64 VM using a local release
archive and a real systemd user session. Maintainers can follow the
[disposable Linux VM procedure](reviews/worker-autostart-linux.md#maintainer-verification-in-a-disposable-linux-vm)
to test service startup, restart, and recovery.

## Saved PATH and Codex delivery

See [Saved PATH and Codex delivery](configuration.md#saved-path-and-codex-delivery)
for installation, PATH changes, and how to check Codex availability.
