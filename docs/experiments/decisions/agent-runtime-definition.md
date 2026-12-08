+++
date = "2026-12-07"
area = "Agent runtime"
title = "Bundle two versioned agent runtime definitions"
status = "Adopted"
experiment = "Compare public agent and extension declarations with pre-release azami design snapshot b3e674d, then parse two versioned TOML fixtures in a standalone Rust crate."
result = "Nine tests passed for the initial scalar-route prototype. The accepted ordered route and host alias contract extends that prototype. Performance: not measured."
reason = "Bundle ordered native route candidates and optional host aliases so the Worker resolves typed routes and runtime identity from definitions. Adapters verify the session and perform delivery."
+++

# Agent runtime definitions for v0.0.2

The v0.0.2 design embeds two single-document TOML files in `azami-agent-runtime`, one for
Claude Code and one for Codex. The definition describes a runtime family.
A Worker uses a separate, current observation to decide whether the selected
adapter is available for a particular session.

## Public precedents

### agentplane

The published Rust crate `agentplane 0.62.0` uses a YAML envelope with
`apiVersion`, `kind`, `metadata`, and `spec`. `Manifest::parse` deserializes
with `deny_unknown_fields` on the envelope and its typed structures, then
normalizes and validates. Named extension maps such as annotations have
their own boundaries. Validation checks the exact
`agentplane.hupe1980.github.io/v1alpha1` and `Agent` pair and rejects
whitespace-only required identity fields. Programmatic construction goes
through the same normalization and validation with `build`. These are source
observations from `src/manifest/mod.rs`. [Manifest API](https://docs.rs/agentplane/latest/agentplane/manifest/struct.Manifest.html) · [Published 0.62.0 source archive](https://static.crates.io/crates/agentplane/agentplane-0.62.0.crate)

| Feature | Recommendation for azami |
| --- | --- |
| Envelope and version | Use a required integer `version = 1`, matching the Formation file. A dedicated loader already determines the document kind. Add a kind discriminator if the same loader later accepts different kinds. Read the version before validating the v1 fields so future fields can produce an unsupported-version diagnostic. |
| Strict shape and nonblank values | Adopt `deny_unknown_fields` for each typed structure and separate semantic validation for supported versions, valid unique IDs, and nonblank product names. Typos should fail at load time. Unknown delivery variants also fail. |
| Generated JSON Schema | agentplane derives a Draft 7 schema via Schemars for editor feedback. Its parser still enforces semantic rules. For two bundled fixtures, start with the Serde types, examples, and executable tests. Generate a schema from the same types when users can author files. Cross-file ID uniqueness and runtime availability still require application checks. |
| Content digest | agentplane hashes a normalized canonical JSON representation and uses per-document digests for pinning and audit. Defer a digest for azami's compiled-in metadata. The azami release identifies the bundled inputs. Revisit if independently updated definitions need to be pinned or audited, and then specify canonicalization. |
| Multiple documents | agentplane's `parse_all` handles YAML documents separated by `---`, validates each, and rejects repeated names. `parse_each` collects individually sourced definitions and checks name uniqueness. Adopt the one-source-per-ID pattern and duplicate-ID check. Two embedded TOML files need neither a multi-document grammar nor a bundle manifest. |

agentplane's model, tool, budget, and policy grants belong to its execution
contract. azami's definition supplies runtime identity and ordered native
route candidates for the Worker to consider at handoff time.

### Other precedents

| Precedent | Reading and implication |
| --- | --- |
| A2A Agent Card | Its JSON discovery document publishes the service name and version, interfaces, capabilities, skills, and security requirements. The useful precedent is explicit identity and capabilities. Network discovery, authentication declarations, and skills describe a service interface that a local runtime definition does not expose. [A2A AgentCard](https://a2a-protocol.org/latest/specification/#441-agentcard) |
| MCP server declaration | The Registry `server.json` declares a publisher-scoped name, package version, schema, and install or remote endpoints. MCP `initialize` separately negotiates protocol version and capabilities and exchanges implementation information. Keep declaration format, installed product version, and live capability evidence separate. [Registry format](https://github.com/modelcontextprotocol/registry/blob/main/docs/reference/server-json/generic-server-json.md) · [MCP initialization](https://modelcontextprotocol.io/specification/2025-11-25/basic/lifecycle#initialization) |
| agmsg | Registration identifies a recipient by team and agent name, with projects stored as registration metadata. The same name can follow a recipient across projects. This is an addressing identity that belongs at the Formation or session boundary. [agmsg team operations](https://github.com/fujibee/agmsg/blob/main/docs/teams.md#how-identity-works) |
| agent-bus | This Rust broker addresses registrations as `team/alias` and accepts an optional card, including for ephemeral guests. Alias and card describe a mailbox registration. Runtime family IDs should still match across all registrations that use the same runtime. [agent-bus commands and identity](https://github.com/tanguc/agent-bus#commands) |
| Herdr | Herdr associates a foreground process with an agent and uses integration status or per-agent screen rules. Wrapper identity can be hinted with `HERDR_AGENT`. Its bundled detection manifests have their own update and override lifecycle. Map Herdr's structured agent identity, such as `claude` or `codex`, to the azami runtime ID at the integration boundary. azami follows the public OpenRPC and OSC 7501 contract in ADR 0005 and leaves screen rules to Herdr. [Herdr agent detection](https://herdr.dev/tui/docs/agents/#how-status-works) · [ADR 0005](../../adr/0005-storage-and-speed.md) |
| Zed Rust extension API | Zed uses one `extension.toml` per extension with distinct `id`, `name`, release `version`, and `schema_version`. This supports a small typed TOML declaration and separate version concepts. Its author attribution, repository, Wasm package, and extension version belong to a distributable plugin. [Zed extension manifest](https://zed.dev/docs/extensions/developing-extensions#directory-structure-of-a-zed-extension) · [Rust extension API](https://docs.rs/crate/zed_extension_api/latest/source/README.md) |

## Definition fields and boundaries

| Key | Type | Meaning |
| --- | --- | --- |
| `version` | Required integer | Definition format version `1`. The installed runtime version is observed separately. |
| `id` | Required string, typed as `AgentRuntimeId` | Stable lowercase kebab-case ID with ASCII letters and digits, such as `claude-code` or `codex`. Check uniqueness across the bundled set and keep IDs stable across product renames and upgrades. |
| `display_name` | Required nonblank string | Canonical product name, such as Claude Code or Codex. Localize surrounding labels and explanations in the presentation layer. IDs, product names, version text, and state codes stay locale-independent. |
| `native_routes` | Optional ordered array of enum values | Native route candidates, highest priority first. `session-socket` and `session-queue` are v1 values. Omission and an empty list both advertise no native route. Reject duplicate and unknown entries. |
| `host_aliases` | Optional table of host names to alias lists | Host-reported names that identify a runtime family. Version 1 accepts only the `herdr` key. Match exact nonblank aliases. Reject duplicates within each definition and across the catalog for the same host. |

```toml
# claude-code.toml
version = 1
id = "claude-code"
display_name = "Claude Code"
native_routes = ["session-socket"]

[host_aliases]
herdr = ["claude"]
```

```toml
# codex.toml
version = 1
id = "codex"
display_name = "Codex"
native_routes = ["session-queue"]

[host_aliases]
herdr = ["codex"]
```

Keep host aliases in the definition so there is one place to validate runtime
IDs and aliases. An alias is a discovery hint scoped to its host. An unknown
alias leaves the runtime unresolved, and an alias match still requires live
session verification. A hard-coded Worker table would duplicate these
definitions, while a per-host adapter table would hide catalog-wide collisions.
The host adapter owns observations and verification, and the runtime crate
treats host names and aliases as data.

An **agent runtime** is the program that hosts sessions, including sessions
outside a Formation. A Member is a participant seated in a Role within a
Run. A Worker observes and acts on agent sessions, and a Node runs a
Worker. A runtime definition describes the program family independently
of those identities. Use `AgentDefinition` and `AgentRuntimeId` for Rust types
and snake_case for keys. [Context](../../../CONTEXT.md) · [Naming conventions](../../conventions/naming.md)

Keep packaging at `packages/agent-runtime` with crate name
`azami-agent-runtime`. Embed the two files using `include_str!` and validate
both and their ID uniqueness in crate tests. The runtime crate owns
data types and parsing and can be used without Formation, Herdr, message
transport, or i18n. The Worker and its adapters own actions and observations.
The public plugin contract in `azami-plugin` (`packages/plugin`) can
surface Herdr's observations. The Herdr plugin and the shared server
client remain independent of the runtime crate. The Worker resolves agent
identity and adapters at the host boundary. [Application boundaries](../../adr/0002-layout-and-boundaries.md) · [Plugin contracts](../../adr/0006-plugins.md)

Users install and update their agent CLI. azami records an observed version
and its source solely for diagnostics. The adapter can obtain the version
from a supported handshake tied to the session or from `--version` on a
verified executable. A default executable on `PATH` identifies only that
executable, and the version of a remote or wrapped session can remain unknown.
Keep version commands, parsers, and executable detection in adapter code
keyed by runtime ID. Introduce a minimum version into
`AgentDefinition` only when a concrete incompatible version is identified.
[Claude Code CLI flags](https://code.claude.com/docs/en/cli-reference) · [Codex App Server](https://developers.openai.com/codex/app-server/)

At handoff, confirm the session binding and consider native routes in
declared order. The Worker resolves each typed route through its adapter
registry and probes availability for the live session. It can try the next
candidate only after proving that no input was submitted. After exhausting
the native routes without submitting, use Herdr only when server deployment
policy enables `delivery.allow_herdr` and the host enforces the expected
session at submission. The setting defaults to false. If no route meets
these conditions, defer delivery visibly and notify the coordinator. A
possible write requires reconciliation of the original attempt.
Keep endpoint discovery, invocation, receipts, and fallback policy in the
adapters and Worker. Add hook and Monitor capabilities when a released
feature consumes them. [Delivery and receipt boundaries](../../adr/0004-delivery-and-state.md#worker-and-delivery)

For v0.0.2, support built-ins only. External definitions would also need
a connector contract, validation and override precedence. Revisit them
with the first use case for an independently supplied runtime.

## Formation reference

Model offerings change frequently, so model and effort selection belongs
to the Role or Member, with an optional model setting on a future Role.
For that feature, `AgentDefinition` records only whether the runtime
accepts a model selection.

Existing Formation v1 files can keep their current strict shape while a
preserved runtime ID is associated with the session at binding time.
If Role-level selection is needed, propose an optional `runtime_id` that
references the catalog by exact ID. For example, a future Role could use
`id = "reviewer"` and `runtime_id = "codex"`. Omission leaves the Role
unconstrained. Parse the optional field with a span and resolve an unknown
ID in the application layer before using the definition. At seating, a Role
constraint must match the observed runtime. Older strict readers would reject
the added field, so decide its Formation schema compatibility in the
change that introduces it. The Formation domain does not need to load
agent definition files or depend on Herdr. [Formation file](../../formation-file.md)

## Disposable validation

Sources and repo contracts above were read. The following results were
executed separately from the product workspace on Linux x86-64 with Rust
and Cargo `1.100.1`, edition 2024, `serde 1.0.229`, `toml 1.2.3+spec-1.1.0`,
and `serde_spanned 1.1.3`. The initial fixtures used the same IDs and names,
with one `native_delivery` enum per definition and no host aliases. They
tested the parser approach before the ordered route model was selected.

The loader first decoded a permissive header containing `Spanned<i64>`.
It required version 1, then decoded a v1 Serde struct with
`deny_unknown_fields`, `Spanned<String>` for name and ID, and
`Option<NativeDelivery>` with kebab-case variants. It rejected empty or
non-ASCII-kebab-case IDs and whitespace-only names. The crate ran
`cargo generate-lockfile --offline` followed by
`cargo test --offline --locked --lib` and
`cargo tree --offline --locked --depth 1`. Nine tests passed, zero failed.

| Case | Observed result |
| --- | --- |
| Claude Code and Codex fixtures | Both loaded with the expected ID, name and enum variant in separate unit tests. |
| Extra `future_key` in version 1 | Rejected with the byte offset at the unknown key. |
| Version 2 with the same unknown key | Rejected as unsupported version at byte offset 10 (line 1, column 11 in the ASCII fixture). |
| Missing version and string version | Both rejected by the header decoder. |
| Whitespace-only name and `Claude_Code` ID | Both rejected at the value span. |
| Unknown route enum value | Rejected during strict decoding. |
| Omitted route | Parsed as `None`. |
| Duplicate `id` key in one file | Rejected by TOML decoding. |

Separately, read-only local version commands returned
`2.1.337 (Claude Code)` for `claude --version` and `codex-cli 0.174.0` for
`codex --version`. This observes the local executables only. Native
delivery, Herdr, live session version matching, a multi-file catalog,
production diagnostics and JSON Schema generation were outside the spike.

For the ordered format, the implementation tests should verify that parsing
preserves route order, rejects duplicate routes and unknown variants, and
treats an omitted route array as empty. Catalog validation should reject
duplicate IDs, unsupported host keys, blank aliases, and duplicate aliases
both within one definition and across definitions in the same host namespace. Delivery tests should verify that a possible
submission prevents the next candidate from receiving input.

## Implementation

- [x] Register `azami-agent-runtime` in the workspace and enforce its dependency boundary.
- [x] Bundle the Claude Code and Codex TOML definitions and add strict, version-aware loading.
- [x] Validate ordered native routes and resolve host aliases with catalog-wide collision checks.

The crate's definition tests cover both bundled files, version-first
diagnostics, unknown keys and route values, invalid IDs and names, and
omitted optional fields. The catalog tests cover declared route order,
the byte range of a repeated route, exact resolution of both embedded
Herdr aliases, and rejection of duplicate IDs, duplicate aliases, and
blank aliases. An alias match still requires live session verification.
Loader and lookup latency have not been measured.
