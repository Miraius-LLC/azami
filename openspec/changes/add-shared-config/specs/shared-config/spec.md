# Shared configuration

## Purpose

Resolve typed client settings consistently for the CLI, Worker, and Herdr
integration and make each public effective value traceable to its source.

## ADDED Requirements

### Requirement: Resolve settings from declared layers

For each registered setting, the resolver SHALL consider permitted layers
from lowest to highest: built-in defaults, system TOML, user TOML,
repository policy, Formation policy, registered environment variables,
and explicit command options. Each setting SHALL declare its permitted
layers. System TOML SHALL use `/etc/azami/config.toml` and the user file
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

The resolver SHALL use the [key registry](../../keys.md) for types,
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

Workflow settings SHALL follow the shared layer order and use only
explicitly registered environment variables or options. Version 1 SHALL register
`language`, `formation`, `guidance`, `shipping`, `shipping.review`, and
`shipping.checks` sections with their owning features. Unset keys SHALL
inherit defaults. Verification selection SHALL be replaced as a whole.
Policy SHALL preserve existing execution and integration gates.

#### Scenario: Override a global default

- **WHEN** server defaults permit automatic shipping and a repository sets `shipping.automatic = false`
- **THEN** the coordinator accepts candidates individually and explain shows the repository file as the source

#### Scenario: Apply Formation and invocation overrides

- **WHEN** the Formation selects a verification policy more specific than the repository default and the invocation supplies an unlocked override
- **THEN** the invocation wins, and omitting that override uses the Formation policy before the repository or global default

#### Scenario: Evaluate mixed change types

- **WHEN** a candidate includes a change type requiring review or a change that the repository cannot classify
- **THEN** any classified review-required change keeps that requirement
- **AND** an unclassified change requires independent review and is referred to the coordinator as a policy exception

#### Scenario: Fall back to all checks

- **WHEN** no selection applies or one changed path cannot be classified
- **THEN** verification runs the effective full suite identified by the verification policy

### Requirement: Select one verification mode

Repository check settings SHALL come from `[shipping.checks]`, which
MAY use `selector` or `rules`, but not both. The resolver SHALL ignore
`.azami/verify.toml`. The effective full suite is the resolved
`shipping.checks.full_suite` or, if unset, the repository's registered
full check entry point. If the full suite is required and
no entry point exists, verification SHALL stop.

#### Scenario: Reject a selector and rules together

- **WHEN** the same verification section defines a selector and path rules
- **THEN** validation reports the conflicting keys and schedules neither mode

#### Scenario: Run the declared full suite

- **WHEN** verification rules do not classify one changed path and the policy declares a full suite
- **THEN** verification runs the declared full suite

### Requirement: Constrain permission-sensitive overrides

Server deployment and local user settings MAY declare `policy.locked_keys`.
A server deployment lock SHALL constrain server policy.
A local user lock SHALL constrain only that user's CLI and picker actions.
Version 1 SHALL support locking `shipping.automatic`,
`shipping.review.required_by_change_type`, and `shipping.checks`.
A review lock SHALL preserve the repository result without introducing a
review policy in the lock source.

#### Scenario: Keep local locks local

- **WHEN** automatic acceptance is available after v0.0.2 and a user locks it off locally while server policy permits it
- **THEN** the user's CLI and picker actions remain constrained
- **AND** the server's automatic acceptance policy is unaffected

#### Scenario: Reject a conflicting automatic acceptance setting

- **WHEN** a server deployment locks `shipping.automatic` off and repository policy tries to enable it
- **THEN** the resolver rejects the conflicting configuration

### Requirement: Reject weaker review or check requirements

A higher layer SHALL NOT omit a locked required check or replace a
locked full suite with selected checks. It MAY add stricter check
requirements. The resolver SHALL reject a replacement selector when it
cannot establish that locked check requirements are retained.

#### Scenario: Try to weaken verification

- **WHEN** a Formation attempts to omit a locked check
- **THEN** the resolver identifies the locked setting and rejects the override

### Requirement: Apply repository review policy without a waiver

