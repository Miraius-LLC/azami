# Self-update research (including the Homebrew addendum)

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The need review found self-update necessary.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

Research only, 2026-12-14. No design, implementation, installation, restart,
configuration change, commit or push was performed. External requests contained
public project names/URLs only, not user names, private paths or deployment data.
Azami source: `fc1c30903de5ece8bf9a1b8c8223020c7dc49674` in this worktree.
Codex source: public `main` at `4a0dc511098c2890dc31eedc744a61a3845dc4bc`;
Homebrew source: public `main` at `386b59f4a673057c7c34b4b6fa139b48d4720ef0`.
These upstream snapshots are not claims about the installed versions or every
published release. Source was downloaded into temporary research directories and
read, never built or executed. All runtime update/failure trials are unexecuted.

## 1. Codex: observed implementation

### Discovery and ordinary CLI updates

- Release-mode TUI checks are disabled by `check_for_update_on_startup = false`
  or a source-build version. Otherwise it reads a cached version and refreshes it
  asynchronously when absent or over 20 hours old; this launch uses the previous
  cache, so the next launch may show the notification. Failures are logged, not
  startup failures. Cache includes latest version, check time and dismissed
  version. Sources: [updates.rs:27–57][c-updates],
  [updates_cache.rs:9–44][c-cache].
- Homebrew checks the cask API, avoiding a newer upstream version that Homebrew
  has not published. npm-family installs check GitHub's latest release and then
  require npm's `latest` tag to match, with nonempty tarball/integrity metadata.
  Other/standalone installs use GitHub latest. This metadata check is not itself
  verification of downloaded package bytes. Sources: [updates.rs:60–147][c-updates],
  [npm_registry.rs:25–68][c-npm].
- The prompt offers update, postpone, or dismiss this version. Accepted updates
  run after TUI exit; nonzero status is an error and success asks for a restart.
  npm runs `npm install -g @openai/codex`; Homebrew runs
  `brew upgrade --cask codex`; recognized standalone installs run the platform
  installer. Replacement/verification for package-manager installs is delegated
  to that manager; this Rust path adds no package signature verifier or automatic
  package rollback. It runs outside the project directory to avoid project-local
  manager configuration. Sources: [update_prompt.rs:53–105][c-prompt],
  [update_action.rs:29–69][c-action], [cli/main.rs:760–855][c-cli].
  The explicit `codex update` command chooses the same installation-specific
  action, refuses debug builds, and asks for manual updating if detection fails
  (`cli/main.rs:876–892`); disabling the startup check does not disable it.
- Detection uses package-manager environment markers, then standalone layout
  beneath Codex home; macOS executable prefixes `/opt/homebrew` or `/usr/local`
  are classified as Brew. Otherwise the method can be `Other`, for which there
  is no update action. A downloaded arbitrary executable is therefore different
  from an installer-managed standalone package. The prefix test is a heuristic,
  not a Homebrew ownership receipt. Sources: [install-context/lib.rs:104–143,
  291–333][c-context]. `codex doctor` describes the selected action, check setting
  and cached state; it does not execute npm PATH helpers to diagnose them
  ([doctor/updates.rs:48–71][c-doctor]).

### Standalone replacement, verification and recovery

The Unix installer resolves an exact version/target, validates archive SHA-256,
installs a versioned package, and checks completeness and the executable's
reported version before selecting it. It has an install lock and temporary
cleanup. It changes `current` and visible-command links, records selection
history, and preserves the current/previous versions during pruning. Link
replacement prefers rename; its last fallback removes then moves the link, so
not every platform path is an atomic transaction. `--release`/`CODEX_RELEASE`
can select a version; selecting an exact version clears the latest-channel
marker. Sources: [install.sh:5–35, 478–567, 858–904, 953–970,
1198–1235, 1359–1370, 1458–1509][c-installer].

The inspected shell installer verifies hashes but does not invoke GPG or
`codesign` verification. The release workflow separately signs/notarizes macOS
binaries ([rust-release.yml:730–750][c-release]). Checksums, code signing and
post-update health are different checks; no installed artifact was verified here.
Pre-selection download/hash/version failures stop installation. Retaining an
old package is not a general automatic health rollback: the CLI action only
reports failure. Windows additionally restores an older visible installation
when its junction/visible-command step fails
([install.ps1:1199–1210][c-windows]); that is a scoped recovery, not a promise
that all update failures restore the previous application state.

### Separate managed daemon updater

