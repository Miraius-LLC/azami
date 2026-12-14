# macOS Worker autostart verification

Scope: `autostart-services`, stage 1 only. Worktree base was `3698932`.
This record distinguishes a disposable service-manager fixture from a real
Worker connected to a server. No daily Worker, server, Herdr, user
configuration, or existing LaunchAgent file was changed. No reboot,
commit, or push was performed.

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
- `mise run check`: exit 0 on the final code candidate; nextest reported
  591 passed and 32 skipped. The first pass also exited 0 (590 passed).
  The added case rejects a symlinked log before stopping a running job.
- `git diff --check`: exit 0.

Initial compile attempts exposed API/formatting mistakes, which were fixed.
Two first-pass synchronous fixture tests required a Tokio runtime for the
receipt helper; both passed after using the runtime. A restart refactor's
name mismatch was fixed before the passing lifecycle rerun. These failed
attempts did not register a production service.

## Pending and unexecuted

- `identify-prerelease-builds` is not in this worktree's base. The status
  reader uses its agreed JSON schema, but an actual integrated Worker
  startup must confirm the version after replacement/restart. Until then
  a binary without startup identity reports running build as unknown.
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
