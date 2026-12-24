# Linux Worker service verification

This stage implements the systemd user-service adapter from
`autostart-services` on the existing macOS service base. It does not implement
server services or change account linger. The coordinator explicitly limited
this Mac-hosted assignment to mocked systemd verification.

## Shared and platform-specific behavior

| Contract | macOS | Linux |
| --- | --- | --- |
| Commands | install, status, restart, uninstall | Same four commands |
| Enrollment/provider/receipt checks | Shared plan and verified saved endpoint | Same shared code |
| Ownership and removal | Verified plist; retain moved files | Verified unit, no drop-ins/stale fragment; retain unit, enable link and manifest |
| Running versus selected build | Shared PID/start-time startup snapshot | Same snapshot, independent of journal |
| Manager and startup | LaunchAgent at GUI login | User service via default.target; observe existing linger, only show opt-in command |
| Stop | Existing TERM/wait/bootout flow | stop --no-block, inactive/no PID, SendSIGKILL=no; reset-failed only on explicit restart |
| Diagnostics | Existing bounded pipes/files, startup.log and exit drain | Journal from process creation; no Mac log machinery |
| Crash policy | No automatic respawn | Restart=no |

The Mac renderer, launchctl operations, logging implementation and startup
validation keep their existing behavior. Snapshot writing was extracted
without changing its contents or checks. Linux startup validates the same
owned files without depending on a second user-bus connection; status still
requires independently observed manager PID evidence before trusting a build.

## Executed checks

- Focused Worker-service tests: 27 passed, including the existing macOS
  ownership, no-clobber, recovery, log, provider and identity tests.
- Linux mocks cover unit escaping and shell-free command prefixes, journal
  configuration, loaded path/drop-in/stale-cache rejection, unavailable
  manager, failed start, repeated install, ordered graceful restart,
  retained uninstall, manifest-only recovery, foreign enable links,
  stop timeout with advanced Tokio time, and separate startup identity.
- CLI service-action parser test passed on macOS.
- The first full check failed on a misplaced mock linger implementation and
  a collapsible-if lint. Both were corrected; no actual systemd command was
  executed by those tests.
- A subsequent full check passed: 686 tests, 36 skipped, strict OpenSpec 42
  items. A final full check after the additional identity test is recorded below.

## Unexecuted acceptance

