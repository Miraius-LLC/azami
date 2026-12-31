# shared-config Specification

## Purpose

Resolve shared configuration across declared layers and protect Node
credential writes on macOS. Former CLI Operator credentials remain retired
under the [Operator credential contract](../operator-credential/spec.md).

## Requirements

### Requirement: Handle a macOS Keychain save refusal

On macOS, Azami SHALL attempt to create a Worker credential in the user Keychain only after lookup reports the item absent. If creation is explicitly refused because user interaction is unavailable, Azami SHALL save the credential in the existing protected file for that origin. Other Keychain save failures SHALL report the stage and numeric OSStatus without revealing the credential. An uncertain write SHALL never cause a second save to the protected file.

#### Scenario: The session cannot authorize creating an absent item

- **WHEN** Keychain lookup reports no item and creation returns errSecInteractionNotAllowed
- **THEN** save reports the protected file as the source if writing that file succeeds
- **AND** the Node can use and remove that credential through the existing commands

#### Scenario: Lookup fails for another reason

- **WHEN** the existing item lookup fails with an error other than errSecItemNotFound
- **THEN** Azami reports the lookup stage and numeric OSStatus without attempting to create an item or write a protected file

#### Scenario: The write cannot be confirmed

- **WHEN** creation or update fails outside the explicit fallback case
- **THEN** Azami reports the stage and numeric OSStatus and leaves any existing protected file intact

#### Scenario: Replace an existing Worker item

- **WHEN** `node add` saves a replacement credential for an existing item
- **THEN** Azami looks up the item reference without requesting its saved secret and uses normal Keychain write authorization to update it

#### Scenario: Keychain denies interaction or access

- **WHEN** a Keychain save failure is returned during Node registration
- **THEN** the JSON failure identifies the stage, numeric OSStatus, and classified reason
- **AND** the terminal explains the relevant recovery, including checking the Keychain lock or login session when interaction is refused

#### Scenario: Keychain write succeeds but the replacement cannot be selected

- **WHEN** a Worker credential save writes to Keychain and a protected file already exists for that origin
- **THEN** Azami removes the protected file only if normal interactive selection returns the new credential from Keychain
- **AND** when selection cannot confirm the new value, Azami retains the protected file and reports cleanup as unconfirmed

### Requirement: Resolve settings from declared layers

For each registered setting, the resolver SHALL consider permitted layers
from lowest to highest: built-in defaults, system TOML, user TOML,
repository policy, an explicitly supplied typed Formation policy input,
registered environment variables, and explicit command options. Each
setting SHALL declare its permitted layers. System TOML SHALL use `/etc/azami/config.toml` and the user file
SHALL use XDG discovery. Personal display and server deployment follow
their scoped requirements.

#### Scenario: Select a value across layers

- **WHEN** `--lang en`, `AZAMI_LANG=ja`, and `lang = "ja"` are supplied
- **THEN** the resolved language uses the option
- **AND** without the option the environment wins, and without either override the file wins

#### Scenario: Reject an invalid operational override

- **WHEN** the highest-priority permitted source supplies an invalid operational value
- **THEN** the command reports that source and the corrective action instead of substituting a lower-priority value

### Requirement: Name and register settings explicitly

TOML keys SHALL use lower snake case per segment, registered environment
names SHALL use upper snake case prefixed with `AZAMI_`, and setting
flags SHALL use kebab case. File version metadata SHALL be file-only
and invocation-only operands SHALL be command-only. Hosts SHALL use
registered names for typed overrides, flags, and environment variables.
Unknown environment names SHALL be ignored.

#### Scenario: Read an unregistered environment variable

- **WHEN** an environment variable uses the `AZAMI_` prefix but has no registered setting
- **THEN** the resolver ignores it without creating a new setting

### Requirement: Validate against the version 1 key registry

The resolver SHALL use the [key registry](../../changes/archive/2026-12-30-add-shared-config/keys.md) for types,
defaults, sources, source identifiers, and lock applicability. Hosts
SHALL supply resolved client and delivery settings to their consumers.
The picker SHALL use registered shared keys.

