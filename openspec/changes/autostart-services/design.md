# Design

## Context

Read `docs/operations/server.md` and `docs/getting-started.md` before designing this change. They currently use foreground commands, explicit deployment configuration, consistent backups and explicit migration when needed. They are not proof that the proposed commands exist. Use the noun forms from organize-cli-by-noun in the new guide.

`apps/server/src/lib.rs:455–463,580–643` handles SIGTERM/Ctrl-C, marks draining, drains listeners, then retires the Ledger reader. Constants currently allow 2 seconds for request drain, 10 seconds for shutdown and 1 second for retirement. This proposal must preserve this path and test committed/rolled-back writes rather than promise every pending request succeeds. Worker signal handling is in `apps/azami/src/main.rs:964`.

## Goals / Non-Goals

Goals: install once, inspect the actual running service, deliberately restart after a binary update, and remove only Azami-owned registration. Worker macOS ships first; each later platform/component remains independently testable.

Non-goals: running the server as root, changing another user's linger, multiple named deployments per user, package installation/upgrading, automatic migration, automatic takeover of containers/custom units, or a general service orchestrator.

## Decisions

### Commands and delivery stages

Recommend `status`, not `current` or `check`: this inspects a managed service, not the caller's identity; `check-ready` remains the server's readiness probe. `install/uninstall` matches `hooks install/uninstall` and ADR 0009. These commands belong under Advanced:

| Command | Contract |
| --- | --- |
| `azami server install [--at-login] [--config FILE] [--working-directory DIR] [--executable PATH]` | Resolve and display safe defaults, register for user startup, start once and check readiness. |
| `azami server status` | Read registration, PID/process state, readiness, configured executable entry and running build evidence without changing anything. |
| `azami server restart` | Gracefully stop the owned process, verify exit, then start once using installed settings and check readiness. |
| `azami server uninstall` | Gracefully stop and unregister the owned service; preserve all deployment data. |
| `azami node add SERVER`, `azami setup`, `azami node show`, `azami worker restart`, `azami node delete` | Current Worker registration, setup, inspection, restart and removal. See the [enrolled Node contract](../use-enrolled-nodes-for-daily-operations/specs/node-enrollment-administration/spec.md) for the current command and credential lifecycle. |

Do not add a daemonizing flag to foreground `start`. Stage 1 ships macOS Worker and only its required shared foundations. Stage 2 adds Linux Worker, stage 3 Linux server, and stage 4 macOS server. Unsupported platform actions remain absent until their stage ships. Identical install is a no-op (no restart); report current status and offer restart if stopped. Changed explicit inputs require uninstall then install. A changed invoking PATH refreshes the owned Worker registration.

### Ownership, platform and failure boundaries

Use one managed identity per user/component: systemd `azami-server.service` and `azami-worker.service` under the user's unit directory; macOS boot-server label `com.azami.server.<uid>` in `/Library/LaunchDaemons`, with the same UID-qualified label in the user LaunchAgents directory for --at-login. Worker uses a user LaunchAgent. Reject simultaneous boot/login server registrations for the same account; switching scope requires uninstall first. Use shell-free structured argv and properly escaped unit/plist serialization. Persist a private ownership manifest containing schema version, file digest, component, paths and installation inputs; never a secret or full environment snapshot. Serialize mutations with a per-component lock and atomic file replacement, checking owner, symlinks and current file digest before acting.

An unknown preexisting name/file, user edit, unsafe owner, or mismatched manager registration is a conflict. Do not overwrite, stop or unload it, including during uninstall/restart. Ask the user to inspect and move/reconcile it manually; no force flag in stage 1. A missing manager registration alone is not completed uninstall: verify removal of the owned definition file as well, using the recovery table below. Preserve existing unrelated units and provider services.

Preflight all files before writing. On registration/start failure, retain only the owned artifacts actually installed and report their state; never claim success or delete deployment data. A later identical install/status can inspect that partial state; explicit restart retries after repair. Record enough ownership state before manager calls to recover from interruption. Recheck the manager PID belongs to this managed registration before signalling; never kill by executable name, port, or broad process search.

### Boot startup, privileges and session fallback

Each server platform defaults to startup after OS boot without an SSH or GUI login: stage 3 uses a Linux user unit plus linger; stage 4 uses a macOS LaunchDaemon with the installing account's non-root UserName. `azami server install --at-login` explicitly chooses session-scoped installation. It never silently substitutes this weaker scope after an authorization failure. Worker remains session-scoped because Herdr and agent windows, provider login and user keychain context are session resources; starting it before login cannot create those resources. Worker stages 1 and 2 must not enable linger or install a LaunchDaemon.