Current Codex also has a managed app-server updater, distinct from the TUI
prompt. Eligible latest-channel managed daemons start checking after five
minutes, then hourly. `CODEX_HOME/app-server-daemon/settings.json` has
`updater.autoUpdateEnabled` and `updateIntervalMinutes`; disabling the former
needs daemon restart to apply and does not prohibit explicit updates. Managed
`features.daemon_updates = false` prohibits both. Exact-version selections do
not follow scheduled updates. Dedicated daemon packages are separate from the
user CLI; legacy standalone-backed daemons have different migration behavior.
Updating a running daemon can interrupt active/queued work; bounded shutdown
is not an idle-only guarantee. Sources: [daemon README:48–83, 102–153][c-daemon],
[settings.rs:14–95][c-settings], [update_policy.rs:13–40][c-policy],
[update_loop.rs:343–361, 452–525][c-loop]. Consequently,
`check_for_update_on_startup = false` must not be described as a universal stop
switch for this separate updater. No general failure rollback guarantee was
established for the daemon; the inspected loop reports errors/retries and has
explicit not-ready outcomes.

## 2. Claude Code: published behavior, not inspected implementation

The [official setup documentation][claude] states:

- Native installations check at startup and periodically, install in the
  background, and use the new version on the next launch. `claude doctor`
  reports the last recorded attempt.
- `autoUpdatesChannel` selects latest or delayed stable. Stable can downgrade;
  `minimumVersion` constrains that. Specific-version installation is supported.
- `DISABLE_AUTOUPDATER=1` stops background checking; manual update/install remain.
  `DISABLE_UPDATES=1` blocks those paths too.
- Homebrew/WinGet updates are manual by default. Opting into
  `CLAUDE_CODE_PACKAGE_MANAGER_AUTO_UPDATE=1` delegates the upgrade to the manager
  and requests restart after success. Linux package-manager installs stay manual.
- Native launchers point into version directories. Custom launchers are preserved
  but can keep launching an old version. Shared-storage cleanup can invalidate
  another machine's running binary.
- The documentation describes SHA-256 manifests, GPG signatures from 2.1.89,
  macOS signing/notarization and Windows signatures. This research did not test
  installer enforcement, atomicity or automatic rollback.

These are current documentation observations, not assurances for older clients.

## 3. Azami distribution and present update behavior

| Channel | Facts and evidence | Applicability inference; not a proposed mechanism |
| --- | --- | --- |
| Homebrew tap | The published tap formula inspected today is **0.0.2**, contains platform archive URLs/SHA-256, `bin.install "azami"` and a version test; no post-install or service block (lines 4–25). Local guide documents `brew update`, then a formula-specific upgrade (`docs/getting-started.md:35–47`). | A newer develop binary is not automatically available through this formula. Replacing the keg from Azami would bypass the manager's selected version/checksum/ownership. Manager-mediated update can preserve those contracts; no such Azami automation exists in the inspected command surface. |
| Release archive | `.tar.xz`, per-archive SHA-256, combined checksums, manifest and GitHub provenance verification are documented (`docs/release.md:129–177`). Extraction/PATH placement is manual. | Distribution artifacts exist, but channel selection, safe replacement and coordinated runtime transition are not supplied merely by publishing them. |
| Develop source build | `0.0.3-dev` embeds full commit and source state (`docs/development.md:3–28`). The guide explicitly distinguishes it from published artifacts (`docs/getting-started.md:20–33,56–78`). | A package version alone cannot identify the intended build. Fetching “latest release” would not reproduce a chosen source checkout or local edits. |
| Numbered 0.0.3 RC | RCs are opt-in prereleases, `latest=false`; Homebrew remains stable-only and RC image publication is skipped (`docs/release-candidates.md:3–12`). Exact archive verification, separate directory and no overwrite of Homebrew files are explicit (`:55–75`). | Following stable/latest would miss RCs or move users between channels without their chosen RC identity. RC capability is a publication mechanism, not an implemented client updater. |

`apps/cli/src/lib.rs:78–137` defines the current command surface; it has no
self-update command. No automatic update integration was found in the inspected
CLI, service installer, hook installer or skill installer. This is a bounded
source-search observation, not a claim that every external deployment script
has been audited.

## 4. What a binary replacement does not complete

- **Worker process:** the managed service preserves the executable entry,
  including a stable Homebrew symlink. A changed file leaves the old process
  running old code. `worker status` separates selected-file version and the
  `running-build.json` startup evidence. `worker restart` verifies ownership,
  sends SIGTERM and waits; timeout starts no replacement and there is no
  force-kill. Facts: `docs/worker-service.md:46–87`;
  `apps/azami/src/worker_service.rs:650–675,717–745`. Linux has its own systemd
  implementation. Repeated identical install is not a restart.