#### Scenario: Validate operational defaults without a repository

- **WHEN** a client startup resolves no explicit unary deadline and a Worker resolves no explicit delivery deadline
- **THEN** the resolver supplies their registered finite defaults to the respective consumers

### Requirement: Load one cross-platform user file

The shared client resolver SHALL read `azami/config.toml` below an absolute
`XDG_CONFIG_HOME` on Linux and macOS. For an unset, empty or relative
`XDG_CONFIG_HOME`, it SHALL use `$HOME/.config`. A missing file or
unavailable home directory SHALL allow the remaining layers. An existing
file that fails to read SHALL produce an operational configuration error.

#### Scenario: Launch from a different directory on macOS

- **WHEN** a macOS Worker uses an absolute `XDG_CONFIG_HOME` and starts outside the home directory
- **THEN** its host configuration resolves the file under that directory and supplies the resolved Herdr settings through the plugin contract

#### Scenario: Run with no configuration file

- **WHEN** no explicit override or user file is present
- **THEN** defaults apply and no configuration file is created

### Requirement: Discover a single repository policy file

The resolver SHALL read only `.config/azami.toml` or `.azami.toml`
under the selected repository root. If both exist it SHALL stop and
identify both paths. If neither exists it SHALL use global defaults.
The file SHALL declare integer `version = 1` and use the user file's
located TOML validation. The resolver SHALL reject credentials,
personal settings, and unknown keys in repository policy.

#### Scenario: Resolve from a repository subdirectory

- **WHEN** a repository-aware invocation starts below the Git root and only `.config/azami.toml` exists there
- **THEN** the resolver reads that file from the Git root

#### Scenario: Reject two repository policy files

- **WHEN** both supported paths are present at the root
- **THEN** the operation stops and reports both paths without choosing either file

#### Scenario: Reject credentials in repository policy

- **WHEN** a policy file contains a credential field or a credential-bearing value
- **THEN** validation reports its position and does not expose the value

### Requirement: Resolve policy by owning section

The shared resolver SHALL parse and explain registered `language`,
`formation`, `guidance`, and `shipping` settings, including
`shipping.review` and `shipping.checks`. Unset keys inherit defaults.
Check selection is replaced as a whole.

#### Scenario: Explain a repository override

- **WHEN** a repository-aware configuration explanation reads a supported repository setting that overrides a global default
- **THEN** the repository value and its source are reported

### Requirement: Validate a supplied Formation workflow table

The configuration validator SHALL parse a version 1 Formation TOML
source supplied by its caller. If `[workflow]` is absent, it SHALL
supply no Formation policy layer. A supplied table SHALL validate
registered types and scopes and report errors at the source location.

#### Scenario: Reject a disallowed key in supplied workflow settings

- **WHEN** the caller supplies a Formation TOML source whose workflow settings contain a lock or a nested Formation reference
- **THEN** the configuration validator returns a located error and no typed layer

### Requirement: Select one verification mode

Repository check settings SHALL come from `[shipping.checks]`, which
MAY use `selector` or `rules`, but not both. The resolver SHALL ignore
`.azami/verify.toml`. The effective full suite is the resolved
`shipping.checks.full_suite` or, if unset, the repository's registered
full check entry point. If the full suite is required and
no entry point exists, verification selection SHALL return a blocker.

#### Scenario: Reject a selector and rules together

- **WHEN** the same verification section defines a selector and path rules
- **THEN** validation reports the conflicting keys and schedules neither mode

#### Scenario: Run the declared full suite

- **WHEN** verification rules do not classify one changed path and the policy declares a full suite
- **THEN** verification selection returns the declared full-suite entry point

### Requirement: Require a guaranteed Message Delivery route

The Worker SHALL deliver only through verified routes for Claude Code,
Codex, Antigravity CLI, or verified window-first initial input under
[`direct-delivery`](../direct-delivery/spec.md) and
[`window-first-seating`](../window-first-seating/spec.md). A Delivery
with no verified route SHALL stay visibly deferred and SHALL notify the
coordinator.