Linux server recommendation: retain the user unit, enable it with `systemctl --user enable --now`, and enable the invoking user's linger if absent. Show this account-wide effect in the pre-install preview. Attempt logind SetUserLinger for the caller UID with interactive authorization disabled (equivalent to loginctl --no-ask-password enable-linger for that user). On authorization-required/denied, stop without claiming boot installation and show the user-run command; do not run sudo or change policy. Verify linger afterward. Never disable linger on uninstall: other user services may depend on it. If enable succeeds but registration later fails, report that lingering remains enabled and provide inspection/reversal guidance instead of rolling back another service's persistence.

Upstream logind selects set-self-linger when target UID equals the caller effective UID. Its policy currently allows that action for any/active/inactive sessions; set-user-linger instead defaults to administrator authentication. Distro policy overrides, older versions without the self distinction, or local rules may require administrator authorization for self too. Do not infer permission from an SSH session or an upstream version string; use the host's actual authorization result. A system unit with User= also provides boot startup but requires privileged system registration and adds another configuration scope. It is not the first-stage Linux default or an automatic fallback.

macOS recommendation: show the small privileged OS command sequence for the user/administrator to review and run, rather than installing a privileged helper or running the whole Azami CLI under sudo. Unprivileged install resolves paths and stages a validated plist, showing label, UserName, argv, HOME, workdir and destination. It reports administrator-action-required until installation and bootstrap are verified. The user runs the displayed OS install/bootstrap commands, then reruns `azami server install` to verify completion. Existing ownership checks apply to the staged and installed bytes; no success is claimed for a pending plan.

Example administrative sequence (render exact safely quoted absolute paths and numeric UID for the real account; placeholders here are not executable):

```sh
sudo /usr/bin/install -o root -g wheel -m 0644 /ABSOLUTE/STAGED/com.azami.server.UID.plist /Library/LaunchDaemons/com.azami.server.UID.plist
sudo /bin/launchctl bootstrap system /Library/LaunchDaemons/com.azami.server.UID.plist
azami server install
```

Never display `sudo azami ...`. Before copying, the administrator reviews the exact staged plist: UserName must be the non-root intended account, no privileged sockets, scripts, shell interpolation or root execution, only the resolved executable and non-secret arguments. Keep the staged directory private and detect any digest change before completion. Do not overwrite an existing foreign root-owned plist. Destination is root:wheel 0644 with trusted parent ownership. The final installed content must match the reviewed plan. Administrative commands for later restart/uninstall are similarly limited to the exact owned system job/file; no assumption that initial installation grants permanent administrative access. Compatible binary replacement at a stable user-owned entry does not require rewriting the plist, but system-domain process control may still require authorization.

| Platform/scope | User commands | Administrator authentication | After reboot |
| --- | --- | --- | --- |
| Linux default | `azami server install`; `azami server status` | 0 under upstream self-linger policy; if host requires it, user runs the shown `loginctl enable-linger USER` with host authorization and retries (typically 1 authorization, policy-dependent). | Enabled user unit starts with lingering user manager; no login required. |
| macOS default | `azami server install`; displayed OS copy/bootstrap commands; `azami server install`; `azami server status` | One initial installation authorization session normally covers the two sudo commands; may prompt twice if credential caching is disabled. Later privileged maintenance can require authorization again. | System LaunchDaemon starts as UserName, without login, once startup volumes are unlocked/available. |
| Linux session fallback | `azami server install --at-login` | 0; never changes linger. | Login required if linger is disabled. Existing external linger may make it start earlier; status reports actual persistence. |
| macOS session fallback | `azami server install --at-login` | 0 | User LaunchAgent starts only at login. |
| Worker, both OSes | `azami worker install` | 0 | Session-scoped; waits for Herdr/provider availability, does not promise unattended boot. |

Set explicit HOME from the selected account record plus resolved XDG/config/workdir paths; do not assume launchd inherits login environment. A daemon cannot rely on an unlocked login Keychain or data-protection keychain. Server boot credentials must be readable from protected file-based configuration without interactive unlock; never put DB credentials in the plist. A home directory or executable not mounted before login requires an explicit boot-accessible path, not a silent relocation of SQLite. FileVault can prevent startup-volume access until its initial unlock; this is not solved by LaunchDaemon. Current macOS can support remote unlock on some hardware/configurations, but this feature does not configure it or promise pre-unlock service.

Status separately displays requested startup mode, effective boot_start enabled/disabled/unknown, login_required yes/no/unknown, linger, registration and current readiness. Distinguish configured boot eligibility from an actual observed reboot acceptance test and show storage-unlock constraints. No login-free guarantee is inferred merely from a plist file existing.

### Configuration, SQLite and secrets