Only the repository policy at the candidate's integration base SHALL
classify review requirements by change type.
`shipping.review.required_by_change_type` SHALL be rejected in system,
user, server deployment, Formation, environment, and option inputs.
A coordinator declaration SHALL NOT waive review.
Unclassified changes SHALL require independent review and SHALL be
referred to the coordinator as policy exceptions.

#### Scenario: Reject a review waiver from the invocation

- **WHEN** repository policy requires review for a change type and an invocation tries to waive it
- **THEN** the repository requirement remains in force

### Requirement: Apply the candidate acceptance mode

In v0.0.2, the coordinator SHALL decide whether to accept each
eligible Candidate. Formation records the acceptance and hands the
Candidate to the Shipper Role. Merge and push remain manual.
Automatic acceptance under `shipping.automatic` follows after v0.0.2.
In v0.0.2, configuration explain can report the resolved value and its
origin. The value does not activate automatic acceptance.

#### Scenario: Accept and hand off an eligible candidate

- **WHEN** a Candidate satisfies the applicable repository requirements and the coordinator accepts it in v0.0.2
- **THEN** Formation records `candidate_accepted` and hands the candidate to the shipper Role
- **AND** merge and push are left to the manual integration workflow

### Requirement: Require a guaranteed Message Delivery route

The Worker SHALL support verified native routes for Claude Code and
Codex. The guarded host route through Herdr is deferred until after
v0.0.2 and SHALL require a host-enforced expected-session precondition.
A Message with no guaranteed route SHALL stay visibly deferred and SHALL
notify the coordinator.

#### Scenario: Show a Delivery with no guaranteed route

- **WHEN** no verified native route is usable in v0.0.2
- **THEN** the Delivery remains visibly deferred and the coordinator is notified

### Requirement: Keep configuration separate from Formation authorization

The authorized operator of a Run and its current coordinator Member
SHALL be able to perform seating, Run start, and Run end. The operator
uses their Client credential. The Member uses a short-lived Member token
issued by the server after the Worker verifies the pane-to-session
binding locally. The resulting Event SHALL record the acting identity
and kind.

#### Scenario: Distinguish an operator action from a Member action

- **WHEN** a Run starts through the operator's CLI and the coordinator Member later ends it using a verified Member token
- **THEN** the start Event identifies the operator and the end Event identifies the Member

### Requirement: Separate the three language choices

The CLI and Herdr picker SHALL resolve presentation language from the
viewer's inputs in v0.0.2. Browser fallback follows after v0.0.2. Repository policy
MAY set `language.communication` for Messages, Assignment bodies, and
reports, and `language.artifact` for code, comments, documentation and
commit messages. Repository policy SHALL reject a presentation
language field. Both repository values SHALL be language tags such as
`ja` or `en`. Azami SHALL preserve supplied bodies and identifiers.

#### Scenario: Use two presentations with the same repository policy

- **WHEN** two users select different presentation languages for the same repository
- **THEN** their interfaces use their respective language preferences
- **AND** the Formation applies the same repository communication and artifact rules for both

### Requirement: Load a referenced Formation definition

Repository policy MAY set `formation.definition` to a Formation TOML
file relative to the Git root. An explicit Formation selection SHALL
take precedence. The host SHALL validate the referenced definition and
save the resolved policy and source revision for the Run. It SHALL send
any optional Formation workflow table to the shared resolver for
validation before creating the Run.

#### Scenario: Use a repository Formation from a subdirectory

- **WHEN** the selected repository's policy sets `formation.definition` and the invocation does not select another definition
- **THEN** the host loads that definition from the Git root and applies its registered overrides

### Requirement: Deliver scoped guidance to Members

Policy MAY provide repository-relative Markdown references for common
seating guidance, rules for every Assignment, and guidance keyed by Role
ID. The host SHALL deliver common then Role guidance on seating, and
attach the common rules to every Assignment without modifying its body.
The host SHALL reject invalid Role IDs and references outside the selected
repository. References SHALL resolve to regular files without following
symbolic links.

#### Scenario: Seat a Member and issue an Assignment