#### Scenario: Show a Delivery with no guaranteed route

- **WHEN** no verified Delivery route is usable for the target seat
- **THEN** the Delivery remains visibly deferred and the coordinator is notified

### Requirement: Keep configuration separate from Formation authorization

Formation authorization SHALL use the current verified caller. The
configuration resolver SHALL NOT grant Formation authority. The resulting
Event SHALL record the verified actor.

#### Scenario: Attribute a command to its verified coordinator

- **WHEN** a seated coordinator performs an authorized Team operation
- **THEN** the Event identifies that coordinator

### Requirement: Separate the three language choices

The CLI and Herdr picker SHALL resolve presentation language from the
viewer’s inputs. Repository policy
MAY set `language.communication` for Messages, Assignment bodies, and
reports, and `language.artifact` for code, comments, documentation and
commit messages. Repository policy SHALL reject a presentation
language field. Both repository values SHALL be language tags such as
`ja` or `en`. Azami SHALL preserve supplied bodies and identifiers.

#### Scenario: Use two presentations with the same repository policy

- **WHEN** two users select different presentation languages for the same repository
- **THEN** their interfaces use their respective language preferences
- **AND** the Formation applies the same repository communication and artifact rules for both

### Requirement: Validate a versioned TOML schema

A shared user file SHALL declare integer `version = 1` and MAY provide
string `lang`, credential-free `server_url`, and a `[server]` table with `listen`, `health_port`,
`tls_cert`, and `tls_key`. The table SHALL affect only the server's
user layer. Existing server deployment precedence SHALL be preserved.
A valid unversioned server-only file SHALL remain readable by the
server and contribute no client settings.
Neither reader SHALL rewrite the file.

#### Scenario: Read the legacy server allowlist

- **WHEN** the existing unversioned user file uses only the legacy keys `listen`, `health_port`, `tls_cert`, `tls_key`, `database_url`, `client_token_sha256`, and `worker_token_sha256` with valid legacy types
- **THEN** the server accepts those fields under its existing deployment contract
- **AND** the shared client resolver imports no values from that file and the server exposes none of the credential-bearing values through explain

#### Scenario: Share a versioned user file with the server

- **WHEN** a version 1 file sets root `lang` and `[server].health_port`
- **THEN** clients use `lang` and the server uses the configured health port at user-layer precedence
- **AND** neither consumes the other profile's values

#### Scenario: Keep an existing server-only user file readable

- **WHEN** an unversioned user file contains only valid legacy server settings
- **THEN** the server preserves those settings and the client continues with the other layers

### Requirement: Accept known global policy sections in user TOML

Version 1 system and user TOML MAY declare `[language]`, `[formation]`,
`[guidance]`, `[shipping]`, and `[shipping.checks]`. Only user TOML may
declare local `[policy]`. These sections SHALL use
their registered workflow keys as defaults and remain subject to strict
unknown-key validation. Repository-relative references SHALL resolve
against the selected Git root.

#### Scenario: Use a shared file with a verification default

- **WHEN** version 1 user TOML declares a valid `[shipping.checks]` default
- **THEN** the resolver accepts it and the repository can replace the selection as a whole

### Requirement: Select deployment settings independently of repository policy

In v0.0.2 the server SHALL select an additional deployment file only
through `--config` or `AZAMI_CONFIG`, with the option taking precedence.
An explicitly selected file SHALL exist. The server SHALL NOT read
`.azami/config.toml` implicitly. Repository policy files SHALL NOT serve
as deployment files or change listener, storage, or container `PORT`
behavior.

#### Scenario: Upgrade from working-directory deployment settings

- **WHEN** a server previously relied on `.azami/config.toml` and v0.0.2 starts without either explicit selector
- **THEN** the server resolves from the remaining deployment layers
- **AND** moving the file outside the repository and passing its path explicitly restores the deployment input