The short path is `azami server install`. Reuse existing configuration discovery and precedence: system file, user file under absolute XDG_CONFIG_HOME or HOME/.config, and the existing explicit deployment selection (`--config` / AZAMI_CONFIG). Do not invent a new default config location or flatten shared config into the standalone file format. Record the exact resolved source paths (or built-in defaults) and non-secret resolver context so the service sees the same layers. Check all sensitive source permissions as before; flags are overrides, not required boilerplate.

Resolve executable from the invocation entry: an absolute/relative argv[0] is made absolute without dereferencing its final symlink; a bare command is resolved against the invocation PATH. Verify it selects the running executable. current_exe alone is insufficient because it can return a Homebrew Cellar target. If only a versioned Cellar path is known, use a stable prefix/opt entry only after verifying it selects the same binary; otherwise fail with `--executable PATH` guidance. Never silently choose another installation.

Default workdir is the installation-time absolute current directory only when it preserves a verified existing relative SQLite target. For an absolute database path or remote database with no relative file references, use the user's existing home directory as a stable default. Relative TLS/config file references must also retain their meaning. No search for a similarly named database and no automatic rebasing to the config directory. An explicit --working-directory chooses the intended base, including explicit consent to a new relative database under normal start behavior; preflight itself never opens/creates/migrates a Ledger.

| Condition without overrides | Outcome before registration |
| --- | --- |
| Default config sources are readable/protected, executable entry is verified, DB and other file paths are absolute | Display sources, executable and home workdir; install without extra flags. |
| Relative SQLite target already exists as a readable, unambiguous file under the invocation directory | Pin and display that absolute directory; install using exactly that existing target. |
| Relative SQLite is absent (including built-in azami.db), parent/path is ambiguous, or relative file semantics cannot be verified | Stop without creating anything; show `azami server install --working-directory DIR` and explain selecting the original deployment directory or explicitly choosing a new one. |
| Existing config is unsafe/missing or required settings exist only in excluded secret environment | Stop; explain protected configuration and show `--config FILE` when selecting a different deployment file resolves the issue. |
| Invocation entry cannot be verified or only an unstable Cellar target is known | Stop and show `--executable PATH` with a stable-entry example. |

Before any write or manager call, show all three decisions and their origin (default/override): config sources, executable entry, working directory. This is an informational preview, not an extra confirmation for unambiguous defaults. Ambiguity produces a typed failure and the exact missing override, not an interactive prompt that blocks automation. JSON mode puts the same resolved plan in structured output without prose on stdout; human preview goes to stderr. Never print database credentials or config contents.

Recommend a protected deployment directory outside a checkout (0700) and sensitive configuration 0600. Reject unsafe ownership or permissions, without silently chmodding user files. Preserve SQLite path semantics, config layers and migration policy; explicit migration uses the installed directory and configuration.

Unit/plist contains only executable, action, config path, working directory and minimal non-secret runtime paths. Never embed tokens, DB URLs, config contents or captured AZAMI_TOKEN/DATABASE_URL/PGPASSWORD environment. Construct a documented allowlist environment (HOME and required non-secret XDG/provider locations); do not import a shell profile or the service manager's arbitrary application overrides. Preserve config/keyring credential resolution. Fail before registration if required values exist only in excluded environment and tell the user to move them into protected configuration. Worker must use existing enrollment/credential storage, not copy secrets into its service manifest.

### Start failures and graceful lifecycle

Server install/restart submits one start request and waits up to 30 seconds for readiness from the owned live process. A response from an unrelated listener is never success; an occupied port never causes stopping the incumbent. A live but unready process at timeout is reported honestly. Explicit migration remains a separate user action.

Linux recommendation: use Restart=on-failure, RestartSec=5s, StartLimitIntervalSec=300s, StartLimitBurst=4. This bounds starts to four in the window (initial/manual starts count; normally at most three retries in a burst). When the limit trips, leave failed until a deliberate restart; do not add a timer that reopens the budget. Failures spaced beyond the window can retry again, so this is a windowed limit, not a lifetime limit. No prior-readiness condition is required. Explicit stop never triggers restart.

Current `apps/cli/src/failure.rs:214–247` uses 78 for invalid configuration but 1 for listener failures, migration-required, migration timeout/failure and generic server/Ledger errors. Exit 1 cannot safely distinguish permanent startup problems. Add typed, service-specific exit classification for managed launches: port/listener configuration = 80, migration required/failed/timeout = 81, configuration = 78 (parser = 2); RestartPreventExitStatus=2 78 80 81. Preserve public failure codes and ordinary foreground exit contracts by using a hidden managed-launch context on server start, emitted only by generated service definitions. Never classify by log text. Other transient/fatal failures retain nonzero codes and receive the bounded Linux retry policy. Document the internal context, and test it cannot skip authorization or migration rules.