- **Hooks:** commands contain an absolute Azami path; Codex hooks also include
  the Worker socket and Codex home. The installer recognizes a verified
  Homebrew Cellar layout and uses its stable public launcher. A direct/source
  install can retain an old absolute path after a move. Facts:
  `apps/cli/src/hook_settings.rs:21–35,79–98,481–501`. Whether a particular user
  hook already has the stable path was not inspected.
- **Skills:** bundles are compiled into the executable, but personal installed
  files are separate. `skills install/status/show/uninstall` exist. Revision
  hashes, ownership, contents and directory layout are checked; edited/foreign/
  linked files conflict, unchanged versions are no-ops, replacements use backup
  staging. Facts: `apps/cli/src/skills.rs:24–28,42–95,104–131`;
  `apps/cli/src/skills/storage.rs:335–414,464–507`. Binary replacement alone does
  not replace those files, and overwriting edits contradicts current ownership
  behavior. Refresh of an agent's already-loaded instructions was not tested.
- **Version combination:** the handshake negotiates a wire-version intersection
  and capabilities, not a package-version equality rule
  (`docs/adr/0003-protocol-transport-and-auth.md:28–41`;
  `packages/client/src/lib.rs:2157–2172`). Worker guidance literally emits
  the historical report command with an explicit Task selector (`apps/worker/src/delivery.rs:1067–1076`). A
  successful wire connection therefore does not prove that another executable
  resolved by an agent's PATH accepts the embedded command. The coordinated
  upgrade guide explicitly requires server, Workers and CLI together, with
  same-approved-commit artifacts; package version alone is insufficient
  (`docs/operations/upgrade-v0-0-3.md:3–16,36–40`). The reported incident was not
  reproduced; this is a code-supported explanation of how such skew can occur.

## 5. Homebrew addendum: update, post-install and services

### Observed external behavior and constraints

`brew update` refreshes Homebrew/formula metadata; `brew upgrade` replaces
outdated installed packages. `brew pin` prevents manager upgrades. These are
separate from application self-update ([Homebrew manual][brew-man]). Codex uses
Brew's own cask upgrade action and a path heuristic, described above. Another
Rust CLI, **uv**, permits self-update only with a standalone installer receipt
matching the current executable; absent/mismatched receipts refuse and direct
the user toward their package manager, including `brew upgrade`
([self_update.rs:90–143][uv-code], [uv installation guide][uv-doc]). It does not
need to prove “this is Homebrew” to refuse an unowned binary.

Current [Formula Cookbook][brew-cookbook] requires `post_install_steps` in all
taps; legacy arbitrary Ruby `post_install` remains temporarily loadable but
is deprecated and audit-rejected. Supported steps can run a packaged helper,
and can be rerun with `brew postinstall`; therefore “post-install cannot execute
a program” would be incorrect. Execution is nevertheless sandboxed.
At the pinned Homebrew source, `Formula#run_post_install` creates a temporary
HOME, resets PATH and clears sensitive environment
([formula.rb:1801–1832][brew-formula]); its environment redirects HOME and
XDG_CONFIG_HOME ([formula.rb:4082–4102][brew-formula]). The parent sets sandbox
write allowances for package/prefix locations and denies home reads through
install-hook rules ([formula_installer.rb:1586–1609][brew-installer],
[sandbox.rb:618–623][brew-sandbox]). This is source evidence for the inspected
Homebrew revision, not a test of the user's installed Brew or a guarantee that
all operating systems enforce identical restrictions.

`brew services` uses launchctl or systemctl. Without sudo it operates on user
login-service locations; with sudo it uses system locations. Service environment
has separate configuration ([manual services section][brew-services]). Homebrew's
default macOS label is `homebrew.mxcl.<formula>`
([service.rb:87–93][brew-service]). Azami's existing label is
`org.azami.worker`, with an ownership manifest and saved environment
(`docs/worker-service.md:26–29,59–66`). The current tap has no service block:
`brew services` is not the existing Azami service's owner. Homebrew's caveat
code advises restart of its own already-running services
([caveats.rb:300–318][brew-caveats]); Brewfile service restart policies are a
separate path, not evidence that plain upgrade restarts Azami's LaunchAgent.

### Inferences and unresolved comparisons (no selection)

- A post-install helper has a package-install context, not a demonstrated
  interactive agent/login context. Running today's `skills install` there
  could target the isolated HOME or find no agents; hooks, credentials, XDG
  selection and GUI launchd domain cannot be assumed to match a later user.
  The documented sandbox and current ownership rules do not establish permission
  to modify real personal hooks/skills or restart a foreign LaunchAgent. No
  exception allowing this Azami-specific operation was found or tested.
