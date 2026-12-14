# Server autostart research

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The need review deferred server autostart.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

## Observed facts

- **Current Azami.** Checkout `fc1c309` exposes server `start`, `check-ready`,
  and `migrate` (apps/cli/src/lib.rs:175–189). Running `--version` and
  `server --help` on the installed 0.0.3-dev executable (`f20efbb`) confirmed
  that surface. Getting Started runs SQLite in the foreground and documents
  manual restart with the original configuration (docs/getting-started.md:83–105,
  302–307). `check-ready` checks the local server and Ledger
  (docs/operations/server.md:79–92). Server service installation is deferred
  (openspec/changes/autostart-services/tasks.md:26–32).
- **Linux.** An enabled system unit can start with `multi-user.target` before
  login. An administrator manages it, and `User=` can run Azami without root.
  An enabled user unit ordinarily follows the user manager, which starts with
  a session. Linger starts that manager at boot and keeps it after logout.
  Authorization to enable it depends on host policy. The deferred proposal
  specifies user scope with linger for boot and session scope as a fallback.
  [Boot targets](https://www.freedesktop.org/software/systemd/man/latest/systemd.special.html#multi-user.target),
  [service identity](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html#User=),
  [linger](https://www.freedesktop.org/software/systemd/man/latest/loginctl.html).
- **macOS.** A LaunchDaemon can start during system startup. System-domain
  registration requires administrative authority, while `UserName` selects a
  non-root process identity (local `launchd.plist(5)`).
  A LaunchAgent loads at user login and ends at logout. Boot still requires
  an accessible executable, configuration, and data, including any volume
  unlock. The deferred proposal specifies a non-root LaunchDaemon and an
  optional login agent. [Apple launchd startup sequence](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html).
- **Worker overlap.** The existing implementation supplies reusable patterns
  for a stable executable entry, file ownership and definition checks, atomic
  writes, bounded stop, and running versus selected build evidence
  (apps/azami/src/worker_service.rs:314,472,566,717,1083). The Linux adapter uses
  `systemctl --user`, journal output, and the user default target
  (apps/azami/src/worker_service/systemd.rs:63,191). macOS uses the GUI domain
  (apps/azami/src/worker_service.rs:85,102). Those adapters assume Worker
  lifecycle and ownership. Herdr and Codex discovery (same file:749,794) and
  receipt locking (:512) are Worker-specific. Server operation adds boot-time
  authority, configuration and working-directory continuity for relative
  SQLite paths, Ledger readiness, and database/migration failure handling.
- **Docker.** Compose and the detached example already use `unless-stopped`
  (deploy/compose.yaml:3, docs/operations/server.md:270–280,515). An existing
  container can return once its VM and Docker Engine start, provided it
  was not deliberately stopped and its dependencies are available. The
  policy neither starts the VM or Engine nor establishes readiness.
  [Docker restart policies](https://docs.docker.com/engine/containers/start-containers-automatically/),
  [Engine startup](https://docs.docker.com/engine/install/linux-postinstall/#configure-docker-to-start-on-boot-with-systemd).

## Inferences and options without a new Azami command

| Situation | When the gap appears | Existing route |
| --- | --- | --- |
| Occasional local SQLite trial | Once per new trial or after the foreground process exits. Starting it by hand is already part of the tutorial. | Document restarting from the same working directory with the same config and checking readiness. |
| Daily standalone SQLite or shared direct server | At each reboot or unexpected exit. A login service suffices where the operator logs in before use. A headless host can leave all clients waiting until someone notices and starts it. | Document supervising the existing foreground command with the host manager. Linux system scope fits administrator-managed hosts and system dependencies. User scope with linger fits an existing unprivileged deployment with boot-accessible files. On macOS, use a daemon for pre-login availability and an agent for login-only use. Preserve service identity, paths and access to the original Ledger. |
| Existing Docker VM with automatic recovery | Additional action arises when the VM/Engine fails to boot, the container was deliberately stopped or removed, or dependencies are unavailable. | Keep existing container lifecycle and readiness instructions. A separate Azami host service adds no coverage for the normal reboot path. |

No adopter counts or reboot-frequency data were available. Frequencies above
describe trigger events, not measured usage. The repository records a macOS
Worker reboot observation and defers real Linux Worker acceptance
(openspec/changes/autostart-services/tasks.md:23–24,39–51). This review ran only
CLI version/help and read the local manual. Service registration, server/DB
startup, restart, and boot trials were unexecuted.