macOS server stage 4: native KeepAlive SuccessfulExit=false cannot exclude selected nonzero codes; Crashed=true covers crash signals only; ThrottleInterval spaces starts but does not bound their count. Recommend KeepAlive=false in stage 4 rather than an unbounded or incorrectly classified restart loop. LaunchDaemon still starts at boot; unexpected exit is visible and requires explicit restart. A finite policy equivalent to Linux needs an additional supervisor/budget mechanism and is deferred, not silently advertised. No readiness gate is retained on either OS. Container users do not need this installer: use Docker's restart policy and existing container lifecycle, not a second host manager.

Uninstall/restart request SIGTERM through the manager and allow at least 30 seconds, exceeding the current application shutdown plus retirement budget. Verify exit before unregistering or starting a replacement. Do not request force-kill escalation on command timeout; return a stop-timeout diagnostic and retain registration/state for inspection. Use systemd SendSIGKILL=no for CLI-managed stops. On macOS, use the authorized system-domain action for a daemon (or user-domain action for an agent) to send TERM with launchctl kill to the verified job and wait for exit before bootout; do not bootout a live job as the first stop action. KeepAlive=false prevents macOS respawn during that wait. Linux uses a deliberate manager stop to suppress its restart policy. Set ExitTimeOut=30 for OS-initiated stops; do not set zero (the local manual warns that infinite wait can stall shutdown). CLI timeout leaves the job registered instead of escalating. OS logout/shutdown may impose its own final termination, and crashes/power loss are outside graceful-stop guarantees; transaction atomicity and backups remain necessary. Validate these distinctions on supported macOS.

Worker stages 1 and 2 share ownership, config, executable and lifecycle behavior. It additionally verifies a usable existing enrollment, the intended Herdr socket/runtime directory, provider integration and keyring access in the service context. It does not install hooks, log in to providers, start Herdr or seat agents. Worker network reconnection stays inside the existing Worker loop; use no unconditional manager respawn loop. Missing Herdr/server is shown as disconnected, not ready. User startup and an explicit restart launch it again after process exit. Worker acceptance must exercise starting before Herdr and later connection without manual environment exports.

### Stable executable entry and daily builds

Resolve a verified absolute executable entry by default (or accept --executable), preserving the selected symlink path rather than freezing its current target. A Homebrew user should select the stable prefix/opt entry (for example `/opt/homebrew/opt/azami/bin/azami`), never a versioned Cellar path. Validate executable/access before installation and every restart; do not silently select another PATH binary. Unlinking that entry produces a visible failed status and requires repair. No binary is copied by install.

For develop, recommend a dedicated user-controlled stable entry pointing to an immutable built artifact outside a disposable checkout. Build/test the next artifact separately, keep the old one for rollback, then atomically replace that entry while the old process is stopped. Do not overwrite an executing image or rely on a checkout's target directory surviving clean/build. A direct absolute target/debug path is allowed but its lifetime and replacement are the caller's responsibility.

Daily update procedure: inspect status and preserve current build identity; follow the coordinated upgrade/backup procedure when data/schema/public syntax changes; stage the new binary; gracefully stop via uninstall (configuration/data remain); update the stable entry or complete brew upgrade; reinstall with the same saved paths; inspect status and logs/readiness. For compatible atomic package updates with the entry unchanged, upgrade then `server restart` / `worker restart` is sufficient; never run old/new server processes against one Ledger. A changed executable path requires uninstall/install. No automatic restart on brew upgrade is promised.

Status distinguishes configured entry, currently selected file version, and the running process. Reuse identify-prerelease-builds startup logs tied to PID/start instance for running version/commit/source state; a new file's `--version` does not prove the old process changed. If correlation is unavailable, say running build unknown and provide the log location; never substitute the selected file version. Do not add RPCs solely for build identity.

### Worker provider socket selection and persistence (stages 1 and 2)