No Linux target/toolchain is installed on this Mac. Linux compilation,
actual systemd user-bus behavior, journal persistence/retention, logout/login,
preexisting linger variations, real-provider Formation delivery and actual
binary replacement/restart remain unexecuted. The executable guide's
[Linux acceptance procedure](#maintainer-verification-in-a-disposable-linux-vm)
and task 2.2 preserve those checks explicitly.

No new ignored test was added. Existing ignored LaunchAgent and PostgreSQL
checks were not executed. No live server, Worker, Herdr, user configuration,
launchd registration, systemd registration, push or push dry-run was touched.
All test filesystem mutations used disposable directories.

Final `mise run check`: exit 0, 687 passed, 36 skipped; strict OpenSpec
validation: 42 passed. `git diff --check` passed. Apply state is 11/14
complete: the remaining tasks are real Linux Worker acceptance and the two
server stages. This paragraph records the completed check without changing
executable or test inputs.

## Command and Task cutover integration

Merged develop `9f2de4b`, preserving Linux service command availability while
adopting the required WorkerCommand::Start action and Task vocabulary.
The shared argv builder now emits `worker start` for both plist and unit;
Linux foreground-return instructions use that same command. Existing service
files are not rewritten or adopted during this cutover.

Added a Linux mock regression with a genuine old-shaped unit and matching
old ownership digest. Status refuses it without mutating either file or
issuing manager actions. English and Japanese diagnostics match macOS:
use the previous binary for `azami worker uninstall`, then the current
binary for `azami worker install`. The unit test also checks that `--config`
follows the explicit `worker start` invocation.

Integrated `mise run check`: exit 0, 733 passed, 36 skipped; strict OpenSpec
validation: 42 passed. Conflict-marker and diff whitespace checks passed.
Actual Linux compilation/systemd, daily-user login/reboot, live Formation,
ignored LaunchAgent and PostgreSQL checks remain unexecuted. No live service,
user setting, push or push dry-run was changed or invoked.

## Working-directory syntax and verification revision

Separated ExecStart argument quoting from WorkingDirectory path encoding.
WorkingDirectory is now an unquoted absolute path with escaped percent
specifiers; literal dollar signs, quotes and backslashes are preserved. A
trailing space or backslash gets a /. suffix naming the same directory, to
avoid line trimming/continuation. This follows systemd's
[config_parse_working_directory](https://github.com/systemd/systemd/blob/main/src/core/load-fragment.c),
which expands unit path specifiers without removing quotation marks.

Added the Linux-only ordinary test
`worker_service::systemd::tests::generated_units_pass_systemd_analyze_verify`.
It verifies disposable units with spaces, percent, dollar, quote and backslash
paths (also trailing spaces/backslashes), with generators disabled and no
registration or service start. A missing systemd-analyze prints an explicit
SKIP message, visible in the CI profile's final success output. No ignore
annotation or NON_POSTGRES_IGNORED exception is needed. This Linux-only test
was not executed on the macOS host; its CI outcome remains unverified.

Kept the existing stop implementation and corrected its advertised timing:
the 30-second polling window is checked between observations, after the stop
request returns; each manager call separately permits 35 seconds. There is
no whole-operation 30-second deadline. The unit's TimeoutStopSec is distinct.
No new supervisor/deadline abstraction or macOS behavior change was added.

Replaced the foreground-return placeholder with a runnable Python block that
captures the installed plan, uninstalls, confirms stopped/absent status, and
executes the saved binary with the saved socket/config/environment. Its syntax
was parsed successfully; the block itself was not executed against a service.

Focused systemd tests: 10 passed on macOS. Full workspace check results are
recorded below. Linux compilation/runtime, offline Linux verifier, actual
login/reboot/Formation, and ignored OS/PostgreSQL tests remain unexecuted.
No live service, configuration, push or push dry-run was touched.

Final `mise run check`: exit 0, 734 passed, 36 skipped; strict OpenSpec:
42 passed. `git diff --check` passed. The Linux-only verifier is excluded by
platform configuration on this host, not included in the 734 executed tests.

## Disposable-account procedure and release-candidate integration

Merged `8557cd0` from the release-candidate implementation, including its
server-image changes. Resolved only the TODO progress wording to retain the
Linux implementation/real-acceptance distinction.

Replaced the remaining acceptance list with commands and expected results
for a new, guarded disposable Linux account: explicitly start that UID's user
manager/bus without linger, launch a test-only Herdr and local server, enroll,
install/status/repeat/stop/restart, inject startup failure and TERM refusal,
then verify retained files and remove the test account/tools. A fixture-ready
PID file prevents testing SIGTERM before the ignore handler is installed.
Startup-failure checks use the settled state, allowing a short-lived PID to
have been observed by start. Fault modes never edit the owned unit/manifest.
All lifecycle and deliberate SIGKILL cleanup commands target only that fresh
UID's user bus; the ordinary user's service and linger are never addressed.

The procedure is explicitly unexecuted on macOS. Syntax-only checks passed
for all 17 shell blocks and both Python blocks; no block was executed.
Integrated `mise run check`: exit 0, 741 passed, 36 skipped; strict OpenSpec
validation: 42 passed. `git diff --check` passed. Linux runtime/verifier,
login/reboot, actual fixture lifecycle, ignored LaunchAgent/PostgreSQL checks
remain unexecuted. No push/dry-run or live configuration/service mutation.

## Maintainer verification in a disposable Linux VM

Mock service tests passed. Live verification in a Linux systemd user session
is still pending. Use an expendable Linux VM with systemd user D-Bus support,
Python 3, jq, OpenSSL, and working `azami` and `herdr` binaries on PATH.
The commands below target a separate test account and its user bus. They
leave your normal user's service and linger setting alone.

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
ps -o stat= -p "$sandbox_hung_pid" | awk 'NF && $1 !~ /^[ZX]/ { live = 1 } END { exit !live }'
test -f "$HOME/.config/systemd/user/azami-worker.service"
test -f "$HOME/.local/state/azami/worker/ownership.json"
```

Expected: `service_stop_timeout`, the same fixture process is still live, and both
files remain. Allow for the documented manager-call time in addition to the
30-second polling window; this is not a wall-clock performance test. The hang
fixture cannot publish Worker build evidence, so running build is unknown.
Do not count a different error as a successful timeout test.

### Clean up only the disposable account

In B, deliberately kill the TERM-ignoring **fixture** on the test user's bus,
then use Azami's normal uninstall. This explicit test cleanup is not CLI
force-kill behavior and must be run only in the disposable test account.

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
entire test user manager. Keep all recovery steps in the disposable test account.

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
The normal user's bus, service files, and linger setting are outside this test.
Actual logout/login, late Herdr reconnection with real Formation Delivery,
binary replacement and journal-retention behavior remain additional
acceptance checks. Record the Linux results before marking live acceptance complete.

The offline unit syntax test runs automatically with the Linux CI test suite:

```sh
cargo test -p azami --bin azami worker_service::systemd::tests::generated_units_pass_systemd_analyze_verify -- --exact --nocapture
```

It creates only temporary units and invokes `systemd-analyze verify`; it does
not register or start them. Without systemd-analyze it prints an explicit
`SKIP` line, also visible in the CI nextest profile's final success output.
On macOS the test is not compiled. Syntax verification does not replace the
real-session procedure above.
