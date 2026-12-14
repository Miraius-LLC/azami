# macOS Worker autostart verification

Scope: `autostart-services`, stage 1 only. Worktree base was `3698932`.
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
  [manual acceptance draft](../worker-service.md#manual-loginreboot-acceptance-draft).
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