- First execution of the new Azami would expose the invoking user's context and
  existing status/revision evidence more directly. It would not guarantee a
  timely transition: an idle managed Worker can continue without that invocation;
  the invocation might be a hook or automation, not an interactive session.
  It also cannot establish that a remote server or every agent CLI was updated.
  These are tradeoffs, not a recommendation to implement a first-run action.
- Giving both managers service definitions could create independently managed
  Workers; changing labels alone does not transfer the existing ownership,
  credentials or saved Herdr/PATH context. Package update and service ownership
  are distinct operations in the current implementations.

## 6. Automation risks and limits of evidence

**Facts:** Worker shutdown stops intake and preserves receipt diagnostics
(`apps/worker/src/connection.rs:245–274`). Restart does not prove an in-flight
native input was absent. Recovery retains the proof/admission boundary
(`domain/formation/src/run/recovery.rs:59–122`). New recovery Events are reader-
gated (`packages/storage/src/compatibility.rs:9–12`). RC documentation makes no
in-place downgrade promise to 0.0.2 and describes backup-only rollback until
matching-reader evidence exists (`docs/release-candidates.md:106–124`).

**Inferences requiring later validation:** restarting during delivery can leave
an unknown input outcome; retrying it as if nothing happened can duplicate work.
A saved previous binary does not roll back Ledger changes or external work.
Unrequested upgrades can break pinned commands, offline/restricted deployments,
RC/develop workflows, or agent instructions loaded before the update. An update
that replaces user-edited skill content loses user work; a conflict-preserving
update can leave old guidance intentionally installed. Replacing a stable link
can make later hooks use new code while an old Worker still runs. Availability
of update metadata, write permissions, concurrent installs, failed checksums,
multiple PATH copies and partial cross-machine updates remain separate failure
cases. None was exercised against a real installation in this research.

No conclusion or implementation choice is recorded.

[c-updates]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/tui/src/updates.rs#L27
[c-cache]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/tui/src/updates_cache.rs#L9
[c-npm]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/tui/src/npm_registry.rs#L25
[c-action]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/tui/src/update_action.rs#L29
[c-prompt]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/tui/src/update_prompt.rs#L53
[c-cli]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/cli/src/main.rs#L760
[c-context]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/install-context/src/lib.rs#L104
[c-doctor]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/cli/src/doctor/updates.rs#L48
[c-installer]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/scripts/install/install.sh#L478
[c-windows]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/scripts/install/install.ps1#L1199
[c-release]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/.github/workflows/rust-release.yml#L730
[c-daemon]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/app-server-daemon/README.md#L48
[c-settings]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/app-server-daemon/src/settings.rs#L14
[c-policy]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/app-server-daemon/src/update_policy.rs#L13
[c-loop]: https://github.com/openai/codex/blob/4a0dc511098c2890dc31eedc744a61a3845dc4bc/codex-rs/app-server-daemon/src/update_loop.rs#L343
[claude]: https://code.claude.com/docs/en/setup#update-claude-code
[uv-code]: https://github.com/astral-sh/uv/blob/main/crates/uv/src/commands/self_update.rs#L90
[uv-doc]: https://docs.astral.sh/uv/getting-started/installation/#upgrading-uv
[brew-man]: https://docs.brew.sh/Manpage#update-up-options
[brew-cookbook]: https://docs.brew.sh/Formula-Cookbook#post-install
[brew-services]: https://docs.brew.sh/Manpage#services-subcommand
[brew-formula]: https://github.com/Homebrew/brew/blob/386b59f4a673057c7c34b4b6fa139b48d4720ef0/Library/Homebrew/formula.rb#L1801
[brew-installer]: https://github.com/Homebrew/brew/blob/386b59f4a673057c7c34b4b6fa139b48d4720ef0/Library/Homebrew/formula_installer.rb#L1586
[brew-sandbox]: https://github.com/Homebrew/brew/blob/386b59f4a673057c7c34b4b6fa139b48d4720ef0/Library/Homebrew/sandbox.rb#L618
[brew-service]: https://github.com/Homebrew/brew/blob/386b59f4a673057c7c34b4b6fa139b48d4720ef0/Library/Homebrew/service.rb#L87
[brew-caveats]: https://github.com/Homebrew/brew/blob/386b59f4a673057c7c34b4b6fa139b48d4720ef0/Library/Homebrew/caveats.rb#L300
