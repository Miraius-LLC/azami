# v0.0.2 configuration key registry

The [configuration requirements](specs/shared-config/spec.md) define
precedence and validation. System and user are the global layers.
Repository and typed Formation inputs are workflow layers. The tables
describe the resolver schema and provenance. [ADR 0014](../../../docs/adr/0014-keep-checks-and-shipping-outside-core.md)
leaves execution of checks and shipping policy to repository tools. Invocation options and
environment variables apply only to keys registered for those sources.
Unknown keys are rejected in each TOML schema. The owner column names
the feature that defines the value's meaning and validation.
A typed invocation name below identifies an explicit input supplied by
the host and is reported by explain with source kind `option`. Public
flags and environment variables are separately listed by name wherever
the setting accepts them. Map entries use the selected Role ID in place
of `<role_id>`.

| Key | Type | Default | Allowed sources | Lockable | Owner |
| --- | --- | --- | --- | --- | --- |
| `version` | Integer schema version | Required in versioned files, value `1` | Versioned system, user, and repository TOML | No | Configuration schema |
| `lang` | Presentation language preference | OS preference, then English | User TOML, `AZAMI_LANG`, `--lang` on native clients | No | Presentation |
| `server_url` | Credential-free HTTPS origin or HTTP origin with a loopback IP literal | Unconfigured | System, user, `AZAMI_SERVER_URL`, Worker management command's `SERVER` operand | No | Server client |
| `client.unary_deadline_ms` | Positive finite duration in milliseconds | 30000 for replayable unary calls, 10000 otherwise | System, user, typed invocation `client.unary_deadline_ms` | No | Server client |
| `delivery.deadline_ms` | Positive finite duration in milliseconds | 30000 | System, user, typed invocation `delivery.deadline_ms` | No | Message Delivery |
| `delivery.allow_herdr` | Boolean route eligibility | False | Server deployment policy | No | Message Delivery |
| `language.communication` | Language tag | Unset | System, user, repository, Formation, typed invocation `language.communication` | No | Formation communication |
| `language.artifact` | Language tag | Unset | System, user, repository, Formation, typed invocation `language.artifact` | No | Formation artifact policy |
| `formation.definition` | Repository-relative Formation TOML path | No implicit definition | System, user, repository, typed invocation `formation.definition` | No | Formation setup |
| `guidance.on_seat` | Repository-relative Markdown path | Unset | System, user, repository, Formation, typed invocation `guidance.on_seat` | No | Member guidance |
| `guidance.assignment_rules` | Repository-relative Markdown path | Unset | System, user, repository, Formation, typed invocation `guidance.assignment_rules` | No | Assignment guidance |
| `guidance.roles.<role_id>` | Map entry with repository-relative Markdown path | Unset for each Role | System, user, repository, Formation, typed invocation `guidance.roles.<role_id>` | No | Member guidance |
| `shipping.automatic` | Boolean | False | System, local user, server deployment, repository, Formation, typed invocation `shipping.automatic` | Yes | Shipping |
| `shipping.review.required_by_change_type.<type>` | Boolean per registered change type | Unclassified changes require review and go to the coordinator | Repository policy at the candidate integration base | Yes, the review map or an individual change type | Review |
| `shipping.checks.selector` | Registered selector identifier | Unset | System, local user, server deployment, repository, Formation, typed invocation `shipping.checks.selector` | Through `shipping.checks` | Verification |
| `shipping.checks.rules` | List of path-to-check rules | Unset | System, local user, server deployment, repository, Formation, typed invocation `shipping.checks.rules` | Through `shipping.checks` | Verification |
| `shipping.checks.full_suite` | Registered full-suite check entry point | Repository's registered full suite | System, local user, server deployment, repository, Formation, typed invocation `shipping.checks.full_suite` | Through `shipping.checks` | Verification |
| `policy.locked_keys` | List of registered dotted key names | Empty | Server deployment or local user settings | Context-specific | Configuration policy |

The picker consumes `lang`, resolved server client settings, and
`formation.definition`. Role order comes from the Formation definition.
Herdr owns launch bindings and popup sizing. Version 1 registers no
additional picker-only keys. Browser preferences apply when the Web UI
adds localization after v0.0.2.

