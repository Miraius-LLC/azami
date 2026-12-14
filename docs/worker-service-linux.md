# Start a Worker with the Linux user manager

The unreleased Linux commands use one systemd user service,
`azami-worker.service`. They share the macOS service's enrollment, provider
selection, ownership, graceful-stop and running-build contracts. Linux
runtime acceptance is still pending; this implementation was verified with
mock managers on macOS. Server service commands are not part of this stage.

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
then the documented default. Repeating an identical loaded installation
reports its state without restarting, including when it is stopped or Herdr
is unavailable. Use restart deliberately to start it again.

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

```sh
azami worker status
# Replace the executable at the same entry with a compatible build.
azami worker restart
azami worker status
```

`--executable /absolute/path/azami` at install supports a stable Homebrew
entry or a development build. `--working-directory` and the existing
`azami worker --config /absolute/worker.toml install` placement are supported.
Selected version comes from the file's `--version`; running version comes
from a separate startup record validated against the actual PID and process
start time. A binary replacement does not change the running version until
restart. Unknown evidence remains unknown. Process state and Herdr
availability do not prove server connectivity; that field remains unknown.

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

## Remaining Linux acceptance

Use a disposable Linux account/session, never an existing daily Worker:

1. Confirm user bus availability, install, repeat install, logout/login and
   journal capture of a deliberately invalid executable or configuration.
2. Leave Herdr absent, then start it at the saved socket and verify real
   Formation delivery. Restart Herdr and verify reconnection.
3. Replace the executable, compare selected/running versions, restart and
   confirm the new PID/version. Confirm journal retention does not erase identity.
4. Exercise stop timeout without SIGKILL, edited unit/drop-in/enable-link
   conflicts, partial registration, uninstall and retained recovery paths.
5. Observe preexisting linger both enabled and disabled without modifying it
   from Azami. Confirm cleanup using `systemctl --user` and filesystem checks.

Linux compilation, a real systemd session, logout/login and real Formation
acceptance were not executed on the macOS development host. See the
[verification record](reviews/worker-autostart-linux.md).

The offline unit syntax test runs automatically with the Linux CI test suite:

```sh
cargo test -p azami --bin azami worker_service::systemd::tests::generated_units_pass_systemd_analyze_verify -- --exact --nocapture
```

It creates only temporary units and invokes `systemd-analyze verify`; it does
not register or start them. Without systemd-analyze it prints an explicit
`SKIP` line, also visible in the CI nextest profile's final success output.
On macOS the test is not compiled. Syntax verification does not replace the
real-session acceptance list above.
