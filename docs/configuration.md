# Configuration files

Command examples use v0.0.3. For v0.0.2, use the
[versioned configuration guide](https://github.com/Miraius-LLC/azami/blob/v0.0.2/docs/configuration.md).

Use the user file for personal settings and the repository file for
settings shared with contributors. Run `azami config explain` to see
which settings the CLI resolved and where they came from.

## User settings

On Linux and macOS, save the user file at
`$XDG_CONFIG_HOME/azami/config.toml` when `XDG_CONFIG_HOME` is an
absolute path. Otherwise, use `$HOME/.config/azami/config.toml`. Create
the parent directory if needed. The CLI and server read the system file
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
azami config explain
azami config explain --json
```

The CLI displays the selected value and its source. For the example,
`lang` comes from the user file unless a higher-priority input, such as
`AZAMI_LANG`, overrides it. The JSON form places settings under
`result.settings`. The command resolves local CLI settings and repository
policy without contacting the server. To trace a Worker or Member
provider socket, follow [the Herdr endpoint lookup](#share-the-local-herdr-endpoint).

Set the client origin with `server_url` in the user or system file.
`AZAMI_SERVER_URL` overrides both files. Use an HTTPS origin or an HTTP
origin with a loopback IP literal such as `127.0.0.1` or `[::1]`. Plain HTTP
with `localhost` is rejected. A trailing slash is allowed. Omit user
credentials, paths beyond the root slash, queries, and fragments. An
explicit port must be in the range 1–65535. The
[key registry](../openspec/changes/add-shared-config/keys.md) lists which
keys each layer accepts. If a shared file is invalid, correct the version,
key, or value at the reported position and rerun `azami config explain`.

### Set the client unary deadline

Use `[client].unary_deadline_ms` in the user or system file to set one
deadline for unary calls. Give it a positive duration in milliseconds.
When the setting is omitted, calls eligible for replay use 30 seconds
and other calls use 10 seconds. The deadline covers the handshake and
any backoff, retry, or Report credential refresh for that call.
`azami config explain` shows the configured value or the 30-second
default for replayable calls. The Server uses a separate budget for
[startup migrations](operations/server.md#startup-migrations).

### Migrate unversioned global TOML

Earlier builds can read server-only settings without a version in the
system or user file. Migrate these files with an account authorized to
read and update them. When changing a shared system file, include every
affected invocation.

```toml
listen = "127.0.0.1:7420"
health_port = 7421
```

To use the same file for personal and server settings:

1. Move any `listen`, `health_port`, `tls_cert`, `tls_key`, and `tls_ca` entries
   into `[server]`, preserving their values.
2. Move any `database_url`, `client_token_sha256`, and
   `worker_token_sha256` entries to a protected deployment file or use
   the corresponding server environment variables `AZAMI_DATABASE_URL`,
   `AZAMI_CLIENT_TOKEN_SHA256`, and `AZAMI_WORKER_TOKEN_SHA256`.
3. Add `version = 1` at the root. Add personal settings there as needed,
   following the versioned example above.
4. If you moved settings to a deployment file, select it with `--config`
   or `AZAMI_CONFIG` for server startup and migration. Keep the same
   settings when [checking server readiness](operations/server.md#check-readiness).

See [Server deployment](operations/server.md#configuration-files) for
moving the separate v0.0.1 working-directory deployment file.

### Keep credentials separate

Keep Client and Worker token values out of both configuration files.
On Windows, approval-code enrollment stores Client and Worker credentials
in Windows Credential Manager. The Worker keeps its saved origin and private
CA trust under protected LocalAppData. See the
[Windows Worker walkthrough](architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).

On macOS and Linux, configured Operator commands can use the login Keychain
or Secret Service, respectively. On those systems, Workers use owner-only
files, independent of a desktop session.
A Client without a usable keyring can use an existing owner-only
file for the configured origin. These files are under
`$XDG_DATA_HOME/azami/credentials` when `XDG_DATA_HOME` is absolute,
or `$HOME/.local/share/azami/credentials` otherwise. There is no
credential path to configure. The protected store binds saved credentials
to the server origin and the Client or Worker scope.

When the CLI can select a credential for the configured server, the JSON
explanation reports its kind in `result.credential_source`. For example,
`environment` indicates a Client credential supplied by `AZAMI_TOKEN`.
The explanation omits the token, storage path, and credential identifier.
It only checks saved credentials when standard input is a TTY.
On headless Linux, `protected_file` confirms the Client selected an
existing protected file.

On Linux or macOS, run `azami operator save` from the Operator's own account
and enter the token at the hidden prompt. This saves locally for the effective
`server_url`. The next Operator request checks whether the server accepts
the token. For example, run `azami team list --operator` directly in a
terminal without setting `AZAMI_TOKEN`. Saved tokens are selected only when
standard input is a TTY. Non-interactive agents, including agents running
under the same OS account, cannot use the saved token through a command
with redirected standard input. A process with access to the account
may be able to allocate its own TTY or access the store directly.
Use separate OS accounts when those processes must be isolated.

If save reports that it used the protected file, an older keyring entry
may take precedence when keyring access returns. Run `azami operator save`
again with keyring access to replace that entry. Azami removes an existing
protected file only when the usual credential lookup returns the newly
saved value from the keyring. If cleanup is unconfirmed, check keyring
access and the local credential directory before repeating the save.

On macOS, save failures report the Keychain operation and OSStatus. With
`--json`, the `keychain` field contains `stage`, `os_status`, and `reason`.
For an interaction refusal, check whether the default Keychain is locked
and retry from a terminal in the logged-in macOS session. For a permission
refusal, check that the Keychain is writable and that the Azami process
has permission to save the item.

On Linux or macOS, run `azami operator forget` for the same server origin to
remove its saved Client token. The command reports the outcome for each store. If keyring
removal cannot be confirmed, run it again from a session with access to
that keyring. An unknown protected file location also reports unconfirmed.
Check `HOME` or an absolute `XDG_DATA_HOME` before retrying. An explicit `AZAMI_TOKEN` still takes
precedence and must be unset separately. Forgetting a token does not revoke
it on the server.

Config explanation and explicit token use leave saved files unchanged.
An Operator can enroll their own Client credential with `azami login SERVER`
on a compatible HTTPS Server. A Worker saves a separate credential through
`azami worker join SERVER --code` and uses the same account and data
directory on restart. See the [Server enrollment procedure](operations/server.md#connect-a-worker-on-another-machine)
and [legacy pairing](conventions/cli.md#legacy-worker-pairing) for the one-time
stdin input used by `azami worker join SERVER` without `--code`.

On Linux, Secret Service can match a same-named entry in another collection, and saving can report an unconfirmed result if there is no default collection.
Use an explicit Client token via `AZAMI_TOKEN` if either limitation blocks access.

### Set a Worker display name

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
Node ID in `azami team show --team TEAM`. Anyone who can read the seat can see
its saved name while the Worker is offline. Keep secrets and internal machine
names out of the setting.

### Share the local Herdr endpoint

Start the Worker with `azami worker start --config worker.toml` to use an
explicit deployment file. Set `provider_socket` in its `[worker]` table
to select a Herdr socket. Relative paths in the file start from its
directory. Relative environment paths start from the process's working
directory.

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
Setup and worker install verify the selected endpoint with a read-only
Herdr request.

### Saved PATH and Codex delivery

`azami worker install` saves the invoking terminal's absolute PATH entries
in order. It discards empty and relative entries and adds no working-directory
fallback. The service saves only allowed, non-secret environment values.
LaunchAgent and systemd Workers can find Codex and its dependencies, such as
Node.js, without reading shell profiles. Install refuses a PATH with no usable
absolute entries.

Run `azami worker install` from a terminal whose PATH can run Codex. It saves
a changed PATH without stopping the Worker. Run `azami worker restart` to
apply the PATH to a running Worker. A stopped Worker uses it on its next start.
The saved socket and other service settings stay in place.

Install and status find Codex with the saved environment, working directory,
and delivery's `codex queue --help` capability check. JSON exposes
`codex_executable`, `codex_delivery`, `minimal_service_path`, and
`codex_repair_commands`. For an installed service, a null executable or an
`unavailable` status means the saved-environment check found no usable
executable. At delivery time, the Worker checks a window's
[dedicated App Server](architecture/agent-and-shell-integration.md#start-codex-with-a-dedicated-app-server)
socket before looking for an executable. Confirm delivery to the intended
window from the registered Worker before relying on the service.

## Repository policy

Put a repository file in one of these locations at the Git root:

- `.config/azami.toml`
- `.azami.toml`

Use only one. If both exist, `azami config explain` reports the two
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
repository. From the repository, run `azami config explain` to see the
resolved `shipping.checks.full_suite` value and its source. This command
shows the policy without running any checks.
