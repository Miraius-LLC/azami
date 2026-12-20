# Start a Worker with the Linux user manager

For first-time setup with an existing HTTPS Server, run `herdr` in its own
terminal and leave it open. Follow [approval-code registration](getting-started.md#register-with-a-live-approval-code)
and select the Worker service in `azami setup`. If the Worker is already running
in the foreground, [move it to the service](#move-a-foreground-worker-to-the-service).

This guide covers manual installation and maintenance of
`azami-worker.service` in the systemd user manager. It shares the macOS
service's enrollment, provider selection,
ownership, graceful-stop, and running-build contracts. Tests with mock
managers on macOS passed. Acceptance on a live Linux session is pending.

For a coordinated CLI, Worker, and Server update from an earlier
development build, follow the [upgrade procedure](operations/upgrade-v0-0-3.md).
Finish unresolved writes with the original CLI before replacing it.

## Move a foreground Worker to the service

Enroll the Worker and start Herdr as described in [getting started](getting-started.md).
Before Ctrl+C, record the exact socket from the foreground invocation,
including any invocation-only `AZAMI_WORKER_PROVIDER_SOCKET` value. Finish
current work and stop that Worker yourself. In the same logged-in user's
HOME, configuration and XDG runtime context, run:

```sh
AZAMI_WORKER_PROVIDER_SOCKET=/absolute/saved/herdr.sock azami worker install
azami worker status
```

Use your recorded socket, not the illustrative path. Install previews and
verifies that endpoint before saving it. Default selection is unchanged:
explicit Worker socket environment, deployment configuration, HERDR_SOCKET_PATH,
then the documented default. A repeat install keeps a stopped registration
stopped and leaves an already running Worker of the same build in place. Use restart
deliberately to start a stopped registration.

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
hooks. Keep the same XDG_RUNTIME_DIR used by your foreground Worker. Herdr
may start later: the Worker keeps its existing backoff/reconnection loop.
There is no crash respawn; inspect the failure and explicitly restart.

## Inspect and replace a build

To restart on the same build, verify the selected Worker executable matches
the running server and CLI builds:

```sh
azami worker status
azami worker restart
azami worker status
```

To switch builds, follow the
[coordinated development replacement](operations/upgrade-v0-0-3.md#replace-a-development-build)
and verify that the new build can reuse the existing Ledger.

`--executable /absolute/path/azami` at install supports a stable Homebrew
entry or a development build. `--working-directory` and the existing
`azami worker --config /absolute/worker.toml install` placement are supported.
Selected version comes from the file's `--version`; running version comes
from the startup record validated against the actual PID and process
start time. A previous parent/child service can still report the separate
delivery PID through its read-only status.

### Convert the parent/child Worker once

For the one-time conversion, `azami worker install` leaves a running
service active. Run `azami worker restart` to drain active input and
accepted Receipts before stopping. Verify the same Node
and a single service PID. The existing registration, hook path and
spool are reused. New hooks can be interrupted in this planned stop/start.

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
A manually running Worker is not stopped or duplicated.

To label the current registration, see [Set a Worker display name](configuration.md#set-a-worker-display-name).

The Receipt hook retries a connection to the registered endpoint during
restart within its existing 900 ms budget. It acknowledges Receipt
intake after local storage and makes one submission per connected hook.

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
`azami worker uninstall` before replacing it, then use the new binary for
`azami worker install` with the recorded socket. If the executable was already
replaced, status reports a definition conflict with the same guidance as
macOS. Keep the previous binary available to remove that registration.
Do not edit the unit or manifest to bypass ownership checks. Retired files,
enrollment, receipts and journal remain available.

## Return to a foreground Worker

Run the following block **before uninstalling**, in the logged-in session
where `azami worker status` works. It requires Python 3 and uses the saved
executable, socket, environment, working directory and optional configuration
file, so there are no example paths to replace. It stops on any CLI failure
or uncertain stop state and starts no second Worker in that case.

```sh
python3 <<'PYTHON'
import json
import os
import shutil
import subprocess

cli = shutil.which("azami")
if cli is None:
    raise SystemExit("azami is not on PATH")

def status():
    return json.loads(subprocess.check_output(
        [cli, "--json", "worker", "status"], text=True))["result"]

saved = status()
plan = saved.get("plan")
if not saved["installed"] or plan is None:
    raise SystemExit("No installed Worker plan; leave the current state unchanged")
subprocess.run([cli, "worker", "uninstall"], check=True)
stopped = status()
if stopped["installed"] or stopped["loaded"] or stopped["pid"] is not None:
    raise SystemExit("Worker stop/removal is not confirmed; do not start another Worker")
args = [plan["executable"], "worker", "start"]
if plan["config"] is not None:
    args.extend(["--config", plan["config"]])
environment = dict(plan["environment"])
environment["AZAMI_WORKER_PROVIDER_SOCKET"] = plan["provider_socket"]
os.chdir(plan["working_directory"])
os.execve(plan["executable"], args, environment)
PYTHON
```

Keep that terminal open; Ctrl+C stops the foreground Worker. No re-enrollment
is necessary. Uninstall prints the retained unit, enable-link and ownership
record paths. Those files are never inspected and then deleted. Enrollment,
receipts, configuration, build evidence and journal remain available.

<a id="disposable-linux-acceptance-procedure-not-executed-on-macos"></a>

## Live Linux verification

Mock tests passed. Maintainers can follow the
[disposable Linux VM procedure](reviews/worker-autostart-linux.md#maintainer-verification-in-a-disposable-linux-vm)
to test service startup, restart, and recovery. Live systemd user-session
verification is still pending.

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