In v0.0.2, the resolver accepts `delivery.allow_herdr` and configuration
explain reports its resolved value. This setting does not enable terminal
input in v0.0.2. See the
[Message Delivery route conditions](../add-message-delivery/specs/message-delivery/spec.md#requirement-select-a-verified-handoff-route)
for when the Worker can use Herdr text handoff.

`shipping.automatic` governs automatic Candidate acceptance and handoff
to the Shipper Role after v0.0.2. In v0.0.2 the key resolves normally
for configuration explanation, and the coordinator accepts eligible
Candidates. Repository review classification cannot be overridden by a
Formation or invocation. Server locks will constrain automatic acceptance.
Local user locks will constrain that person's CLI and picker actions once the follow-up is implemented.
The server deployment schema accepts its own `[policy]` section and
can supply server-side defaults for `shipping.automatic` and
`shipping.checks`. These values override system defaults for the server
and precede repository policy. Local user defaults are only inputs to
that user's operations.

## Worker connection deployment settings

These settings belong to the respective deployment operator. The table
lists the inputs each key accepts. Timing and server limits are
deployment-only. Deployment-only keys need no separate lock entry.

| Key | Type | Provisional default | Allowed sources | Lockable | Owner |
| --- | --- | --- | --- | --- | --- |
| `worker.provider_socket` | Local socket path | Provider discovery | Worker deployment file, `AZAMI_WORKER_PROVIDER_SOCKET`, typed invocation `worker.provider_socket` | No | Worker provider |
| `worker.display_name` | Optional single-line label | Authorized Member seat display | Worker deployment file or implicit `azami/worker.toml` | No | Worker handshake |
| `worker.heartbeat_interval_ms` | Positive integer, milliseconds | 5,000 | Worker deployment settings only | No | Worker transport |
| `server.worker_lease_timeout_ms` | Positive integer, milliseconds | 20,000 | Server deployment settings only | No | Server liveness |
| `worker.reconnect_initial_delay_ms` | Positive integer, milliseconds | 100 | Worker deployment settings only | No | Worker transport |
| `worker.reconnect_max_delay_ms` | Positive integer, milliseconds | 2,000 | Worker deployment settings only | No | Worker transport |
| `server.repository_read_max_bytes` | Positive integer, bytes | 1,048,576 per response | Server deployment settings only | No | Repository read service |
| `server.member_credential_ttl_ms` | Integer from 1 to 7,200,000, milliseconds | 1,800,000 | Server deployment settings only | No | Member credential issuance |
| `server.worker_pairing_link_ttl_ms` | Integer from 1 to 7,200,000, milliseconds | 1,200,000 | Server deployment settings only | No | Worker enrollment |

The typed invocation takes precedence over the environment and the
deployment file. A relative socket in the deployment file is resolved
from that file's directory. Relative environment and invocation paths
use the Worker working directory. With no override, the selected
provider handles discovery.

The Worker rejects a reconnect range whose initial delay exceeds the
maximum. It declares its effective heartbeat interval during connection
setup. The server accepts registration only when that value is shorter
than the server's own lease timeout.

## Server deployment inputs

The listener fields `[server].listen`, `health_port`, `tls_cert`, and
`tls_key` use the `[server]` namespace in versioned system and user
TOML. Explicit deployment files and legacy server-only system/user TOML
use the corresponding unprefixed names.

| Key | Type | Default | Allowed sources | Lockable | Owner |
| --- | --- | --- | --- | --- | --- |
| `listen` | API socket address | `127.0.0.1:7420` | System, user, explicit deployment file, `AZAMI_LISTEN`, `--listen` | No | Server listener |
| `health_port` | Nonzero 16-bit port | 7421 | System, user, explicit deployment file, `AZAMI_HEALTH_PORT` | No | Server health listener |
| `tls_cert`, `tls_key` | Paths, supplied together | Unset | System, user, explicit deployment file, `AZAMI_TLS_CERT` and `AZAMI_TLS_KEY` | No | Server TLS |
| `database_url` | Protected database connection URL | Local SQLite | Legacy server-only system/user TOML, explicit deployment file, `AZAMI_DATABASE_URL` | No | Server storage |
| `client_token_sha256`, `worker_token_sha256` | Scoped SHA-256 digest | Unset | Legacy server-only system/user TOML, explicit deployment file, corresponding `AZAMI_CLIENT_TOKEN_SHA256` and `AZAMI_WORKER_TOKEN_SHA256` | No | Server authentication |
| `AZAMI_REQUIRE_POSTGRES` | Boolean sentinel, `0` or `1` | False | Environment only | No | Server storage |
| `PORT` | Nonzero 16-bit port | Unset | Deployment environment only | No | Server API port |
| `--bind-address` | IP address | Unset | Server invocation only | No | Server API host |
| `--config` / `AZAMI_CONFIG` | Explicit deployment file path | Unset | Server invocation or deployment environment | No | Server configuration loader |

The client credential is a protected input, not a TOML key. It has no
default and is resolved from requested standard input, `AZAMI_TOKEN`,
or protected storage permitted by its Client or Worker profile. Its
owner is enrollment and authentication. Explain may report the selected
credential source kind. It omits the credential value, storage location,
and credential identifier. Existing Formation fields such as `roles` and
`assignment_defaults` belong to the Formation definition schema.
