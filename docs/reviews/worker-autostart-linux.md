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
[Linux acceptance list](../worker-service-linux.md#disposable-linux-acceptance-procedure-not-executed-on-macos)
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
