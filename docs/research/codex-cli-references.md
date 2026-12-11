# Codex CLI implementation references

This note surveys the Rust Codex CLI and the installer and release code
that ships it. The reference is [`rust-v0.174.0`][release], at commit
[`2d42293d1d32079068f1e4ed8aa70fdbf146ec01`][commit]. All source links
are pinned to that commit. Observations come from static inspection.
No Codex binaries, installers, release jobs, or network services were
exercised. The Azami recommendations are design options.

## Authentication and credential storage

**Codex.** The CLI credential store defaults to a file. An explicit
keyring mode requires the system credential store, while Auto tries the
keyring first and falls back to the file. On Unix, the file writer creates
a private temporary file with mode `0600` on the same filesystem, syncs
it, and renames it over the previous record. The login command can read
a secret from standard input. In the runtime auth path, a nonempty
`CODEX_API_KEY` takes precedence over persisted credentials when that
input is enabled and API-key authentication is permitted.

[`codex-rs/config/src/types.rs`][config-types],
[`codex-rs/login/src/auth/storage.rs`][auth-store],
[`codex-rs/login/src/auth/manager.rs`][auth-manager],
[`codex-rs/cli/src/login.rs`][login].

**Azami — adopt the storage pattern with different defaults.** Keep
Auto as the default for client credentials. Use the keyring when
available and atomically replace a private `0600` file on Unix when
fallback is necessary. Keep the separate Worker file path and the
client and Worker token scopes defined in [ADR 0003][azami-protocol].
Pairing should work without an environment variable. Standard input
and an optional environment input serve non-interactive clients.
Keep tokens out of arguments, errors, and logs. A file-first default
would conflict with Azami's Auto policy.

## Install detection and updates

**Codex.** Package-manager installations receive an origin marker from
the JavaScript launcher. On macOS, the Rust CLI also uses executable-path
prefixes to infer Homebrew. A standalone installation is recognized by
the executable or package's location under the standalone release
directory. An unrecognized layout has no automatic update action.
The CLI maps a recognized channel to an update action, including
invoking the package manager or running the standalone installer. The
Unix installer verifies the archive digest, stages a versioned release,
checks its version, and changes the `current` symlink. The TUI refreshes
its version cache in the background after 20 hours and can disable the
startup check.

[`codex-cli/bin/codex.js`][launcher],
[`codex-rs/install-context/src/lib.rs`][install-context],
[`codex-rs/tui/src/update_action.rs`][update-action],
[`codex-rs/cli/src/main.rs`][cli],
[`scripts/install/install.sh`][installer],
[`codex-rs/tui/src/updates.rs`][updates].

**Azami — adopt channel-aware updates and verified activation.** Use the
resolved executable path and installation layout to identify Homebrew,
mise, or a managed direct installation. Treat an uncertain match as
unknown so that it cannot overwrite a managed binary. Keep the previous
selection on verification or staging failure. Preserve the 20-hour cache
and keep checks silent and off the command path in non-interactive use
and CI. For Homebrew and mise, show the package manager's update command.
For a managed direct installation, verify the checksum before switching
`current` atomically. Running the package manager from Azami, adding an
npm channel, or relying on a user-supplied channel marker would diverge
from the current update and distribution policy.

## Configuration layers and overrides

**Codex.** The loader merges ordered TOML layers and retains the source
of the winning value. System configuration is below user configuration,
trusted project configuration, and session flags. Managed sources also
participate, with precedence depending on their type. Disabled layers
remain visible for diagnostics and have no effect on effective values.
Strict validation can report an unknown key with its source location.

[`codex-rs/config/src/loader/README.md`][layer-doc],
[`codex-rs/config/src/loader/mod.rs`][loader],
[`codex-rs/config/src/state.rs`][config-state],
[`codex-rs/config/src/strict_config.rs`][strict].

**Azami — adopt per-key provenance.** Report the effective value and
its source in `azami config explain`, redacting secrets. Keep Azami's
four layers in order from system to user to project to environment and
flags. Reject unknown keys with the TOML location by default. Limit
project settings to keys the project can legitimately control.
Defer enterprise-managed layers. A generic dotted-path override would
conflict with the CLI's explicit inputs and would make precedence harder
to explain.

## Help and shell completion

**Codex.** The Rust CLI defines its command tree with Clap, then
passes that command tree to the completion generator. The completion
command writes a shell script to standard output. Separately, the Unix
standalone installer can add or update a marked PATH block in a shell
startup file.

[`codex-rs/cli/src/main.rs`][cli],
[`scripts/install/install.sh`][installer].

**Azami — adopt a shared command specification.** Generate help and
static Bash and Zsh completions from the same specification as the
parser. Check the generated surface against command behavior. Keep
completion distribution in the Homebrew formula and leave shell files
untouched by default. Interactive setup may offer a removable,
idempotent block with a default of No. Non-interactive setup edits shell
files only on explicit request. Copying the standalone installer's PATH
editing behavior would conflict with this policy. Defer live completion
until server lookup can use a short timeout and cache with a silent
empty result on failure.

`azami completion zsh|bash` is a top-level command in the administration group.

## Sandboxing and approval

**Codex.** Execution policy distinguishes allowed actions, denied
actions, and actions requiring approval. Sandbox selection is a separate
step with platform-specific backends. The app-server protocol represents
an approval as a structured request and a decision. A request can include
the command, working directory, reason, and requested permissions.

