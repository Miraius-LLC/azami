# Configuration files

Command examples use v0.0.3. For v0.0.2, use the
[versioned configuration guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/configuration.md).

Use the user file for personal settings and the repository file for
settings shared with contributors. Run `azami config show` to see
which settings the CLI resolved and where they came from.

## User settings

On Linux and macOS, save the user file at
`$XDG_CONFIG_HOME/azami/config.toml` when `XDG_CONFIG_HOME` is an
absolute path. Otherwise, use `$HOME/.config/azami/config.toml`.
On Windows, use `%USERPROFILE%\.config\azami\config.toml` and leave
`XDG_CONFIG_HOME` unset. Create the parent directory if needed. The CLI and server read the system file
`/etc/azami/config.toml` before the user file.

Start the file with the integer `version = 1`. Put `lang` and
`server_url` at the root, above any tables. This example chooses Japanese
for CLI presentation and points the client at a local server. The
optional `[server]` table configures the local server itself.

```toml
version = 1
lang = "ja"
server_url = "http://127.0.0.1:7420"

[server]
listen = "127.0.0.1:7420"
health_port = 7421
```

Inspect the settings with either form:

```sh
azami config show
azami config show --json
```

The CLI displays the selected value and its source. For the example,
`lang` comes from the user file unless a higher-priority input, such as
`AZAMI_LANG`, overrides it. The JSON form places settings under
`result.settings`. The command resolves local CLI settings and repository
policy without contacting the server. The `hooks.claude.user_settings`,
`hooks.codex.user_settings`, and `hooks.agy.user_settings` entries show the
state of Azami's hook entries in the selected user settings files and identify
their source. The `agy.*` entries do the same for Antigravity settings.
The inspection leaves the files unchanged and omits hook command text.
To trace a Worker or Member
provider socket, follow [the Herdr endpoint lookup](#share-the-local-herdr-endpoint).

Set the client origin with `server_url` in the user or system file.
`AZAMI_SERVER_URL` overrides both files. Use an HTTPS origin or an HTTP
origin with a loopback IP literal such as `127.0.0.1` or `[::1]`. Plain HTTP
with `localhost` is rejected. A trailing slash is allowed. Omit user
credentials, paths beyond the root slash, queries, and fragments. An
explicit port must be in the range 1–65535. See
[Server configuration](operations/server.md#configuration-files)
for deployment settings. If a shared file is invalid, correct the version,
key, or value at the reported position and rerun `azami config show`.

### Set the client unary deadline

Use `[client].unary_deadline_ms` in the user or system file to set one
deadline for unary calls. Give it a positive duration in milliseconds.
When the setting is omitted, calls eligible for replay use 30 seconds
and other calls use 10 seconds. The deadline covers the handshake and
any backoff, retry, or Report credential refresh for that call.
`azami config show` shows the configured value or the 30-second
default for replayable calls. The Server uses a separate budget for
[startup migrations](operations/server.md#startup-migrations).

### Set the delivery deadline

Use `[delivery].deadline_ms` in the user or system file to set the
Worker's per-attempt Delivery budget in milliseconds. The default is
30000. Set it in the Worker's account and restart the Worker to apply it.
This setting is separate from the CLI deadline and the Server's
[native input lease](operations/server.md#configuration-files).

### Migrate unversioned global TOML

Earlier builds can read server-only settings without a version in the
system or user file. Migrate these files with an account authorized to
read and update them. When changing a shared system file, include every
affected invocation.

1. Before editing, privately resolve the effective settings for the CLI,
   Worker start and Server start, including its startup migrations, as
   applicable. Use each invocation's actual account, arguments,
   environment, working directory and mounted files. Server TOML layers
   apply in system, user, explicit deployment order. The `--config`
   argument takes precedence over `AZAMI_CONFIG` when selecting the
   deployment file. Account for environment and argument overrides,
   including `AZAMI_DATABASE_URL`, and identify the effective database,
   listener and TLS settings. Confirm the Worker origin separately.
   When no URL is configured, Worker start and `azami config show`
   use the saved `worker-origin`. The managed Worker on Windows always uses
   its registered origin.
2. Preserve the effective database setting. If a global layer supplied
   it, move that winning value to the protected explicit deployment file
   or deployment environment used by the invocation. If the deployment
   file or environment already won, keep its setting in place. Remove
   every `database_url` from both global files, including overridden
   entries, before setting the version. The versioned global schema
   rejects this key at the root and in `[server]`.
3. For `client_token_sha256` and `worker_token_sha256`, follow the
   [code-only enrollment cutover](operations/upgrade-v0-0-3.md#5-start-the-server-then-clients).
   Remove both legacy keys from the converted global files. Keep the
   original files private with the matching deployment and Ledger
   [for rollback](operations/upgrade-v0-0-3.md#roll-back-deliberately).
   Move supported global Server keys such as `listen`, `health_port`,
   `tls_cert` and `tls_key` into `[server]` in the same layer.
   Then add integer `version = 1` at the root of each converted file.
   Leave `server_url` unset for a Worker that relies on its saved origin.
4. Resolve the settings again in the same context before starting the
   converted deployment. Check that the effective
   Worker origin and Server database, listener and TLS choices match.
   Verify Server startup and its migrations in isolation if needed. Record
   only `same`, `changed`, or `unverified` per invocation. Resolve
   differences before proceeding.

See [Server deployment](operations/server.md#configuration-files) for
moving the separate v0.0.1 working-directory deployment file.

### Keep credentials separate

Keep credentials out of both configuration files. Azami binds them to the
Server origin. On macOS and Linux, the Worker and CLI use a mode `0600`
file in the protected data directory. On Windows, Azami uses Credential Manager. To reuse
a credential, keep the account, data directory, and origin the same.

Use [approval-code registration](getting-started.md#register-with-a-live-approval-code)
to save a credential for the exact HTTPS origin.

`azami --json config show` reports the Node credential kind in
`result.credential_source` without exposing its value, location, or ID.
`protected_file` identifies a user-owned file. On macOS and Linux, enrollment
saves the Node credential in that file and does not use Keychain or Secret
Service. If Windows Credential Manager cannot save it, restore access in the
interactive Windows session and resume the same enrollment.

Use `azami node delete` to remove this machine's local Worker service and
saved Node credential. To revoke the registration, the Server administrator runs
`azami server node delete NODE` on the Server host.

Keep old Client credentials through cutover acceptance and rollback.
When retiring an old deployment on macOS or Linux, remove only its
`client:ORIGIN` entry in the `azami` keyring or the matching `client-*`
file under `$XDG_DATA_HOME/azami/credentials` (default
`$HOME/.local/share/azami/credentials`).

### Set a Worker display name

Full `azami setup` can set the name before enrollment or change it later.
Enter at the name prompt keeps the configured name or
accepts the OS name. `azami setup --yes` uses the OS name only when none is
configured. Follow setup's restart instruction to publish a changed name.

A Worker can publish a display name when it connects with its existing
registration. Set the name in the file selected by its `--config`. Without
that option, use `worker.toml` beside the [user settings file](#user-settings).
That default file supplies only the display name.

```toml
[worker]
display_name = "build-box"
```

Use a single line of up to 128 UTF-8 bytes without a NUL character. The
Worker reports invalid names and continues running. For an installed Worker, use the service's saved
`HOME`, `XDG_CONFIG_HOME`, and `--config` selection to find the file, then run
`azami worker restart`. For a foreground Worker, restart it with the same
`azami worker start` command and configuration. The Worker keeps its Node ID
and existing seats.

Deleting the key or file leaves the saved name in place. To remove the name,
set `display_name = ""`, restart the Worker, and confirm the seat shows only its
Node ID in `azami team show TEAM`. Anyone who can read the seat can see
its saved name while the Worker is offline. Keep secrets and internal machine
names out of the setting.

### Share the local Herdr endpoint

On macOS and Linux with the Herdr plugin enabled, start the Worker with
`azami worker start --config worker.toml` to use an explicit deployment
file. Set `[worker].provider_socket` to select a Herdr socket. Relative
paths in the file start from its directory. Relative environment paths
start from the process's working directory.

Run Member commands as the same OS user and with the same
`XDG_RUNTIME_DIR` as the Worker so they can discover its published socket.

To trace the socket, check these inputs in order for the process that
uses it.

- **Worker** — Check `AZAMI_WORKER_PROVIDER_SOCKET` in the Worker's launch
  environment, then `[worker].provider_socket` in the file passed to
  `azami worker start --config`.
- **Member command** — Check `AZAMI_WORKER_PROVIDER_SOCKET` in the Member
  session. Otherwise, the command looks for a path published by the
  running Worker in `$XDG_RUNTIME_DIR/azami-hooks/provider-socket` when
  `XDG_RUNTIME_DIR` is absolute, or in `/tmp/azami-<uid>-hooks/provider-socket`
  otherwise. Use the Worker launch environment and deployment file to
  trace that published path to its source.

If these inputs do not select a socket, check `HERDR_SOCKET_PATH` in the
same process environment, followed by `HERDR_SESSION`. The session
`default` selects the unnamed socket. A named session selects
`herdr/sessions/<name>/herdr.sock` under absolute `XDG_CONFIG_HOME` or,
otherwise, `$HOME/.config`. If the session has yet to start, the Worker
keeps the selected path and waits for it. `HERDR_CONFIG_PATH` only changes
Herdr's configuration file.

With no explicit selection, Azami prefers a listener at `herdr/herdr.sock`.
If that socket is definitively unavailable and a listener responds at
`herdr/sessions/main/herdr.sock`, Azami selects `main`. If neither is
listening, Azami keeps the unnamed path so the Worker can wait for Herdr.
For managed installation and socket changes, see the
[service selection order](worker-service.md#install-and-inspect).

### Saved PATH and Codex delivery

On macOS and Linux, `azami node add SERVER` saves the invoking terminal's
absolute PATH entries in order. It discards empty and relative entries and adds no working-directory
fallback. The service saves only allowed, non-secret environment values.
LaunchAgent and systemd Workers can find Codex and its dependencies, such as
Node.js, without reading shell profiles. Install refuses a PATH with no usable
absolute entries.

Run `azami node add SERVER` from a terminal whose PATH can run Codex. It saves
a changed PATH without stopping the Worker. Run `azami worker restart` to
apply the PATH to a running Worker. A stopped Worker uses it on its next start.
The saved socket and other service settings stay in place.

Install and status find Codex with the saved environment, working directory,
and delivery's `codex queue --help` capability check.
On these platforms, `azami --json node show` exposes `codex_executable`, `codex_delivery`,
`minimal_service_path`, and
`codex_repair_commands`. For an installed service, a null executable or an
`unavailable` status means the saved-environment check found no usable
executable. At delivery time, the Worker checks a window's
[dedicated App Server](architecture/agent-and-shell-integration.md#start-codex-with-a-dedicated-app-server)
socket before looking for an executable. For the shared route, a running
Worker reuses the queue capability while the selected native executable is
unchanged. It probes again after an update or when the executable identity
cannot be established, such as when PATH selects a launcher script. Confirm
delivery to the intended window from the registered Worker before relying on
the service.

## Repository policy

Put a repository file in one of these locations at the Git root:

- `.config/azami.toml`
- `.azami.toml`

Use only one. If both exist, `azami config show` reports the two
paths and exits with status 78. An absent file leaves the other
configuration sources in effect. Keep personal `lang` in the user file.

### Verification settings

Azami displays the repository's check settings. Your repository's tools
run checks and publish changes. See
[ADR 0014](adr/0014-keep-checks-and-shipping-outside-core.md).
The repository file declares `version = 1` and uses `[shipping.checks]`
to name its full verification entry point.

```toml
version = 1

[shipping.checks]
full_suite = "check"
```

Replace `check` with the full-suite entry point registered by your
repository. From the repository, run `azami config show` to see the
resolved `shipping.checks.full_suite` value and its source. This command
shows the policy without running any checks.
