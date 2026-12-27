# macOS Worker autostart verification

Scope: macOS Worker login service from the
[service autostart proposal](../../openspec/changes/autostart-services/proposal.md).
Base revision: `3698932`.
This record distinguishes a disposable service-manager fixture from a real
Worker connected to a server. No daily Worker, server, Herdr, user
configuration, or existing LaunchAgent file was changed. No reboot or push was performed. The work was committed as `fb0ed59`,
then the explicitly authorized `1004a86` was merged as `be6374f`. No later
integration commit was included.

## Completed checks

- Focused macOS service tests: private paths and escaped plist; ownership
  and edited/symlink rejection; partial manifest/file/manager states;
  unchanged loaded/stopped installation; manager failure retention;
  manual receipt-lock conflict without stop; graceful TERM and timeout
  without bootout/force/replacement; PID/start-time build correlation;
  absent/non-Herdr socket rejection and late/same-path Herdr response.
- Existing Worker test
  `subscription_retry_caps_its_delay_and_resets_after_recovery`: exit 0.
  The production observation retry path recovered a late fake provider and
  recovered again after disconnection, with bounded/reset backoff.
- Explicit ignored test
  `disposable_launchd_lifecycle_and_binary_replacement`: exit 0. A fixture
  process used a disposable HOME and `org.azami.test.worker-autostart.<pid>`.
  Verified bootstrap, unchanged repeat (same PID), selected binary update
  while the old build remained running, graceful restart via kickstart,
  new PID/build, bootout, file removal and retained logs. The exact label
  was absent from `launchctl list` at completion. A cleanup guard also
  targets only this test label on failure. The fixture writes the agreed
  startup identity schema; it is not a live Worker enrollment test.
- Targeted Clippy for azami, azami-cli and azami-worker: exit 0.
- `mise exec -- .config/openspec-ci validate --all --strict`: exit 0,
  38 items passed. Existing informational archive notices were unchanged.
- `mise run check`: exit 0 before merging `1004a86`; nextest reported
  591 passed and 32 skipped. The first pass also exited 0 (590 passed).
  The added case rejects a symlinked log before stopping a running job.
  After integration, the full suite was not rerun: the coordinator reported
  a repository-mutating test bug under repair and prohibited all pushes,
  including dry runs. Only the bounded checks below were executed.
- `git diff --check`: exit 0.

Initial compile attempts exposed API/formatting mistakes, which were fixed.
Two first-pass synchronous fixture tests required a Tokio runtime for the
receipt helper; both passed after using the runtime. A restart refactor's
name mismatch was fixed before the passing lifecycle rerun. These failed
attempts did not register a production service.

## Pending and unexecuted