[`codex-rs/core/src/exec_policy.rs`][exec-policy],
[`codex-rs/sandboxing/src/manager.rs`][sandbox],
[`codex-rs/app-server-protocol/src/protocol/v2/item.rs`][approval].

**Azami — adopt explicit permission decisions.** Keep authorization
for Azami operations separate from isolation of commands run by an agent.
The server decides whether an operation is allowed or requires approval.
Present the action and scope to a human when required. A non-interactive
caller should receive a typed denial or approval-required result with
the next supported action. Defer a general-purpose command sandbox until
Azami owns execution that needs its own isolation. A repository setting
should have no authority to grant itself more privileges.

## Telemetry and consent

**Codex.** Product analytics, feedback, and OpenTelemetry export have
separate controls. Product analytics can be disabled and the default
depends on the client. Custom OTLP metrics are independent from that
setting. Log and trace exporters default to disabled. Prompt, agent
response, and assessment content logging default to off.

[`codex-rs/config/src/types.rs`][config-types],
[`codex-rs/core/config.schema.json`][config-schema],
[`codex-rs/app-server/src/analytics_utils.rs`][analytics].

**Azami — adopt separate controls and defer product telemetry.** Keep
the local operational ledger independent of outbound telemetry. Make
operator-configured export opt-in, with explicit destination and scope.
Keep prompts, Message bodies, and credentials out of exported telemetry
by default. Defer hosted product analytics until there's a clear purpose
and consent model. An analytics switch should describe its scope without
implying that it also disables operator-configured exporters.

## Error messages and exit codes

**Codex.** The CLI lets the argument parser handle command-line usage
errors. Fatal interactive errors go to standard error and exit with
status 1. The non-interactive runner also uses status 1 for several
failure paths. Its JSON Lines output distinguishes a failed turn from
other events, but the examined thread error payload contains a message
without a stable failure classification. A command-execution item can
carry the child process exit status separately.

[`codex-rs/cli/src/main.rs`][cli],
[`codex-rs/exec/src/lib.rs`][exec],
[`codex-rs/exec/src/exec_events.rs`][exec-events],
[`codex-rs/exec/src/event_processor_with_jsonl_output.rs`][exec-json].

**Azami — adopt distinct channels for human and machine output.** Keep
human diagnostics on standard error and return a stable enum, retry
safety, and the next supported action in JSON. Give failure categories
distinct process exit statuses, including an error applying to the
invocation itself, and keep a child's exit status as result data. For
example, an interrupted check and a completed failing check need different
retry decisions. A single status 1 and a message-only JSON error would
conflict with Azami's CLI contract.

## Release construction and publication

**Codex.** A tag starts the Rust release workflow and must agree with
the workspace version. The workflow builds for a target matrix, packages
the binaries, produces SHA-256 digests for the package archives, and
publishes assets and installer entry points to GitHub Releases. macOS
signing and notarization have separate jobs. npm publication takes
its tarballs from the GitHub release and uses OIDC trusted publishing
after the release job succeeds.

[`.github/workflows/rust-release.yml`][release-workflow],
[`.github/scripts/publish-github-release.sh`][publish-script],
[`scripts/install/install.sh`][installer].

**Azami — adopt one verified artifact set per version.** Build first for
x86-64 Linux and arm64 macOS. Use standard Rust target triples in asset
names so mise can resolve the downloads. Publish a checksum manifest
with the direct-install archives and generate the Homebrew formula in
its separate tap from those versioned assets. Verify that the tag,
binary version, manifest, and formula agree before publication. Defer
additional targets and signing infrastructure until the release process
can verify them reliably. npm publication and platform matrices beyond
the initial targets exceed the current distribution scope.

[release]: https://github.com/openai/codex/releases/tag/rust-v0.174.0
[commit]: https://github.com/openai/codex/commit/2d42293d1d32079068f1e4ed8aa70fdbf146ec01
[azami-protocol]: ../adr/0003-protocol-transport-and-auth.md
[config-types]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/config/src/types.rs
[auth-store]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/login/src/auth/storage.rs
[auth-manager]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/login/src/auth/manager.rs
[login]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/cli/src/login.rs
[launcher]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-cli/bin/codex.js
[install-context]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/install-context/src/lib.rs
[update-action]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/tui/src/update_action.rs
[cli]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/cli/src/main.rs
[installer]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/scripts/install/install.sh
[updates]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/tui/src/updates.rs
[layer-doc]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/config/src/loader/README.md
[loader]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/config/src/loader/mod.rs
[config-state]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/config/src/state.rs
[strict]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/config/src/strict_config.rs
[exec-policy]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/core/src/exec_policy.rs
[sandbox]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/sandboxing/src/manager.rs
[approval]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/app-server-protocol/src/protocol/v2/item.rs
[config-schema]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/core/config.schema.json
[analytics]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/app-server/src/analytics_utils.rs
[exec]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/exec/src/lib.rs
[exec-events]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/exec/src/exec_events.rs
[exec-json]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/codex-rs/exec/src/event_processor_with_jsonl_output.rs
[release-workflow]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/.github/workflows/rust-release.yml
[publish-script]: https://github.com/openai/codex/blob/2d42293d1d32079068f1e4ed8aa70fdbf146ec01/.github/scripts/publish-github-release.sh