- **WHEN** a Member takes a Role with its own guidance and the Formation issues an Assignment
- **THEN** the Member receives common and matching Role guidance on seating
- **AND** the Assignment includes the common rules and retains its original body

#### Scenario: Reject an external guidance path

- **WHEN** a guidance reference is absolute or escapes the repository
- **THEN** validation reports the offending field and reads no external content

### Requirement: Pin policy for candidate decisions

The shipping workflow SHALL evaluate repository policy at the candidate's
fixed integration base and record that revision and file path with the
candidate evidence. Candidate changes SHALL NOT affect their own policy
evaluation.

#### Scenario: Evaluate a candidate that edits repository policy

- **WHEN** a candidate changes a review rule or enables automatic shipping
- **THEN** the current candidate is evaluated with the policy at its fixed integration base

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
validation. The later Web UI SHALL use the viewer's explicit preference,
ordered browser languages, then English.

#### Scenario: Print help with invalid configuration

- **WHEN** no explicit language preference is supplied and the user file cannot be parsed
- **THEN** help and version output use English on standard output and exit successfully
- **AND** a command that requires operational configuration still reports the file error

#### Scenario: Use a Web UI viewer's preferred language

- **WHEN** the localized Web UI is available after v0.0.2, a viewer has no explicit preference, and the browser prefers an unsupported language followed by `ja-JP`
- **THEN** the Web UI selects Japanese independently of the server locale and repository policy

### Requirement: Normalize the winning presentation language

The supported presentation languages SHALL be `en` and `ja`. The
resolver SHALL normalize preferences to their primary language subtag.
An unsupported explicit preference SHALL select English. In ordered OS
or browser preferences, skip unsupported values, `C`, and `POSIX`.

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
- **THEN** the server resolves that full suite and explain identifies its deployment source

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
- **THEN** validation reports its position and suggests a designated secret input
- **AND** diagnostics, logs, and configuration output omit its value

### Requirement: Store enrolled credentials separately

The resolver SHALL expose scoped redacting credentials to the client.
The Client profile SHALL prefer explicitly requested standard input over
`AZAMI_TOKEN`. Interactive Clients MAY fall back to protected storage.
The protected store SHALL use the keyring for Clients when available.
The fallback, and the Worker store, SHALL use a separate owner-only
file written atomically with mode `0600` in an owner-only directory.
The store SHALL bind the credential to its server origin and scope.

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

- **WHEN** a Worker enrollment, pairing, or revocation command receives an endpoint rejected by the shared client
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

`azami config explain` SHALL show each effective public setting with
its source kind and available identifier. Identifiers SHALL name the
registered input or the file and key. JSON SHALL expose stable keys
and source kinds `option`, `environment`, `file`, `repository`,
`formation`, `default`, `global`, `server`, and `lock`.
Explain SHALL include policy in a repository context.
#### Scenario: Explain an environment override

- **WHEN** `AZAMI_LANG=ja` overrides `lang = "en"` and the user runs `azami config explain --json`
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
server deployment values by their selected deployment file, and locked
keys by their enforcing deployment or local user source. Lock metadata SHALL preserve the
winning value's origin. Explain MAY report the selected Client credential
source kind. It SHALL omit credential values, storage locations, and
credential identifiers.

#### Scenario: Explain a saved credential without exposing it

- **WHEN** a Client credential for the configured server origin uses the protected file and the user runs `azami config explain --json`
- **THEN** the result reports `credential_source` as `protected_file`
- **AND** it does not report the token, its storage path, or its credential identifier

#### Scenario: Explain a locked repository check setting

- **WHEN** server deployment requires the full suite and locks the check selection
- **THEN** explain shows the winning deployment value and the server lock as separate provenance entries

### Requirement: Report failures without partial output

A failure SHALL use the [CLI classification](../cli-failures/spec.md)
and report an actionable next command on standard error. Unsuccessful resolution
SHALL emit no partial configuration to standard output.

#### Scenario: Explain an invalid file

- **WHEN** `azami config explain` encounters a malformed file
- **THEN** it reports the source and position and directs the user to correct the file and rerun `azami config explain`
