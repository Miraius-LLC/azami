# Start a Worker with the Linux user manager

For first-time setup with an existing HTTPS Server, [start Herdr](getting-started.md#before-you-start)
and follow [approval-code registration](getting-started.md#register-with-a-live-approval-code).
Select the Worker service in `azami setup`. If the Worker is already running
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
stopped and leaves a running child of the same build in place. Use restart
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
and the candidate's Ledger reuse decision.

`--executable /absolute/path/azami` at install supports a stable Homebrew
entry or a development build. `--working-directory` and the existing
`azami worker --config /absolute/worker.toml install` placement are supported.
Selected version comes from the file's `--version`; running version comes
from the host startup record validated against the actual PID and process
start time. Status also reports the delivery child when the managed control
connection is available. The same host supervises the delivery child and
keeps the receipt socket open during a supported application replacement.
A legacy single-process Worker needs an explicit `azami worker restart`
once to enter this mode. See the [managed replacement contract](worker-service.md#replace-a-daily-development-build)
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

## Disposable Linux acceptance procedure (not executed on macOS)

**This procedure has not been executed on the macOS development host.** Use
an expendable Linux VM with systemd, its user D-Bus support, Python 3, jq,
OpenSSL, and working `azami` and `herdr` binaries already on PATH. Do not use
a daily account. The service name remains `azami-worker.service`, but all
service commands below target a newly created UID's bus. They cannot address
the daily account's unit. No step enables or disables linger.

### Create the test account and its user bus

In an administrator terminal (A), run this block once. It refuses existing
account/tool paths. Keep terminal A open with these variables for cleanup.

```sh
set -eu
sandbox_user=azami-worker-acceptance
sandbox_tools=/opt/azami-worker-acceptance
if getent passwd "$sandbox_user" >/dev/null || test -e "$sandbox_tools"; then
  echo 'Test account or tools already exist; inspect them before proceeding.' >&2
  exit 1
fi
sandbox_azami=$(command -v azami)
sandbox_herdr=$(command -v herdr)
sudo useradd --create-home --shell /bin/bash "$sandbox_user"
sandbox_uid=$(id -u "$sandbox_user")
sudo install -d -m 0755 "$sandbox_tools"
sudo install -m 0755 "$sandbox_azami" "$sandbox_tools/azami"
sudo install -m 0755 "$sandbox_herdr" "$sandbox_tools/herdr"
test ! -e "/var/lib/systemd/linger/$sandbox_user"
sudo systemctl start "user@$sandbox_uid.service"
test -S "/run/user/$sandbox_uid/bus"
```

Expected: the final two commands exit 0. Starting this one user manager does
not set linger. If its bus is missing, stop here and install the distribution's
user-session D-Bus support in the VM; do not substitute another user's bus.

Open a second terminal (B) and enter the test account:

```sh
sandbox_user=azami-worker-acceptance
sandbox_uid=$(id -u "$sandbox_user")
sudo -iu "$sandbox_user" env \
  XDG_RUNTIME_DIR="/run/user/$sandbox_uid" \
  DBUS_SESSION_BUS_ADDRESS="unix:path=/run/user/$sandbox_uid/bus" \
  PATH=/opt/azami-worker-acceptance:/usr/local/bin:/usr/bin:/bin \
  bash --noprofile --norc
```

Inside B, run:

```sh
set -eu
test "$(id -un)" = azami-worker-acceptance
test "$XDG_RUNTIME_DIR" = "/run/user/$(id -u)"
systemctl --user is-active default.target
umask 077
mkdir "$HOME/acceptance"
cd "$HOME/acceptance"
```

Expected: `active`, then a new private test directory. Open terminal C using
the same `sudo -iu ... env ... bash` block. Verify `id -un` there, run `herdr`,
and keep that test-only Herdr session open:

```sh
set -eu
test "$(id -un)" = azami-worker-acceptance
herdr
```

No agent authentication or hooks
are needed for these service-lifecycle checks; actual Delivery is separate.

### Enroll only against a fresh local test server

In B, create and run a test server. Ports 27420/27421 must be unused; a bind
failure is a reason to stop, not to stop an existing listener.

```sh
openssl rand -hex 32 > operator-token
token_digest=$(python3 -c 'import hashlib, pathlib; print(hashlib.sha256(pathlib.Path("operator-token").read_bytes().splitlines()[0]).hexdigest())')
cat > server.toml <<TOML
listen = "127.0.0.1:27420"
health_port = 27421
database_url = "sqlite://$HOME/acceptance/ledger.db?mode=rwc"
client_token_sha256 = "$token_digest"
TOML
azami server start --config "$HOME/acceptance/server.toml" >server.log 2>&1 &
server_pid=$!
sleep 2
azami server check-ready --config "$HOME/acceptance/server.toml"
azami worker pairing http://127.0.0.1:27420 < operator-token
azami worker join http://127.0.0.1:27420
```

Expected: readiness exits 0; pairing displays a Node ID and one-time input.
Paste only that input into join's hidden terminal prompt. Join exits 0. Do
not put it in a command argument, shell history or log. These credentials and
the Ledger belong only to the disposable account/server.

### Install, inspect and deliberately stop the Worker

In B, create a replaceable test entry point. It normally executes the real
binary. The two other modes are fault fixtures, not real Workers.

```sh
cat > worker-entry <<'SH'
#!/bin/sh
if [ "${1-}" = --version ]; then
  exec /opt/azami-worker-acceptance/azami "$@"
fi
case "$(cat "$HOME/acceptance/mode")" in
  fail) echo 'ACCEPTANCE: deliberate startup failure' >&2; exit 23 ;;
  hang) exec /usr/bin/python3 "$HOME/acceptance/ignore-term.py" ;;
  run) exec /opt/azami-worker-acceptance/azami "$@" ;;
  *) exit 24 ;;
esac
SH
cat > ignore-term.py <<'PYTHON'
import os
import signal
from pathlib import Path
signal.signal(signal.SIGTERM, signal.SIG_IGN)
(Path.home() / "acceptance/hang.ready").write_text(str(os.getpid()))
print("ACCEPTANCE: ignoring SIGTERM", flush=True)
while True:
    signal.pause()
PYTHON
chmod 0700 worker-entry
printf 'run\n' > mode
herdr_socket=$(herdr status server --json | jq -er 'select(.running) | .socket')
test -S "$herdr_socket"
AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker install \
  --executable "$HOME/acceptance/worker-entry"
azami --json worker status | tee installed.json
sandbox_first_pid=$(jq -er '.result.pid' installed.json)
AZAMI_WORKER_PROVIDER_SOCKET="$herdr_socket" azami worker install \
  --executable "$HOME/acceptance/worker-entry"
azami --json worker status | jq -e --argjson pid "$sandbox_first_pid" '.result.pid == $pid'
```

Expected: `result.installed` and `result.loaded` are true, `result.pid` is
non-null, and the saved provider socket matches C's session. Repeating the
same install command must retain the PID. The actual Worker records its
running build; server connectivity remains a separate observation.

```sh
systemctl --user stop azami-worker.service
azami --json worker status
azami worker restart
azami --json worker status
```

Expected after stop: registration remains installed, PID is null and state
is stopped. After restart: a new non-null PID. Neither command changes linger.

### Deliberately fail at startup, then exceed the stop window

```sh
printf 'fail\n' > mode
if azami worker restart; then
  echo 'Start returned before the fixture exited; inspect its final state below.'
fi
sleep 1
azami --json worker status | tee failed.json
jq -e '.result | .installed == true and .pid == null and .state == "failed"' failed.json
journalctl --user --unit=azami-worker.service -n 30 --no-pager
```

Expected: restart may report `service_start_failed`, or return before the
short-lived PID exits. The final jq assertion must print true: installation
remains but no PID is live and the state is failed. Journal includes `ACCEPTANCE: deliberate startup failure`
and exit status 23. If a different error appears, record it instead of marking
this check passed. No definition/manifest edits are needed for fault injection.

```sh
rm -f hang.ready
printf 'hang\n' > mode
azami worker restart
sandbox_hung_pid=$(systemctl --user show azami-worker.service --property=MainPID --value)
test "$sandbox_hung_pid" -gt 0
for attempt in $(seq 1 50); do
  test -s hang.ready && break
  sleep 0.1
done
test "$(cat hang.ready)" = "$sandbox_hung_pid"
if azami worker uninstall; then
  echo 'Unexpected uninstall success for the TERM-ignoring fixture' >&2
  exit 1
fi
systemctl --user show azami-worker.service --property=MainPID --property=ActiveState
kill -0 "$sandbox_hung_pid"
test -f "$HOME/.config/systemd/user/azami-worker.service"
test -f "$HOME/.local/state/azami/worker/ownership.json"
```

Expected: `service_stop_timeout`, the same fixture PID still exists, and both
files remain. Allow for the documented manager-call time in addition to the
30-second polling window; this is not a wall-clock performance test. The hang
fixture cannot publish Worker build evidence, so running build is unknown.
Do not count a different error as a successful timeout test.

### Clean up only the disposable account

In B, deliberately kill the TERM-ignoring **fixture** on the test user's bus,
then use Azami's normal uninstall. This explicit test cleanup is not CLI
force-kill behavior and must never be run in a daily account.

```sh
test "$(id -un)" = azami-worker-acceptance
test "$XDG_RUNTIME_DIR" = "/run/user/$(id -u)"
systemctl --user kill --signal=SIGKILL azami-worker.service
systemctl --user stop azami-worker.service
printf 'run\n' > mode
azami worker uninstall
azami --json worker status | jq -e \
  '.result | .installed == false and .loaded == false and .pid == null'
test ! -e "$HOME/.config/systemd/user/azami-worker.service"
test ! -L "$HOME/.config/systemd/user/default.target.wants/azami-worker.service"
systemctl --user list-units --all azami-worker.service
find "$HOME/.local/state/azami/worker/recovery" -mindepth 1 -maxdepth 2 -print
kill -TERM "$server_pid"
wait "$server_pid"
exit
```

Expected: the jq assertion prints true, both absence checks exit 0, no Worker
unit remains loaded, and retained files are listed under recovery. Stop Herdr
with Ctrl+C in C and exit that test shell. Keep any needed test logs before
removing the disposable account. If earlier steps failed, use A to stop the
entire test user manager; do not attempt daily-user commands as a workaround.

Back in A, verify the username still has the created UID and remove only it:

```sh
test "$sandbox_user" = azami-worker-acceptance
test "$sandbox_tools" = /opt/azami-worker-acceptance
test "$(id -u "$sandbox_user")" = "$sandbox_uid"
test ! -e "/var/lib/systemd/linger/$sandbox_user"
sudo systemctl stop "user@$sandbox_uid.service" "user-runtime-dir@$sandbox_uid.service"
sudo userdel --remove "$sandbox_user"
sudo rm -r -- "$sandbox_tools"
if getent passwd "$sandbox_user" >/dev/null; then
  echo 'Test account still exists' >&2
  exit 1
fi
test ! -e "/var/lib/systemd/linger/$sandbox_user"
```

Expected: account and tool directory removed, no test linger file created.
The daily user's bus, service files and linger have not been addressed.
Actual logout/login, late Herdr reconnection with real Formation Delivery,
binary replacement and journal-retention behavior remain additional
acceptance checks. This procedure itself is **unexecuted on macOS**; record
Linux results before claiming real-platform acceptance complete.

The offline unit syntax test runs automatically with the Linux CI test suite:

```sh
cargo test -p azami --bin azami worker_service::systemd::tests::generated_units_pass_systemd_analyze_verify -- --exact --nocapture
```

It creates only temporary units and invokes `systemd-analyze verify`; it does
not register or start them. Without systemd-analyze it prints an explicit
`SKIP` line, also visible in the CI nextest profile's final success output.
On macOS the test is not compiled. Syntax verification does not replace the
real-session procedure above.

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
from the registered Worker before accepting a daily service installation.
