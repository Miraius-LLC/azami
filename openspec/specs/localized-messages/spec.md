# localized-messages Specification

## Purpose

Render messages in English and Japanese on Azami clients while preserving
stable data for scripts and shared servers.

## Requirements

### Requirement: Localize human-readable CLI messages

The CLI SHALL render its Azami-authored messages in English or Japanese
with the shared catalog. It SHALL preserve user-supplied text, protocol
identifiers, and command syntax.

#### Scenario: Use the CLI in Japanese

- **WHEN** the CLI resolves its presentation language to Japanese
- **THEN** localized help and supported terminal diagnostics use Japanese
- **AND** user content and command syntax retain their original values

### Requirement: Localize CLI help before parsing the command

The CLI SHALL accept `--lang` as a leading root option and use the
selected language for help headings, command and option descriptions,
and usage examples. Help SHALL preserve command and
option names and generated invocation syntax.

#### Scenario: Select a language for subcommand help

- **WHEN** a user runs `azami --lang ja server --help`
- **THEN** the help text uses Japanese and exits successfully
- **AND** the displayed command and option spellings are the same as in English

#### Scenario: Reject a language flag after the subcommand

- **WHEN** a user runs `azami server --lang ja`
- **THEN** the CLI rejects the misplaced option as a usage error through the standard CLI failure contract
- **AND** the flag does not override the presentation language

### Requirement: Resolve the presentation language with client precedence

CLI and picker clients SHALL select the first nonempty value from `--lang`,
`AZAMI_LANG`, and the user display preference supplied by `azami-config`, in
that order. Supported presentation languages SHALL be `en` and `ja`. If lookup
completes without an explicit value, the client SHALL choose the first
supported locale in the OS preference list, then fall back to English.

#### Scenario: Override the environment and user configuration

- **WHEN** a command supplies `--lang en`, while `AZAMI_LANG` and the user config select Japanese
- **THEN** the command renders English
- **AND** omitting the flag gives `AZAMI_LANG` precedence over the user config
- **AND** omitting both the flag and `AZAMI_LANG` gives the user config precedence over the OS locale

#### Scenario: Fall through blank explicit values

- **WHEN** a caller supplies `--lang=` and `AZAMI_LANG` contains only whitespace
- **THEN** the client treats both values as absent and continues with the configured display preference
- **AND** a flag without a value is rejected as a usage error

#### Scenario: Use the Linux locale fallback order

- **WHEN** no language override exists and `LC_ALL=en_US.UTF-8`, `LC_MESSAGES=ja_JP.UTF-8`, and `LANG=en_US.UTF-8`
- **THEN** the client selects English
- **AND** an empty or unset `LC_ALL` lets `LC_MESSAGES` select Japanese
- **AND** removing both `LC_ALL` and `LC_MESSAGES` lets `LANG` select English

#### Scenario: Use ordered Linux language preferences

- **WHEN** no override exists, `LANGUAGE=fr_CA:ja_JP.UTF-8`, `LC_ALL=C.UTF-8`, and `LANG=en_US.UTF-8`
- **THEN** the presentation language is Japanese because it is the first supported OS preference

#### Scenario: Use the macOS preferred languages

- **WHEN** no override exists and macOS lists `fr-CA` before `ja-JP` in its preferred languages
- **THEN** the presentation language is Japanese

### Requirement: Keep language lookup independent of command failures

An absent display preference SHALL allow OS selection. If the configured
display preference lookup fails, the client SHALL select English without
failing the invocation. Commands SHALL retain their own configuration validation.

#### Scenario: Show help or version with unreadable language configuration

- **WHEN** no explicit language override is present, the user config is unreadable or invalid, and the user requests help or version
- **THEN** output is English on standard output and the invocation exits with status 0
- **AND** a command that requires operational configuration still reports the file error

#### Scenario: Keep server configuration failures actionable

- **WHEN** the server command cannot load needed operational configuration
- **THEN** it reports the failure through the existing CLI failure contract

### Requirement: Normalize the winning language preference

Clients SHALL normalize preferences to their primary language subtag.
An unsupported explicit preference SHALL select English. In an ordered
OS or browser list, clients SHALL skip unsupported values, `C`, and
`POSIX`, and use English if no supported preference remains.

#### Scenario: Normalize Japanese locale values

- **WHEN** the winning preference is `ja_JP.UTF-8` or `ja-JP`
- **THEN** the client selects `ja`

#### Scenario: Fall back to English

- **WHEN** the highest-priority explicit preference is `fr-FR`, `C`, or `POSIX` even though a lower-priority source selects Japanese
- **THEN** the client renders English
- **AND** the client also renders English when every source is empty or unset

### Requirement: Keep CLI failure classification independent of language

Server application errors SHALL expose typed codes and details
independently of the client's presentation language. The CLI SHALL use
the shared client's classification of those facts. Terminal and JSON
rendering SHALL preserve the resulting CLI code and recovery guidance
across presentation languages.

#### Scenario: Render a seating rejection that requires identity confirmation

- **WHEN** the server returns `target_session_ineligible` with recognized pending-identity details
- **THEN** the shared client classifies the failure as `seat_identity_pending` and directs the user to check the window with `azami pane list`
- **AND** the CLI preserves that code and recovery guidance in English and Japanese terminal output and in JSON

### Requirement: Expose reusable localization and message values

The localization package SHALL expose domain-independent keys, values,
and rendering to other features and to standalone Rust plugins via a
release-tagged Cargo Git dependency. The external plugin wire contract
SHALL remain language-neutral. It SHALL remain
independent of Formation and Herdr. Consuming adapters SHALL own
domain-specific wording and delivery behavior. The API server SHALL
remain independent of the localization package.

#### Scenario: Translate a plugin-owned message

- **WHEN** a standalone Rust plugin uses the release-tagged localization library and supplies its own catalog, Japanese locale, and named values
- **THEN** it receives the Japanese message without using Formation or Herdr types

#### Scenario: Reuse message values in another feature

- **WHEN** a feature outside Formation builds a message with its own key and scalar values
- **THEN** it can render the message from its own catalog using the same public API

### Requirement: Keep machine-readable output independent of language

Error codes, `--json` output including English diagnostic prose, and logs
SHALL keep their canonical English representation across presentation
languages. The CLI SHALL preserve the failure classification, retry safety,
next commands, stream routing, and exit codes across language choices.

#### Scenario: Compare terminal failures in two languages

- **WHEN** equivalent CLI invocations fail in English and Japanese presentation modes
- **THEN** the human-readable diagnostic on standard error uses the selected language
- **AND** its error code, retry decision, next command syntax, and exit status agree

#### Scenario: Compare machine-readable output in two languages

- **WHEN** equivalent operations use English and Japanese presentation settings with the same input and server state
- **THEN** `--json` uses identical keys, codes, and diagnostic text in both cases
- **AND** English log messages, event names, and structured log fields do not vary with the selected presentation language