The service-only examples below describe the initial CLI. Follow the [current setup and recovery guidance](../../../docs/getting-started.md#register-with-a-live-approval-code) for the enrolled Node lifecycle.

`azami worker install` needs no new socket flag. Reuse the existing resolver in this order: `AZAMI_WORKER_PROVIDER_SOCKET`, configuration file `worker.provider_socket`, `HERDR_SOCKET_PATH`, then the existing default location. Preserve config-relative path semantics and resolve to an absolute path before registration. The first applicable source selects the endpoint; lower-priority alternatives do not create ambiguity and an unavailable explicit selection must not silently fall back. Do not choose the first of multiple sessions when the resolver cannot identify one, or scan unrelated sessions to invent a default.

Only when creating or recreating a service registration, verify the selected endpoint responds as a running Herdr using a read-only provider request, not merely that a socket file exists. Display the absolute socket path, its source and successful verification with the other installation decisions. Persist that non-secret path in the owned registration and ownership inputs; launch the Worker with this explicit provider setting, independent of future shell or manager environment. Do not capture other environment variables or credentials. This does not start Herdr or alter its session.

If an identical owned registration already exists, leave it unchanged and report its current state without requiring live Herdr verification; stopped Herdr is waiting/unavailable, not an installation failure.

For creation or recreation, if resolution is missing, ambiguous, stale or not a usable Herdr endpoint, stop before registration with a typed configuration failure. A timeout during this pre-registration verification also fails without writing a registration. Explain how to start the intended Herdr session and select it using the existing environment/configuration settings, then retry `azami worker install`. Installation validates a live endpoint once; later session startup must not depend on Herdr already running. The Worker waits and retries the saved endpoint with backoff until available or deliberately stopped, without a busy loop or a manager crash loop. If the post-registration connection wait times out, retain the owned registration and report registered/waiting rather than connected; this is distinct from a pre-registration verification failure.

Herdr restarting at the same path reconnects without reinstall or re-enrollment. Never automatically switch to a different session/path. `azami worker status` shows the saved `provider_socket` and provider availability separately from server connection. If that endpoint is unavailable, report waiting/unavailable (or unknown when not observable), explain that Herdr may be stopped or its path changed, and show recovery: restart Herdr at the saved path, or select and verify the intended new endpoint, run `azami worker uninstall`, then `azami worker install`. Do not claim a path change is proven by a connection failure. Preserve enrollment and receipts through this reinstallation.

Example Worker preview and result (illustrative path only; preview precedes registration):

```text
Herdr socket: /ABSOLUTE/RUNTIME/herdr.sock (HERDR_SOCKET_PATH)
Herdr endpoint: verified running
This socket path will be saved for future logins; no environment exports are needed.
Worker service installed and connected.
Next: azami worker status
```

JSON includes the same resolved path and source in the install plan; Worker status adds `provider_socket` and `provider_availability` (available/unavailable/unknown). Neither output includes credentials. Worker acceptance uses a named Herdr session, installs from its selected endpoint, then logs out/in with both socket environment variables absent and verifies the Worker connects to that same session. Also verify late provider startup, same-path restart, changed-path guidance, missing/ambiguous selection and a non-Herdr socket without modifying unrelated sessions.

### Output, logs and error examples

Follow existing language selection and JSON envelope. Status is a successful observation even if stopped/unready; command execution failures remain typed failures. Result fields: component, manager, installed, enabled, state (running/stopped/failed/unknown), pid (nullable), readiness (ready/unready/unknown/not_applicable), connection (connected/disconnected/unknown/not_applicable), executable_entry, selected_build (nullable), running_build (nullable), log_commands, next_commands, linger, startup_mode, boot_start and login_required. Unknown is not healthy. No secret values or raw config/manager dumps are returned. Logs are local diagnostics, not copied into status JSON.

Linux logs: `journalctl --user -u azami-server.service` (Worker uses its unit). macOS uses protected per-component stdout/stderr files in the user's state directory; status prints exact paths and a safe quoted tail command. Create directories 0700/files 0600. macOS Worker caps each stdout/stderr stream at 1 MiB plus one 1 MiB previous file; logs remain after uninstall. Retain startup identity and stop/drain events; existing application redaction rules apply.

Example inputs for an existing protected default configuration with an absolute SQLite path:

```sh
azami server install
azami server status
azami server restart
azami server uninstall
```

English success (the first three lines are printed before installation):

```text
Config: /home/example/.config/azami/config.toml (default discovery)
Executable: /home/example/.local/bin/azami (invocation entry)
Working directory: /home/example (default; database path is absolute)
Server service installed and ready (systemd user).
Startup: boot; login required: no
Linger: enabled (verified)
Next: azami server status
Logs: journalctl --user -u azami-server.service
```

Japanese failure:

```text
Server の起動に失敗しました。ポートが使用されています。
登録は残っています。既存のプロセスは停止していません。
ログを確認し、設定を直してから azami server restart を実行してください。
```

Other fixed messages: “Explicit migration is required. Back up the Ledger, run server migrate with the installed configuration and working directory, then restart.” / “Managed service file was edited. Inspect it before retrying; no files or processes were changed.” / “Service did not stop before the deadline. No replacement was started.” Localized equivalents must preserve these facts.

Proposed typed service failures use `thiserror`: service_manager_unavailable, service_configuration_invalid, service_definition_conflict, service_start_failed, service_stop_timeout, service_operation_failed, service_recovery_required (with the retained file path); exit 5 and retry_safe false for these operation failures, with specific read-only status/log guidance. Parser failures retain exit 2. Preserve the owning server cause when safely available; never infer a migration/port cause by parsing raw log text. Generic failed-start guidance is the fallback. JSON example:

```json
{"code":"service_definition_conflict","message":"Managed service file was edited. No changes were made.","retry_safe":false,"next_commands":["azami server status"],"exit_code":5}
```

Uninstall success says registration removed and configuration, Ledger, credentials and logs preserved. An unchanged install says already installed and explicitly says no restart occurred.

## Risks / Trade-offs

- Boot services need accessible files and sometimes authorization: default to boot scope, expose --at-login explicitly, and never claim success for pending authorization.
- macOS lacks a native finite retry budget: expose the no-respawn limitation; Linux uses explicit failure exclusions and a bounded start window.
- Manager semantics vary: validate generated templates on supported Linux/macOS in disposable users/VMs; do not test registration on a contributor's daily machine.
- Runtime build correlation may be unavailable: report unknown, never infer it from a replaced file.

## Migration Plan

No automatic adoption. Existing containers, custom units and foreground processes keep their current instructions. Users stop their own deployment before opting into this managed identity. The installer never disables another service or enables a second server on an occupied port. Publish Worker setup with stage 1, then the independent server path/workdir/config and daily-update instructions with each server stage. Rollback removes only managed registration and restores a compatible binary using the same data/backup policy.

## References

Systemd restart/stop settings: [systemd.service](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html) and [systemd.kill](https://www.freedesktop.org/software/systemd/man/latest/systemd.kill.html). LaunchAgent behavior must also be checked against the supported host's `launchd.plist(5)` and `launchctl(1)` manuals; local manual inspection is read-only. No manager registration was performed for this proposal.

## Primary evidence and items requiring verification

- [logind policy](https://raw.githubusercontent.com/systemd/systemd/main/src/login/org.freedesktop.login1.policy), set-self-linger versus set-user-linger; [logind implementation](https://raw.githubusercontent.com/systemd/systemd/main/src/login/logind-dbus.c), method_set_user_linger checks effective UID. Host distro/version/policy and actual prompt count require verification; no authorization was attempted here.
- [loginctl](https://www.freedesktop.org/software/systemd/man/latest/loginctl.html) describes boot/user-manager persistence. [systemd.service](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html) and [systemd.unit](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html) define exclusions and rate limits.
- [Apple launchd startup](https://developer.apple.com/library/archive/documentation/MacOSX/Conceptual/BPSystemStartup/Chapters/CreatingLaunchdJobs.html) distinguishes system daemons and login agents. Local launchd.plist(5) confirms UserName applies to the privileged system domain and describes KeepAlive/ThrottleInterval. Supported macOS bootstrap/bootout authorization and no-login boot tests require verification in a disposable VM.
- [Apple TN3137](https://developer.apple.com/documentation/technotes/tn3137-on-mac-keychains) documents keychain context limits; [Apple FileVault](https://support.apple.com/guide/deployment/intro-to-filevault-dep82064ec40/1/web/1.0) describes unlock prerequisites. Boot-time file/keychain access for supported OS releases requires acceptance testing; do not claim it was exercised here.

This proposal used only source/manual inspection. No sudo, unit/plist installation, linger modification or reboot was performed.

## Recovery details and staged acceptance

### macOS activation and restart

Both managed LaunchDaemon and --at-login LaunchAgent plists set RunAtLoad=true and KeepAlive=false. Bootstrap starts the job once; subsequent system boot loads the daemon, while user login loads the agent. A loaded but stopped job is started with `launchctl kickstart system/LABEL` (or `gui/UID/LABEL` for an agent), without -k. For a running job, restart first requests TERM, waits for verified exit, then kickstarts; never use kickstart -k to bypass graceful shutdown. If not loaded, verify the owned plist then bootstrap the appropriate domain. System-domain actions are displayed for authorized user execution as ADR 0010 requires; verify manager state and readiness afterward. Lack of privilege is pending action, not success.

### Reconcile interrupted operations

Every row assumes manifest identity, definition bytes and manager target agree wherever present. Any mismatch is a conflict: preserve it and stop. A missing manifest provides no authority to adopt a file or manager job. Retain a recoverable operation record until all steps are verified.

| Observed owned state | Repeated install | Repeated uninstall |
| --- | --- | --- |
| Plist/unit file exists, manager registration absent | Revalidate recorded bytes; bootstrap/load and enable the same definition, then verify process/readiness. Show required macOS administrative commands. | Remove only the verified owned file (show root file removal for daemon), reload manager if needed, verify file and registration absent, then clear manifest. |
| Registration unloaded during removal, file remains | Treat as incomplete operation; explicitly report it and resume registration only when install is requested. | Resume file removal; do not report success merely because bootout already succeeded. |
| Manifest remains, file and manager registration absent | Validate saved inputs and recreate registration from that owned plan; no data relocation. | Verify both absences and clear only stale ownership/operation metadata; data and logs stay. |
| Manager job remains, definition file missing | Require verified recorded manager identity; restore the owned file from validated inputs before completing install. | Stop/unload the verified job, confirm no live process and no file, then clear manifest. |
| File and registration present but process stopped | Identical install reports installed/stopped with restart guidance; no implicit restart. | No process stop needed; unload registration, remove file, verify both absent. |
| Nothing exists | Normal install. | Successful absent no-op. |

Uninstall success requires no live owned process, no manager registration and no owned registration file. If administrator removal is pending, retain the manifest and report pending. Never delete configuration, Ledger, credentials or logs to reconcile these states.

### Explicit restart after Linux rate limiting

After verifying ownership and successfully stopping any old process, `azami server restart` runs `systemctl --user reset-failed azami-server.service` for this unit only, then starts it. This deliberate action resets the failed state and start-rate counter even immediately after the four-start limit. Never run reset-failed without a unit name or reset unrelated services. Show that the retry budget was reset; typed permanent-error exclusions still apply. Automatic restart never resets the counter. If reset or start fails, preserve and report that partial state.

### ADR alignment

ADR 0010 matches this design: non-root boot server, explicit session fallback, unprivileged Azami, displayed narrow administrative actions, ownership-only cleanup and independent Worker delivery. Self-linger is attempted only when host policy authorizes it without elevation. No ADR edit is needed. Each platform stage must pass its own disposable boot/recovery tests before advertised support; Linux server delivery does not claim macOS or Worker support.


### macOS Worker implementation boundary

Stage 1 uses label `org.azami.worker` in the current GUI user's domain and
`~/Library/LaunchAgents/org.azami.worker.plist`. The private state and logs
are under `~/Library/Application Support/azami/org.azami.worker`. A manifest
records schema, label, input plan and SHA-256 of the generated plist. The
label is component-specific; no multi-instance user option is introduced.
Only tests construct a separate label and HOME.

The existing CLI uses `azami worker --config FILE install`; install also
accepts `--executable PATH` and `--working-directory DIR`. No socket flag or
new foreground spelling is needed. It preserves existing saved enrollment
and configuration, and rejects configuration that cannot work without shell
credentials. Socket selection uses the existing resolver. The generated
argv uses `/usr/bin/env -i` without a shell, with only HOME, the installer's absolute
PATH entries, explicit provider socket, and configured XDG_CONFIG_HOME,
XDG_DATA_HOME and XDG_RUNTIME_DIR. This prevents arbitrary launchd environment
values from overriding application settings. No server URL or secret is
copied into the plist or manifest.

The receipt listener's existing exclusive lock is checked before starting a
job. A manual Worker is reported with Ctrl+C guidance, never stopped.
A simultaneous competing launch is still rejected by the listener before
opening a server connection generation. The installed runtime directory is
preserved; operators must use the same runtime context for Member commands.

Status reports manager state, provider availability and server connection
separately. The first macOS Worker release has no authenticated local
connection-health RPC, so server connection and readiness remain `unknown`;
process presence is never described as connected. Provider availability is
a read-only Herdr observation. Missing Herdr retains the existing retry loop.

Selected build comes from the saved executable entry's `--version`, with a
bounded wait. Running build comes from a private startup JSON record under 4 KiB, written
by `identify-prerelease-builds` in managed context. Its Worker PID and timestamp
must agree with the current process reported by launchd and the OS. Log
retention cannot erase this record. A bounded stderr tail is a fallback for
older evidence; missing/invalid evidence yields `unknown`, never the selected build.
`sysinfo` uses the same macOS system-only dependency already used by Herdr,
refreshing only that PID and no environment. Worker status reads the active
delivery child PID from the supervisor, checks its parent and pinned
executable, and uses the same bounded `--version` probe as for the selected
build. Text shows that build on the running delivery line and shows the
supervisor separately when it differs. JSON keeps the supervisor in
`running_build` and adds optional `delivery_build`. No new startup logging format,
RPC, migration, or auto-update supervisor is added.


### Concurrent definition edits and bounded Worker logs

Installation persists a new definition with no-clobber semantics, including
when Herdr verification yielded to another writer. Uninstall moves the actual
file into a unique private recovery directory and permanently retains it.
The result reports retained paths; edits through still-open descriptors are
preserved too. No inspect-then-delete or restoration step remains. Ownership
metadata is retained the same way. A partial failure reports the recovery
directory. The generated running-build snapshot is separate replaceable
metadata, updated atomically without accumulating retired snapshots.

Managed Worker logging is initialized before its async runtime using safe
rustix descriptor operations. Each stdout/stderr pipe has a dedicated drain
and a disk writer with a bounded queue of 32 x 4096-byte chunks. Saturation
omits diagnostics rather than waiting on disk; a later marker reports omitted
bytes when capacity returns. Disk failure disables writes until restart but
continues draining. Shutdown closes pipe writers and allows a shared 500 ms
deadline for drain completion, without joining blocked threads. Each
stream has a 1 MiB current file and one 1 MiB previous file. Rotation copies
between verified open descriptors and truncates them without renaming over
independently replaced paths. This adds no child-process supervisor and does
not alter foreground streams or Worker reconnect behavior. A separate small
startup record preserves running-build evidence when logs rotate or chunks
are omitted. Startup record I/O occurs before delivery begins.

launchd directs early stderr to private startup.log, which is truncated at
startup when larger than 64 KiB. Status includes its viewing command. Normal
logging begins after ownership validation; initialization failures remain in
the startup file. Capturing the existing foreground socket before Ctrl+C and
passing that exact value to install (and back to foreground execution) is the
primary documented transition.

Startup manager requests allow 20 seconds for launchd's default ten-second
spawn throttle; read-only manager inspection retains its ten-second limit.
This changes no respawn policy and adds no force-kill of the Worker.


### Linux Worker implementation boundary

Stage 2 shares the existing Plan, manifest validation, provider verification,
receipt conflict checks, retained-file operation, typed failures and build
snapshot with macOS. The existing manifest field name plist_sha256 is retained
for compatibility; on Linux it hashes the unit definition. The systemd
adapter owns rendering, manager commands and the exact enable symlink.
No new service library or child-process supervisor is introduced.

Use azami-worker.service in XDG_CONFIG_HOME/systemd/user (default under HOME),
with a private state directory at ~/.local/state/azami/worker. Unit Type=exec,
Restart=no, SendSIGKILL=no and journal streams preserve deliberate recovery
and early failures. The env -i invocation retains only the common explicit
allowlist. Unit quoting escapes percent specifiers and ExecStart dollar
expansion. Reject unknown fragments, masks, drop-ins and NeedDaemonReload.
Create the exact default.target.wants link without replacing existing files;
retire only this link and the owned unit/manifest into reported recovery paths.
Stop through systemctl --user stop --no-block and require inactive/no PID
before reset-failed (this unit only) and start. No force kill or system unit.

Read linger when available and report unknown otherwise. Only display
loginctl enable-linger UID; never execute it, disable linger, or promise that
Herdr and encrypted session resources become available before login.

Mac behavior remains unchanged. At the requester's explicit platform boundary,
this stage uses mock systemd checks on macOS; real Linux compilation,
user-manager lifecycle and provider delivery remain a separate unchecked task.
References: [service semantics](https://www.freedesktop.org/software/systemd/man/latest/systemd.service.html)
and [execution/stdio semantics](https://www.freedesktop.org/software/systemd/man/latest/systemd.exec.html).

Linux WorkingDirectory uses an unquoted absolute path with only percent
specifier escaping; it is not an ExecStart argument. Literal quotes, dollars
and backslashes remain path characters. A trailing space or backslash gets
a /. suffix to avoid configuration-line trimming or continuation. Linux CI
runs systemd-analyze verify on disposable units with these characters and
explicitly reports a missing verifier. This is offline syntax verification.

The Linux stop loop has a 30-second polling window checked between manager
observations, after the stop request returns. Manager invocations each have
a separate 35-second timeout. There is no end-to-end 30-second CLI deadline;
documentation distinguishes this from the unit's own TimeoutStopSec=30.

### Service PATH and native executable diagnostics

Persist only absolute PATH entries in their original order, dropping empty,
relative and control-containing entries. Keep the environment allowlist; do
not copy secrets or source shell profiles. On repeat install, verify ownership
and preserve every other saved input. Reject an empty filtered PATH. Publish
the changed PATH with a single atomic manifest replacement. Keep the original
launch arguments for ownership checks and use the saved override when starting
the managed delivery child. Both the old and new manifest match the same
manager definition, so an interrupted write needs only another install. The
CLI guides a running Worker to explicit restart. Existing schema-1 manifests
without an override keep their original PATH.

Install/status use the same Codex queue-capability resolver as native Delivery,
with the saved environment (including service-state path) and working directory.
A bounded probe requires --thread/--message support; missing binaries, missing
runtimes and failed probes produce unavailable rather than an install error.
Human and JSON output identify the executable and repair commands. Selected
build probing uses saved PATH too. This does not assert session eligibility
or successful Delivery. Tests must cover an env-node launcher with node in a
separate saved PATH directory; lifecycle-only acceptance missed this defect.