- Daily-user logout/login, reboot, Keychain/session behavior and end-to-end
  Formation work were not executed. Follow the
  [manual acceptance](../worker-service.md#manual-loginreboot-acceptance).
- Linux Worker and both server stages were not implemented or tested.
- The default workspace suite skips OS-mutating, PostgreSQL and manual
  trial checks according to the repository policy. The disposable launchd
  test was run explicitly; no PostgreSQL run is claimed here.

## Review boundaries

The selected build is obtained with a bounded `--version` invocation at the
saved entry. Running build is derived from the private log only when the
current launchd PID and OS process start time match. Missing evidence remains
unknown. Status deliberately does not infer server connection from a PID or
Herdr availability.

No new dependency version was introduced: serde/serde_json, sha2, tempfile,
nix and the macOS system-only sysinfo feature already exist in the workspace.
The executable owns the macOS orchestration; Worker receipt-lock inspection
is the only new Worker library surface. No protocol or ledger format changed.


## Build-identity integration after the authorized merge

The explicitly run ignored test
`integrated_worker_build_identity_after_replacement` passed (exit 0).
It launched an actual 0.0.3-dev Worker under a disposable HOME, with a
synthetic protected enrollment and a reserved local test endpoint. No daily
server or provider was contacted. Herdr was absent and the process stayed
running. The test used the selected entry and private startup log, not a
fixture-generated identity record.

| Observation | Selected build | Running build | PID |
| --- | --- | --- | --- |
| Initial launch | `be6374f`, clean | `be6374f`, clean | 64134 |
| Atomic executable replacement | `be6374f`, dirty | `be6374f`, clean | 64134 |
| Graceful restart | `be6374f`, dirty | `be6374f`, dirty | 64871 |

Both builds report `0.0.3-dev`; the input-state difference deliberately
makes them distinguishable without changing the version source. The test
also verified that its synthetic credential did not appear in plist,
manifest or stderr, and that enrollment and logs remained after removal.
The exact test label was absent from `launchctl list` and `print` afterward.
The temporary HOME was then deleted. No Mac reboot was performed.

This test exposed nested launchctl coalition `state` values overwriting the
job's process state. Parsing now accepts fields only from the top-level job;
a regression fixture covers the nested PID/state. The actual Worker rerun
reported `running` before and after replacement/restart.

Post-merge verification passed: azami binary unit suite (21 passed, two
OS tests skipped by default), azami-cli library suite (44 passed), targeted
Clippy (exit 0), OpenSpec strict validation (41 passed, exit 0) and
`git diff --check` (exit 0). The integrated Worker OS test was explicitly
run and passed as recorded above. It does
not run the affected release guard/build-identity repository-fixture suites
or any pre-push hook. Full workspace rerun remains a release/integration
check after the coordinator's test-isolation repair is available.


## Review revision after d383211

The authorized `d383211` was merged as `addf158`. Merge conflicts retained
both service and pairing additions; the renamed Worker language parameter
was reconciled before testing. No push, dry run, daily-process change or Mac
reboot was performed.

- Plist creation uses no-clobber persistence. Tests place a new file during
  an actual Herdr probe and confirm it is unchanged and unregistered.
- Removal moves the actual file to a private recovery directory before
  validating bytes. Tests edit the plist during manager stop, then create a
  second file at the original path during restoration. Both independent
  contents survive and the retained path is returned by a localized typed
  failure. Ownership is retained on partial failure.
- Each stream has a 1 MiB current and a 1 MiB previous file. Tests verify
  the cap and that rotation through already-open descriptors cannot replace
  an independent file placed at the log path.
- A bounded-queue test holds the disk consumer blocked while the pipe drain
  consumes the producer's output; excess diagnostic chunks are omitted.
  This is a synchronization correctness test, not a latency benchmark.
- `integrated_worker_identity_survives_log_retention`: exit 0 with an actual
  disposable Worker. Its startup line was removed from both retained logs;
  status still returned the PID-matched version from `running-build.json`.
  Restart and uninstall succeeded. The exact test label was absent from
  launchctl list afterward. A final prefix-filtered listing also confirmed
  no labels from either Worker fixture remained, including failed attempts.
- Targeted Clippy: exit 0. OpenSpec strict: exit 0, 42 passed.
- `mise run check`: exit 0, 640 passed and 35 skipped. This supersedes the
  earlier deferred full rerun: d383211 includes the fixture-isolation repair.
- `git diff --check`: exit 0. OS-mutating tests remain ignored in the default
  suite; the actual Worker retention test was run explicitly as above.

The first isolated restart attempt failed because launchd can publish the
new PID after exec reaches logging initialization. Startup now verifies the
owned loaded definition, permits a not-yet-published PID and rejects a
published different PID. The subsequent live test passed. Initial compilation
also caught the merged language rename and the macOS pipe API difference;
those were fixed before the passing checks. The version record is saved
outside the lossy log queue, with no-clobber replacement protection.

Unexecuted: reboot/login with the existing user configuration and end-to-end
Formation acceptance,
Linux/service-server stages, and PostgreSQL-specific ignored tests. The
foreground-return procedure is in
[Worker service](../worker-service.md#return-to-a-foreground-worker).

## e6d8092 integration and review hold

Merged the requested `e6d8092` as `f1462ca`, retaining both the service and
CLI diagnostic changes. The merge was limited to those changes while review of `77a5ec6` was pending.

The three ignored Worker service tests were missing from xtask's
`NON_POSTGRES_IGNORED`; they are now registered using their actual
`azami::bin/azami` nextest identities. Compared the full ignored inventory
with the CI PostgreSQL selection after subtracting explicit exceptions:
36 ignored cases, 11 exceptions, 25 expected/selected PostgreSQL cases,
zero missing or unexpected cases. PostgreSQL tests themselves were not run.

The existing WorkerNotices suite passed all eight tests, including the
non-terminal/JSON gate. Managed stdout and stderr are pipes, so the notice
constructor disables terminal output. Added assertions check every managed
log/retained log for English and Japanese notices at actual startup and
completed uninstall.

The explicit actual-Worker test passed the startup no-notices assertion but
then failed at restart with `StartFailed` (exit 101). Its retained fixture
diagnostic contained no new startup record. The final uninstall assertion
was not reached. Cleanup removed the test label; a prefix-filtered launchctl
listing confirmed no Worker fixture labels remained. This failure is
reported and held for the requested review, not silently retried or fixed.

`mise run check` passed (exit 0; 674 passed, 36 skipped), including strict
OpenSpec validation (42 items). The OS-mutating case above is skipped by the
default suite, so this result does not supersede its explicit failure.
`git diff --check` passed. No push/dry-run, daily process/configuration
change or reboot was performed.

## Retained definitions, startup errors and bounded exit drain

The second review revision permanently retains moved plist/ownership files
and reports their paths. No post-inspection deletion or restoration remains.
Generated running-build snapshots are replaced atomically; they are not user
service definitions and do not accumulate recovery copies. Tests preserve
edits made during stop and through an open descriptor after retirement.

launchd stderr now targets startup.log (64 KiB truncation threshold at
startup). Status prints its viewing command. Subprocess tests verify early
initialization failure evidence and final stdout/stderr lines. Exit closes
managed pipes and waits at most 500 ms total for disk completion. Saturated
queues still do not block delivery. Socket-preserving foreground/install
instructions now start with recording the exact socket before Ctrl+C.

The production observation retry loop was exercised with its injected sleep
clock advanced beyond 600 seconds before making Herdr available. The same
Worker/report stream produced the late snapshot without reconstruction.
This is a clock-driven loop test, not ten minutes of wall-clock OS uptime.

The actual Worker retention test initially passed twice with startup logging.
A new three-successive-restart case then reproduced StartFailed after 10.157
seconds, with an empty startup log. launchctl kickstart was still waiting
for launchd's documented default ten-second spawn throttle when the CLI's
10-second manager timeout killed that request. This provides evidence for
the integration failure beyond the earlier PID-publication hypothesis.
Startup requests now have a bounded 20-second allowance; inspection retains
its 10-second limit. The same rapid-restart/retention test passed afterward
(exit 0), including non-terminal notice suppression and cleanup. Only the
disposable HOME and unique test label were used; a filtered launchctl list
confirmed no test Worker labels remained.

Focused service tests: 19 passed. Ten-minute retry test: passed. Full
`mise run check`: exit 0, 679 passed, 36 skipped; strict OpenSpec: 42 passed.
No new ignored tests were added. Daily-user reboot/login, real-provider
Formation acceptance, Linux runtime and PostgreSQL ignored tests remain
unexecuted. No push (including dry-run) or daily configuration/process
changes were performed.

Finally merged the requested Linux-only PTY test fix `848c8bf` (merge
`9d55869`). The integrated `mise run check` passed again: exit 0, 679 passed,
36 skipped, strict OpenSpec 42 passed. `git diff --check` passed. No additional
ignored tests were introduced; the three service OS tests remain registered
in NON_POSTGRES_IGNORED. This final paragraph records that completed check;
it changes no executable or test inputs.

## Reported reboot and login

An operator reported a reboot and login on macOS 27.2 on 2026-12-14.
Herdr 0.9.5 reopened eight Codex windows and one Claude Code window.
The Worker started automatically, seats recovered, and Tasks and Results
completed a round trip. The status issue observed at login has a fixture
test. Status after a real reboot with that fix remains unverified.
