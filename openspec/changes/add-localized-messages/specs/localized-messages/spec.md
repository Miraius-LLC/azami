## Purpose

Render messages in English and Japanese on Azami clients while preserving
stable data for scripts and shared servers.

## ADDED Requirements

### Requirement: Localize human-readable client messages

The CLI and the Herdr Formation picker SHALL present Azami-authored messages
in English or Japanese using one shared translation catalog. User-supplied
text and identifiers SHALL retain their original values.

#### Scenario: Open the picker and CLI in Japanese

- **WHEN** the CLI and the Herdr Formation picker resolve to Japanese
- **THEN** CLI help, diagnostics, and status text and the picker's labels, prompts, and feedback use Japanese messages
- **AND** Formation names and CLI command syntax retain their original values

### Requirement: Keep presentation language independent of repository policies

Presentation language SHALL be a per-user or per-request preference with
no repository configuration key. Client renderers SHALL resolve it
independently of repository communication and artifact policies and
preserve Message, Assignment, and report text.

#### Scenario: View one repository in different languages

- **WHEN** two users choose English and Japanese presentation languages for the same repository, which sets communication and artifact languages
- **THEN** each user sees Azami controls in the selected presentation language
- **AND** both see the same Message, Assignment, and report text and share the same repository policies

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

A command SHALL select the first nonempty value from `--lang`, `AZAMI_LANG`,
and the user display preference supplied by `azami-config`, in that order.
If lookup completes without an explicit value, it SHALL choose the first
supported locale in the OS preference list.
The fallback language SHALL be English.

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

### Requirement: Render server errors on the client

Server application error details SHALL consist of the stable error code
and named interpolation values. The CLI and Herdr Formation picker
SHALL render server errors using their own resolved language and the shared
catalog. The server SHALL leave error translation to clients.

#### Scenario: Use one server from clients with different languages

- **WHEN** an English client and a Japanese client receive the same server error
- **THEN** they receive the same code and interpolation values
- **AND** each client renders the error in its own language

### Requirement: Render shared Member guidance using the Run communication tag

The Worker SHALL render Azami-authored Member guidance with the message
key and named values recorded for the Delivery and the communication tag
recorded at Run start. The API server SHALL supply the facts independently
of locale. The Worker SHALL
apply the Message delivery envelope and preserve the submitted body.

#### Scenario: Render guidance with the recorded Run language

- **WHEN** Japanese communication was recorded at Run start and the Worker receives shared instructions with a body
- **THEN** the Worker renders the common guidance in Japanese, followed by the verbatim body and the separately framed correlation token
- **AND** the same Run uses Japanese guidance after a repository configuration change

#### Scenario: Render guidance for a Run recorded without a communication tag

- **WHEN** the Worker renders Azami-authored guidance for a Run recorded before the communication tag was introduced
- **THEN** it uses English for the guidance and preserves the submitted body verbatim
- **AND** the original Run record remains unchanged

#### Scenario: Render guidance for a Run whose language has no supported catalog

- **WHEN** the Worker reads a valid recorded communication tag that resolves to no supported language
- **THEN** it uses English for Azami-authored guidance
- **AND** it preserves the recorded tag and submitted body

### Requirement: Preserve persisted guidance contracts

The guidance catalog SHALL retain recorded keys and their required argument
names and types while the associated Delivery records remain readable.
An incompatible argument contract SHALL use a new key.

#### Scenario: Render previously recorded guidance after a catalog update

- **WHEN** the Worker renders a readable Delivery recorded before a new guidance key was added
- **THEN** the previous key and argument contract still render the guidance

#### Scenario: Defer when the Worker cannot render recorded guidance safely

- **WHEN** a Worker receives an undecodable representation, an unknown key, a missing required argument, or an argument of the wrong type
- **THEN** it reports a structured deferral before any body is handed off
- **AND** the recorded key, arguments, and body remain available for compatible rendering

#### Scenario: Display a deferred Delivery in the viewer's language

- **WHEN** a client reads a Delivery deferred because no eligible native route or guarded host route was available
- **THEN** it renders the recorded pending outcome in the viewer's language
- **AND** the recorded facts are the same across presentation languages

### Requirement: Localize labels for recorded lifecycle actors

A human-facing client SHALL render the label for the recorded lifecycle
actor in its presentation language and preserve the recorded actor kind and
identity.

#### Scenario: Compare labels for an operator and a coordinator Member

- **WHEN** a client displays lifecycle Events attributed to an operator and to a coordinator Member
- **THEN** each event displays the localized label for its recorded actor kind
- **AND** changing the presentation language preserves the recorded actor kind and identity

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

### Requirement: Reuse localization when the Web UI adds localized presentation

When the Web UI adds localized presentation, it SHALL use the shared
catalog and select the viewer's explicit presentation preference before
the ordered browser preferences from `Accept-Language`. The Web
presentation layer SHALL translate
server error facts with the request's selected language.

#### Scenario: Use the Web UI browser language

- **WHEN** a viewer has no explicit preference and requests the localized Web UI with `Accept-Language: ja-JP,en;q=0.5`
- **THEN** the Web presentation layer renders Japanese HTML even if the API server runs with an English locale
- **AND** an English request can receive English HTML from the same deployment

#### Scenario: Prefer an explicit Web presentation language

- **WHEN** a viewer explicitly selects English and the browser prefers Japanese
- **THEN** the Web presentation layer renders English for that viewer