### Requirement: Diagnose invalid shared configuration

The operational parser SHALL reject malformed TOML, duplicate entries,
unknown keys or tables, wrong types, and missing or unsupported versions.
A file with a version or a client setting SHALL use the versioned schema.
Diagnostics SHALL report the file and one-based line and column without
echoing file excerpts. A missing version SHALL point to the start of the
file.

#### Scenario: Diagnose an unknown key under an override

- **WHEN** a version 1 file contains a misspelled setting, even if an option would override that setting
- **THEN** operational validation reports the location of the misspelling and instructs the caller to correct the file

#### Scenario: Report a future schema version

- **WHEN** valid TOML declares an unsupported integer version
- **THEN** the resolver reports the version field position before checking the version 1 keys

### Requirement: Resolve presentation language without blocking help

CLI and picker clients SHALL use the first nonempty preference from
`--lang`, `AZAMI_LANG`, user `lang`, and OS preferences, then English.
With no explicit preference, an invalid or unreadable user file SHALL
select English for display. Operational commands SHALL retain strict
validation.

#### Scenario: Print help with invalid configuration

- **WHEN** no explicit language preference is supplied and the user file cannot be parsed
- **THEN** help and version output use English on standard output and exit successfully
- **AND** a command that requires operational configuration still reports the file error

### Requirement: Normalize the winning presentation language

The supported presentation languages SHALL be `en` and `ja`. The
resolver SHALL normalize preferences to their primary language subtag.
An unsupported explicit preference SHALL select English. In ordered OS preferences, skip unsupported values, `C`, and `POSIX`.

#### Scenario: Normalize a Japanese locale

- **WHEN** the winning preference is `ja_JP.UTF-8` or `ja-JP`
- **THEN** the selected presentation language is `ja`

#### Scenario: Fall back from an unsupported explicit preference

- **WHEN** the highest-priority explicit preference is `fr-FR` and a lower source selects Japanese
- **THEN** the selected presentation language is English

### Requirement: Resolve settings for each deployment process

For server-side workflow policy, the explicit deployment file SHALL
provide the server defaults for `shipping.automatic` and
`shipping.checks`, above system defaults and below repository policy.
The server SHALL NOT use a remote user's local settings as these
defaults. Deployment-only keys SHALL be read only by their designated
server or Worker and carry deployment provenance.

#### Scenario: Explain a server deployment default

- **WHEN** the server deployment file supplies `shipping.checks.full_suite` and the repository does not replace its check selection
- **THEN** the shared resolver selects that full suite and its provenance identifies the deployment input

#### Scenario: Reject an invalid Worker reconnect range

- **WHEN** the Worker initial reconnect delay exceeds its configured maximum
- **THEN** the Worker reports invalid configuration before starting reconnect attempts

#### Scenario: Reject a heartbeat interval incompatible with the lease

- **WHEN** a Worker declares its effective heartbeat interval during connection setup
- **THEN** the server compares that interval with its configured lease timeout before accepting the registration
- **AND** an interval equal to or greater than the lease timeout fails setup without a ready Worker stream

### Requirement: Keep credentials out of shared configuration

The versioned shared TOML schema and the command-line setting registry
SHALL reject credential fields. Commands SHALL obtain credentials through designated environment
or standard-input sources or through protected storage as permitted by
the Client or Worker profile. Outputs SHALL omit
secret values and excerpts that may contain them.

#### Scenario: Reject a token in shared TOML

- **WHEN** user TOML contains a token field
- **THEN** validation reports its position and points to code enrollment
- **AND** diagnostics, logs, and configuration output omit its value

### Requirement: Store enrolled credentials separately

The resolver SHALL select protected, enrolled credentials by origin and
scope. Non-interactive Client commands SHALL use the same saved
credential selection as interactive commands. The keyring and protected
file fallback SHALL follow the local operating system and credential
scope. Where owner-only files are used, writes SHALL be atomic with
mode `0600` in an owner-only directory.

#### Scenario: Enroll a Worker and restart it

