# Configuration files

The server reads shared global settings and an explicitly selected
[deployment file](operations/server.md#configuration-files). The
[shared configuration requirements](../openspec/changes/add-shared-config/specs/shared-config/spec.md)
define the layers and their precedence.

## User settings

On Linux and macOS, the user file is `$XDG_CONFIG_HOME/azami/config.toml`
when `XDG_CONFIG_HOME` is absolute. If it is unset, empty, or relative,
azami uses `$HOME/.config/azami/config.toml`. The server also reads
`/etc/azami/config.toml` before the user file.

A shared file declares the integer `version = 1` at the root. This
example combines a presentation preference and loopback listener settings:

```toml
version = 1
lang = "ja"

[server]
listen = "127.0.0.1:7420"
health_port = 7421
```

The server uses `[server]`. The presentation language preference
`lang` belongs in the user file, and its CLI and picker integration is
planned. To supply API connection settings to a client that uses the
shared resolver, set
`server_url` to a credential-free HTTP or HTTPS origin. The
[key registry](../openspec/changes/add-shared-config/keys.md) lists
the keys each layer accepts. For invalid shared TOML, correct the version,
key, or value at the reported file position.

### Migrate an unversioned server-only user file

The server still accepts the unversioned format. To share the file with
client settings:

1. Preserve the existing settings. Move `listen`, `health_port`,
   `tls_cert`, and `tls_key` into `[server]`.
2. Move any `database_url`, `client_token_sha256`, or
   `worker_token_sha256` into a protected deployment file or supply the
   server environment variables `AZAMI_DATABASE_URL`,
   `AZAMI_CLIENT_TOKEN_SHA256`, and `AZAMI_WORKER_TOKEN_SHA256` as
   applicable. Keep credential values out of shared files and
   repository policy.
3. Add `version = 1` and any supported user settings at the root,
   before `[server]`.
4. If you created a deployment file, select it with `--config` or
   `AZAMI_CONFIG` for startup and migration. Use the same settings
   to [check server readiness](operations/server.md#database-and-startup).

See [Server deployment](operations/server.md#configuration-files) for
moving the separate v0.0.1 working-directory deployment file.

## Repository policy

[ADR 0008](adr/0008-separate-formation-from-integration.md#candidate-acceptance-and-roles)
defines how Formation and integration use repository policy. The shared
loader looks for the file at the selected Git root in either
`.config/azami.toml` or `.azami.toml`. Keep exactly one of these paths
when configuring a repository. If both exist, the loader reports both
paths and stops policy resolution. An absent file leaves the remaining
configuration sources in effect.

The file declares `version = 1` and can hold versioned workflow
settings, such as the communication and artifact language for a Run.
Presentation language preferences remain personal. Server startup and
migration use their deployment settings without loading repository policy.

### Verification settings

The checks section referred to by ADR 0008 is `[shipping.checks]`.
The policy can select a registered `selector` or provide `rules`
that map changed paths to checks. Choose one. Set `full_suite` to
specify a full verification entry point for missing selection or
unclassified paths:

```toml
version = 1

[shipping.checks]
selector = "select-checks"
full_suite = "full-checks"
```

The identifiers above illustrate the schema. Use entry points registered
by the repository. If a full suite is required and the policy omits
`full_suite`, use the repository's registered full suite. In the planned workflow, verification
preflight stops if neither provides a full-suite entry point. See
[check selection and execution](architecture/nodes-and-checks.md#how-checks-are-selected-and-run)
for the workflow design.
