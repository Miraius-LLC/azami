# Design

## Context

The [configuration requirements](specs/shared-config/spec.md#requirement-resolve-settings-from-declared-layers)
define source order for the shared resolver. The CLI and server deployment
documentation refer to that contract.

## Goals / Non-Goals

Use one small typed resolver for the CLI, Worker, and host-side Herdr
settings. Make settings reproducible without environment variables and expose
their origins for troubleshooting. Runtime configuration reload, a
configuration editor, and migration of server system and project files
are outside this change.

## Decisions

### Resolve typed inputs at the host boundary

A resolver works from snapshots of the relevant environment, the optional
user file, and options explicitly supplied by the caller. A setting
declaration identifies its type, default and permitted sources. The result
carries the value and origin together. Read the file once per resolution
and keep file discovery and parsing testable with injected inputs.

Use the declared source order for each key. System defaults come from
`/etc/azami/config.toml` and user defaults from the user's XDG file.
On Linux and macOS, an absolute `XDG_CONFIG_HOME` selects the user
directory. Otherwise use `$HOME/.config`. This follows the user directory
rules of the [XDG Base Directory Specification](https://specifications.freedesktop.org/basedir/latest/).
The resolver does not search `XDG_CONFIG_DIRS`, parent directories, or
macOS Application Support. Personal language uses the scoped preference
order below.

At the application boundary, the CLI and Worker use `azami-config`.
The Worker supplies resolved non-secret settings to the Herdr Plugin
through `azami-plugin`. Herdr UI actions that invoke the CLI use that
process's resolver. The config crate has no workspace dependencies on
Formation, Herdr, or the plugin API. The Plugin continues to depend on
the public plugin contract alone among workspace crates. AgentDefinition describes agent capabilities and
adapters implement agent-specific behavior. The resolver stays unaware
of agent identity, and the Herdr Formation picker owns presentation and
Role selection. The shared server client owns connection behavior and
request authentication. It takes only the resolved server URL and
credential from `azami-config`, performs no configuration discovery or
merge, and exposes no credential to Herdr. Implementation
will update the dependency rules and
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md) together.

### Register configuration keys before wiring consumers

The [v0.0.2 key registry](keys.md) is the allowlist for settings,
defaults, type validation, and permitted sources. The host supplies
resolved values to the client, Worker and picker. The client owns its
unary call budget. Message Delivery owns the delivery deadline and
adapter eligibility. The picker uses registered shared values without
introducing a second configuration schema.

### Resolve repository policy separately from personal settings

[ADR 0007](../../../docs/adr/0007-phase-1-scope-and-central-server.md),
[ADR 0008](../../../docs/adr/0008-separate-formation-from-integration.md),
and [Nodes and checks](../../../docs/architecture/nodes-and-checks.md)
use `azami.toml` to refer to the repository policy file. The paths
below define its lookup. The checks section in those documents is
`[shipping.checks]`.

Use the selected repository's Git root. A repository may define its
policy in `.config/azami.toml` or `.azami.toml`. Resolve exactly one
path. Report both paths if both exist and stop the policy operation.
An absent file leaves the global defaults in effect. An invalid or
unreadable file stops the operation. Reuse the versioned TOML parser
and one-based diagnostics.

Resolve the settings registered for each supplied layer. Repository
policy and typed Formation policy inputs cannot set a personal
presentation language, connection endpoint, or credential input. The
table describes setting types and their owners. Runtime consumers for
Formation references, guidance, and shipping policy are tracked separately.

| Section | Owner | Version 1 policy |
| --- | --- | --- |
| `[language]` | Formation policy | `communication` guides agent Messages, Assignment bodies, and reports. `artifact` governs code, comments, docs, and commit messages. |
| `[formation]` | Formation setup | `definition` selects a repository-relative Formation TOML file before Formation overrides are resolved. |
| `[guidance]` | Member setup and Assignment delivery | `on_seat` and `assignment_rules` name repository Markdown files. `[guidance.roles]` maps known Role IDs to Markdown files. |
| `[shipping]` | Shipping | `automatic` selects automatic acceptance and handoff to the shipper Role. |
| `[shipping.review.required_by_change_type]` | Review | The repository declares whether each registered change type requires independent review. |
| `[shipping.checks]` | Verification | Select a registered repository selector or declare path-to-check rules. |

For example, a repository can use:

```toml
version = 1

[language]
communication = "ja"
artifact = "en"

[formation]
definition = "formation.toml"

[guidance]
on_seat = "docs/member-guide.md"
assignment_rules = "docs/assignment-rules.md"

[guidance.roles]
shipper = "docs/shipping-rules.md"

[shipping]
automatic = false
```

Here `shipper` is an ID in the selected Formation definition. The example
does not change the user's display preferences.

Version 1 user TOML accepts the registry's user-layer workflow defaults.
The resolver accepts separate server-side defaults for `shipping.automatic`
and `shipping.checks`, above system defaults and below repository policy.
Remote user files never supply server defaults. Overlay scalar settings and
Role guidance by key. Replace check selection as one policy. Review settings
are repository inputs to the resolver. Applying them to an actual
Candidate is part of the repository shipping policy follow-up.

A verification section can set `selector` or `rules`. Setting both is
an error. An unconfigured selection or an unclassified path uses
`full_suite` from that section, or the repository's registered full
suite when absent. Stop at preflight if neither full-suite entry point
is available when required.

### Separate policy settings from execution

The resolver accepts and explains `shipping.automatic` and review and
check settings. Hosts must wire those values to Candidate decisions.
[Repository shipping policy](../configure-repository-shipping-policy/tasks.md)
tracks reading policy at the fixed Integration base, enforcement and
check execution. [Manual Integration](../record-manual-integration/proposal.md)
defines the corresponding acceptance, handoff, and Git outcome records.

### Keep presentation, communication, and artifact languages independent

Presentation is a user's choice. Native clients use the applicable
`--lang`, `AZAMI_LANG`, and root `lang` in the user's XDG file, then
OS preferences and English. After v0.0.2, the Web UI uses the viewer's saved
presentation preference, then ordered browser languages and English.
The host passes the resolved tag to the localized messages layer, which
owns the shared English and Japanese message catalog, translations, and
human-readable rendering. Stable codes and message identifiers remain
independent of rendering. A repository
can set communication and artifact language independently, using language
tags. It cannot set a presentation language. Keep user-provided content
and identifiers as received. Deliver the two repository language rules as
guidance to Members rather than translating Message or Assignment bodies.

### Keep references and typed Formation policy at the host boundary

The shared resolver parses `formation.definition` and guidance references
as settings. Its configuration validator can parse a standalone
`[workflow]` table from Formation TOML and return a typed layer with
source positions. The resolver can accept that layer when supplied by a
caller. The Formation domain and configuration crate remain independent.
[Repository shipping policy](../configure-repository-shipping-policy/tasks.md)
tracks connecting the Formation parser and host, resolving references,
recording policy provenance at Run start, and delivering guidance.

### Explain lock declarations

The shared resolver reports `policy.locked_keys` declarations separately
from the origins of effective settings. [Repository shipping policy](../configure-repository-shipping-policy/tasks.md)
tracks enforcing each lock in its deployment or local-user context.

### Keep authorization and transport in their owning features

The operator who owns a Run uses their own Client credential in the CLI
or picker. The current coordinator Member uses a short-lived Member
token issued by the local Worker after it verifies the pane and session
binding. Both can initiate seating, Run start, and Run end under the
Formation authorization rules. The Event records which actor performed
the action. Configuration declares no actor identity and grants no access.

Message Delivery verifies native delivery for Claude Code and Codex.
A Herdr route requires a host-enforced expected-session precondition.
Herdr text fallback follows after v0.0.2 and requires that precondition.
Configuration may enable route evaluation but cannot supply the missing
guarantee. A Delivery with no guaranteed route remains visibly
deferred and notifies the coordinator.

### Keep versioning and precedence explicit

Version 1 has the root integer `version = 1` and the optional string
`lang` and optional credential-free `server_url`. The server already reads the same user file. Give the versioned
file an optional `[server]` table for the existing non-secret listener
keys (`listen`, `health_port`, `tls_cert`, and `tls_key`). It replaces
only the format of that user layer. Server-only values keep their current
application and precedence. The client resolver validates the known table
shape without applying those values. The server accepts the envelope and
reads its table without applying `lang`.

Recognize the original unversioned server-only file by the exact
allowlist and types from the existing server reader: `listen`,
`health_port`, `tls_cert`, `tls_key`, `database_url`,
`client_token_sha256`, and `worker_token_sha256`. The server continues to read it unchanged and the
client treats it as an absent user layer. A file with client keys or a
version always takes the versioned path. To add client settings to a
legacy file, move its non-secret server settings under `[server]`, put
credentials in the existing deployment inputs, and add the version and
client settings. No read operation rewrites the file.

New settings need an explicit type and source policy. Use lower
snake case for each TOML key segment, upper snake case with the
`AZAMI_` prefix for registered environment variables, and kebab case
for flags. Declare mappings explicitly, including `--lang`,
`AZAMI_LANG`, and `lang`, and the connection settings
`AZAMI_SERVER_URL` and `server_url`. The Worker management commands
pass their `SERVER` positional operand as a typed invocation override.
A missing server URL leaves the client unconfigured until enrollment
or explicit configuration. Language defaults to the supported OS preference or
English. Nested names can use distinct environment
names without inferring them from TOML paths. Hosts supply typed overrides
using the invocation identifiers declared in the key registry. Each
registered identifier is also the explain identifier for that input.
The version is file
metadata. Invocation-only arguments and positional operands stay in the
CLI interface rather than becoming persistent settings.

Validate the version before the schema fields. Report one-based file
positions without including input excerpts. The shared schema can be
strict without making presentation bootstrapping strict. A language-only
lookup uses the first nonempty explicit preference, then OS preferences
and English fallback. Normalize to the primary language subtag. The
client selects `en` or `ja`, falls back to English for unsupported
explicit input, and skips unsupported OS or browser preferences. It keeps the localization contract's English
fallback for an unreadable or invalid file and normalizes the winning
preference there. Commands that need operational configuration validate
it separately. Help and version can render without loading operational
settings.

### Select the server deployment file explicitly

In v0.0.2 the server reads its system and user deployment fields, then an
explicit deployment file when selected, then registered environment
variables and explicit options. `--config` selects the file ahead of
`AZAMI_CONFIG`. An explicit file must exist. With neither selector, no
extra deployment file is loaded. The server does not discover
`.azami/config.toml` in the working directory.

A v0.0.1 deployment relying on the working-directory file must move
its settings to an operator-controlled path outside the repository
and supply that path with `--config` or `AZAMI_CONFIG` before upgrading.
Otherwise the server will resolve from the remaining layers and can
start with different listener or storage settings. Verify the listener
and readiness using the migrated configuration before switching traffic.

The deployment file uses the server deployment schema. Its server policy
may include `[policy]` and the registered acceptance and check settings. The repository
policy files use the repository workflow schema and can coexist with
it. Their presence cannot alter listener, credential, or storage
configuration. The explicit deployment file contributes the registered server-side
workflow defaults only. It is not a layer for local client settings or
repository-only review classification.

For the API listener, `--listen` overrides `AZAMI_LISTEN`, deployment
TOML, and the built-in default. `--bind-address` overrides the chosen
host and is mutually exclusive with `--listen`. After resolving the
listener, the deployment-provided `PORT` overrides the API port only.
The health listener retains its own port.

Worker startup and `worker join` read the explicit Worker deployment file
through the same loader and validate timing overrides against the same
defaults before obtaining credentials. Startup applies the resolved
provider socket using the existing invocation, environment, and deployment
order.

### Separate credentials from settings

Following [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md#authentication-and-remote-access),
keep credentials outside shared TOML and argv. For explicit one-shot
client use, a requested standard-input token takes precedence over
`AZAMI_TOKEN`. Non-interactive clients use those inputs. Interactive
clients can fall back to the saved credential. Worker startup uses its
saved Worker credential.

Worker startup and Member commands on that Node select the explicitly
resolved server URL first. With no configured URL, both use the origin
saved by a successful `worker join`. The Worker credential lookup and the
Member credential exchange use that same selected origin. The assembly
applies the shared client's endpoint policy before obtaining credentials.
Explicit endpoint arguments to Worker commands are checked before URL
normalization.

After successful enrollment, persist a credential bound to the
canonical server origin and its Client or Worker scope. An interactive
client uses the keyring when available. Otherwise, and for Workers, use
a separate owner-only file written atomically with mode `0600`.
The default directory is `$XDG_DATA_HOME/azami/credentials`, with
`~/.local/share/azami/credentials` as the fallback. Enrollment creates
the directory with mode `0700` when needed. Reject a stored file with the wrong owner,
group or other access, or a symbolic link before reading it. A rejected
enrollment never overwrites a saved credential. Changing the configured
origin does not send a saved credential to the new origin. The shared
client enforces transport policy and uses the redacting value only at
the authorization boundary. Leave existing server-only inputs behind
their current boundary. The credential prohibition applies to versioned
shared TOML and its command-line setting registry. The unversioned
server-only reader retains compatibility, and explain never reads or
exports its credential-bearing values.

### Explain the winning value

`azami config explain` resolves the shared settings for the current
invocation. It emits each public effective value and its winning source.
Repository policy appears only when the invocation has a repository
context, together with the winning system, user, repository, Formation,
environment, option, or default source. Use `global` for system/user
workflow defaults with a layer and file identifier, `server` for a
deployment source, and `lock` for the declared constraint. Keep the effective
value's winning source alongside lock metadata. JSON uses stable keys and source identifiers,
independently of the terminal language. For a configured server origin,
the explanation can identify the selected Client credential source by kind
without showing its value, location, or identifier. The explanation never
requests standard input. Output and diagnostics omit sensitive input
fragments. Diagnostics follow the CLI conventions and give a concrete next action.
Invalid shared configuration uses `invalid_configuration` (exit 78,
`retry_safe: false`). Invalid command syntax remains
`invalid_arguments`. Server-only startup retains its existing failure
classification. A process can explain its own input sources without
claiming to read the settings of another running process.

## Risks / Trade-offs

A single cross-platform path gives CLI and Worker launches consistent
behavior and can differ from the macOS application convention. Version
checks expose stale configuration early. A read-only command with JSON
output provides provenance without adding configuration writes or
credential storage.

## Verification and latency

Test precedence and provenance with injected file and environment inputs.
Exercise actual CLI help, version, explain, and failure output. Test
Worker delivery to the Herdr Plugin and server user-layer compatibility.
Use a fake keyring and temporary directories to cover unavailable
keyrings, file modes, atomic replacement, rejected enrollment, and
origin and scope isolation.

Before implementation measurements, register a baseline, input digest,
metric, and regression threshold using the
[experiment guide](../../../docs/experiments/README.md). Compare
existing CLI help and Worker startup entry points before and after with
the same absent-file fixture and equivalent output. Also characterize
the new explain path with a fixed small valid file and a malformed file.
Include repository discovery from a subdirectory and measure policy
resolution with a fixed set of verification rules.
Measure process start to CLI exit or to the Worker's first readiness
signal, keeping network I/O out of the configuration timing. Measure
resolver CPU work with retired user instructions on Linux. Record warm
and cold startup timings separately with p50, p95, p99, and sample counts.
Freeze A/A spread first and alternate AB/BA for paired comparisons.
Record real keyring latency separately from resolver work with a fake
keyring. Save the sanitized fixtures, commands, conditions, raw
measurements, and outcome in `docs/experiments/config`.