- **WHEN** enrollment succeeds for a Worker and it restarts for the same server origin
- **THEN** the resolver uses the stored Worker credential
- **AND** a different origin or Client scope does not reuse the credential

#### Scenario: Use the enrolled origin for a Member operation

- **GIVEN** a Worker has enrolled and saved its server origin on this Node
- **WHEN** a Member operation has no configured server URL
- **THEN** the operation uses the saved origin for the Worker exchange and the resulting Member client
- **AND** a configured server URL takes precedence without reusing the credential of a different origin

#### Scenario: Reject unsupported Worker endpoint arguments

- **WHEN** a Worker enrollment, recovery, or revocation command receives an endpoint rejected by the shared client
- **THEN** it reports the endpoint rejection before reading credentials or contacting the server
- **AND** normalizing the input does not make a rejected spelling acceptable

#### Scenario: Reject invalid Worker timing before obtaining credentials

- **WHEN** Worker startup or enrollment selects a deployment with a reconnect initial delay greater than its maximum delay
- **THEN** the command reports invalid configuration before obtaining or saving credentials

#### Scenario: Persist a credential without a session keyring

- **WHEN** enrollment succeeds on a headless host without a session keyring
- **THEN** the protected file uses the default data directory from `XDG_DATA_HOME` or the user's home directory
- **AND** enrollment requires no credential path option

#### Scenario: Reject an unsafe credential file

- **WHEN** a credential file is a symbolic link, has the wrong owner, or grants group or other access
- **THEN** the resolver rejects it before reading its contents and reports how to recover

#### Scenario: Reject enrollment without replacing a credential

- **WHEN** a new enrollment request fails
- **THEN** the previous saved credential remains available for its original origin and scope

### Requirement: Explain shared values and their origins

`azami config show` SHALL show each effective public setting with
its source kind and available identifier. Identifiers SHALL name the
registered input or the file and key. JSON SHALL expose stable keys
and source kinds `option`, `environment`, `file`, `repository`,
`formation`, `default`, `global`, `server`, and `lock`.
Explain SHALL include policy in a repository context.
#### Scenario: Explain an environment override

- **WHEN** `AZAMI_LANG=ja` overrides `lang = "en"` and the user runs `azami config show --json`
- **THEN** the result reports `lang` as `ja`, with source kind `environment` and identifier `AZAMI_LANG`
- **AND** it emits no credentials

#### Scenario: Explain a typed invocation override

- **WHEN** a host supplies the registered `shipping.automatic` invocation input and the unlocked override takes effect
- **THEN** explain reports source kind `option` and identifier `shipping.automatic`

#### Scenario: Explain the default language

- **WHEN** a caller uses the language default
- **THEN** explain identifies the OS preference or English fallback where applicable

### Requirement: Report global, server, and lock provenance

Explain SHALL identify global workflow defaults by system or user file,
supplied deployment policy by its deployment source, and lock declarations
by their deployment or local user source. Lock metadata SHALL preserve the
winning value's origin. Explain MAY report the selected Worker credential
source kind. It SHALL omit credential values, storage locations, and
credential identifiers.

#### Scenario: Explain a saved credential without exposing it

- **WHEN** a Worker credential for the configured server origin uses the protected file and the user runs `azami config show --json`
- **THEN** the result reports `credential_source` as `protected_file`
- **AND** it does not report the token, its storage path, or its credential identifier

#### Scenario: Explain declared lock metadata separately

- **WHEN** the shared resolver receives deployment defaults and a declaration locking check selection
- **THEN** its explanation keeps the winning setting's origin separate from the lock declaration's origin

### Requirement: Report failures without partial output

A failure SHALL use the [CLI classification](../cli-failures/spec.md)
and report an actionable next command on standard error. Unsuccessful resolution
SHALL emit no partial configuration to standard output.

#### Scenario: Explain an invalid file

- **WHEN** `azami config show` encounters a malformed file
- **THEN** it reports the source and position and directs the user to correct the file and rerun `azami config show`
