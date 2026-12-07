# Design

## Context

The CLI owns human-facing help and failure reports. The
[CLI failure contract](../define-cli-failures/specs/cli-failures/spec.md)
gives failure kinds stable codes, retry decisions, next commands, and exit
statuses. Localization changes the presentation of that record. The two
renderings describe the same failure and supply the same corrective action.

## Goals and scope

Ship CLI and Herdr Formation picker localization in v0.0.2. Define the Web
UI integration point for later use. The catalog covers Azami-authored
language, including help descriptions, prompts, labels, statuses, and
diagnostics. User content, command and flag spellings, and protocol
identifiers pass through as data.

## Decisions

### Keep display, communication, and artifact language separate

| Policy | Owner and input | Applies to |
| --- | --- | --- |
| Display language | Each client resolves `--lang`, `AZAMI_LANG`, the user's `lang` setting, and its locale preferences. Web rendering uses a viewer preference, then the browser preferences. | Azami-authored CLI, picker, and Web UI text. |
| Communication language | Effective `language.communication` policy. | Message bodies, Assignment text, and reports in that repository's Formation. |
| Artifact language | Effective `language.artifact` policy. | Code, comments, documentation, and commit messages. |

The [shared configuration key registry](../add-shared-config/keys.md)
defines the sources for `lang`, `language.communication`, and
`language.artifact`. A repository can supply the last two keys through
its `[language]` table. Use the resolved policy from shared configuration
even when another allowed layer supplies the value. Shared configuration
owns source precedence, validation, and `config explain`. Member guidance
and Message handling obtain the policies through their own adapters.

The display setting uses `lang` in the user configuration. The CLI
passes the display preference provided by `azami-config` to the
localization resolver. Only the consumers of repository policies read
those policies.

Localization handles display language. It passes through Message bodies,
Assignment text, reports, names, and other user content verbatim.
People using the same repository can choose different display languages
while operating under the same communication and artifact policies.

### Embed a shared Fluent catalog

Keep one authoritative Azami product catalog in the repository-level
`locales/` directory, with UTF-8 Fluent resources named `en.ftl` and
`ja.ftl`. The CLI and Worker embed the resources at build time and
supply them to `azami-i18n`, which formats them using `fluent-bundle` 0.16
directly. Apply stable surface prefixes such as `cli-status-help`,
`picker-select-formation`, `worker-member-guidance`, and `web-run-summary`. Each adapter owns its
message keys and decides how to map its data to those keys. Named values
use Fluent variables such as `$address` and are passed in as data.

Use the product catalog for Azami-authored wording, including the
adapter-owned labels for Formation roles. Keep that content outside the
reusable packages. The Herdr adapter owns pane delivery, and the
Formation adapters own domain values and their mapping to labels.
External plugins supply their own resources for the same renderer.

| Option | Interpolation and plurals | Coverage checks |
| --- | --- | --- |
| Shared Fluent resources | Named variables and locale-specific plural selectors. Both the Rust formatter and Topcoat read the same source resources. | Parse each resource and compare message IDs and required variables against the renderer contract. Test selector branches as well as plain interpolation. |
| Plain TOML with the workspace parser | Named parameters require a template grammar. Count-neutral text can avoid plural rules in the first release. | Compare both templates and placeholder sets in one record. Topcoat would also need a format adapter or converted resources. |
| rust-i18n | Embeds YAML, JSON, or TOML maps and provides variable interpolation. Its standard loader does not read FTL. | Requires project-specific parity checks and a separate Fluent conversion path. |

Use Fluent so the CLI, picker, and future Web UI consume the same files.
Share Fluent message values and named variables. Use standard Fluent
selectors for counted text, with an explicit default branch. Keep
Topcoat-specific number and date formatting in the Web UI until the
formatters are proven equivalent for shared messages. ICU4X plural rules
provide building blocks and still require a message catalog.

The library comparison uses
[fluent-bundle 0.16.0](https://crates.io/crates/fluent-bundle/0.16.0),
[fluent-templates 0.15.1](https://crates.io/crates/fluent-templates/0.15.1),
[rust-i18n 4.2.4](https://crates.io/crates/rust-i18n/4.2.4), and
[icu_plurals 2.4.0](https://crates.io/crates/icu_plurals/2.4.0).
The latter three had 2026 releases.
[Fluent selector syntax](https://projectfluent.org/fluent/guide/selectors.html).

### Reuse the same resources in the Topcoat Web UI

The future Web UI renders HTML in `apps/web` using Topcoat. Enable
`l10n-fluent` there. Topcoat 0.12.1's `messages!` matches a locale in
the resource path, resolves a path beginning with `../` from the file
containing the invocation, and embeds the matched files. From
`apps/web/src/lib.rs`, use
`messages!("../../../locales/{locale}.ftl")`. The macro
provides `t!` for the same Fluent IDs, including hyphenated IDs passed
as string literals. Topcoat's catalog source uses `fluent-bundle` 0.16.
Use Topcoat's default `discover` feature to register the macro's catalog.
A Linux probe rendered one embedded Japanese help message through both
a clap-derived command and Topcoat after the fixture was removed from the
runtime path. Verify cross-crate paths and standalone source packaging
when wiring the Web renderer.
[Topcoat localization documentation](https://docs.rs/topcoat/0.12.1/topcoat/l10n/index.html),
[macro path resolution and embedding source](https://docs.rs/crate/topcoat-l10n-grammar/0.12.1/source/src/fluent/messages.rs),
[Topcoat catalog source](https://docs.rs/crate/topcoat-l10n/0.12.1/source/src/fluent/catalog.rs).

Resolve the Web viewer's explicit presentation preference first. Normalize
it to a supported primary language, falling back to English for an
unsupported explicit value. With no explicit preference, use Topcoat's
`accept_language` in a request layer. It orders valid tags
by preference, keeping header order for ties and skipping wildcard and
zero-weight entries. Match its ordered preferences against `en` and
`ja`, normalizing regional tags to the supported primary language.
Choose English when none match. Put that locale in
the request context before rendering and set the page's `lang` attribute.
For cacheable browser-negotiated pages use `Vary: Accept-Language`.
Prevent shared caching across viewers when an explicit preference
affects the response.
The Web presentation layer is an Azami API client even when its HTML is
server-rendered. It translates API error facts for each request. The
`apps/server` API and operational logs remain locale-independent. Web
requests get no language overrides from the host process's environment
or configuration. [Topcoat header parser source](https://docs.rs/crate/topcoat-l10n/0.12.1/source/src/request.rs).

### Resolve one language per rendering context

Check the leading `--lang` option, `AZAMI_LANG`, and the user config's
`lang` in that order. The first nonempty explicit setting wins. Normalize
its primary language by trimming whitespace, stripping encoding and
modifier suffixes, and accepting `_` or `-` as separators. An unsupported
explicit setting, including C/POSIX, chooses English.

Without an explicit setting, use `sys_locale::get_locales()` from
`sys-locale` 0.3.2. Walk the returned preferences in order, selecting the
first one that normalizes to `en` or `ja`. Skip unsupported tags and
C/POSIX in this list. Fall back to English if none match. On Linux the
crate reads the ordered `LANGUAGE` entries first, followed by `LC_ALL`,
`LC_MESSAGES`, and `LANG`. On macOS it reads the OS preferred-language
list. Azami uses this candidate order even when a Linux locale variable
is set to C. GNU gettext ignores `LANGUAGE` under the C locale. Scripts
can set `AZAMI_LANG=en` to select English presentation explicitly.
The Web presentation
layer uses the request's browser preferences in the OS input slot.
[Linux locale source](https://docs.rs/crate/sys-locale/0.3.2/source/src/unix.rs),
[macOS locale source](https://docs.rs/crate/sys-locale/0.3.2/source/src/apple.rs),
[GNU gettext LANGUAGE handling](https://www.gnu.org/software/gettext/manual/html_node/The-LANGUAGE-variable.html).

Consume the display preference returned by `azami-config` under the
`add-shared-config` contract. An absent preference permits OS lookup.
If that lookup of the configured preference fails, render English and
leave the invoked command's operational configuration handling in place.

### Build localized help before the full parse

1. Read `args_os()` once. Bootstrap the optional `--lang VALUE` or
   `--lang=VALUE` prefix immediately after the executable name. The flag
   belongs to the root command and must precede other arguments. Use
   `AZAMI_LANG` for invocations that need language selection without a
   root prefix. Keep the original arguments for clap validation.
2. Resolve the locale, then construct the tree with `Cli::command()`
   from clap derive. Walk its stable command and argument IDs. Fill
   `about`, `long_about`, `help`, `long_help`, and examples with catalog
   messages. Use a localized `help_template`, argument headings, and
   subcommand heading. Keep clap-generated usage and literal names.
3. Call `try_get_matches_from` and then `Cli::from_arg_matches`. Keep
   help and version on the success path. Route parse failures through
   the typed CLI failure mapping. Check missing values, repeated or
   misplaced options, and the `--` terminator. Enforce placement even
   if clap accepts a root option after another root option. For example,
   if a root `--json` flag is added, `azami --json --lang ja`
   must produce a usage error without selecting Japanese.

The current [clap builder](https://docs.rs/clap/4.6.10/clap/builder/struct.Command.html)
supports customizing the template, descriptions, and headings. Supply
localized descriptions for built-in help and version entries while
retaining their actions. A localized template alone would leave default
argument headings in English. An external formatter such as
[clap-i18n-richformatter 0.3.2](https://crates.io/crates/clap-i18n-richformatter/0.3.2),
released in 2026, would also add a Fluent catalog and a formatter
dependency. Builder-based help keeps command metadata and translation
validation in Azami's existing paths. Upstream tracks native localization
in [clap issue 380](https://github.com/clap-rs/clap/issues/380).

### Make message values and localization reusable

Use `packages/i18n` (`azami-i18n`) for locale-independent message keys and
named scalar values, locale selection, catalog validation, and formatting.
Its public API uses generic data and takes a locale and catalog from its
caller. It has no workspace dependencies. Formation, Run, Role, and
Herdr vocabulary, types, and behavior stay in the consumers. Keep the
handoff and evidence interface in `azami-message`.

The i18n dependency edges are:

```mermaid
flowchart LR
    CLI["apps/cli (CLI and picker)"] --> I18n["packages/i18n"]
    Worker["apps/worker"] --> I18n
    Web["apps/web (future localized UI)"] --> I18n
```

The protocol carries locale-independent fields. Its consuming adapters
convert them to generic i18n values. The API server and its transitive
dependencies remain independent of `azami-i18n`. The Herdr UI manifest
invokes the CLI picker. The launcher, pane integration, and hook
registration stay in `plugins/herdr`.

Update xtask's dependency rules for these client edges and verify that
`azami-i18n` has no workspace dependency path, including to
`domain/formation` or `plugins/herdr`. Reject direct and transitive API
server paths to `azami-i18n`. The assembly binary can link client and
server components. Record the rule and its scope in
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
during implementation.

Apply semantic versioning to the public Rust API and supported catalog
format. Document an optional Cargo Git dependency pinned to an Azami
release tag for standalone Rust plugins outside the Azami workspace.
The crate stays unpublished on registries. External callers supply their
own keys and resources. Keep the product catalog outside the library's public API. Record this
distribution path in ADR 0002 and the
[public plugin contracts](../../../docs/adr/0006-plugins.md#hooks-and-manifest).
Bundled plugins keep their workspace dependency rules and the Herdr
plugin obtains picker rendering through the CLI. External plugins
communicate through the versioned JSON protocol and can render messages
with libraries in their own language.

When external plugin presentation is added, the host supplies its
resolved `en` or `ja` as an optional `display_locale` field in the
versioned presentation request. A plugin uses that value to render
host-visible messages. With an older host that omits the field, a plugin
uses English for responses in that context. An older plugin can continue
to return structured data. Keep this metadata out of operational hook
inputs and server error facts. Document and test the handoff with the
future external presentation protocol.

### Render Member guidance before handing off a Message

The Worker reads the Run's communication tag from the start Event owned
by `extend-run-lifecycle`. It reads the message key and named arguments
for Azami-authored seating notices and shared Assignment instructions
from the Delivery record owned by `add-message-delivery`. The Worker
embeds the shared product catalog and passes it to `azami-i18n` to render
guidance using the recorded Run tag.
Changes to the effective communication policy affect later Runs. Display language and
artifact language do not enter this rendering path. The server supplies
the recorded facts and keeps API errors, Receipts, and logs independent
of language. For a Run recorded before the communication tag was
introduced, or whose recorded tag resolves to no supported language,
use English for Azami-authored guidance. Leave the historical
Run record and submitted body intact.

A key used in persisted guidance and its required argument names and
types remain supported for as long as the corresponding Delivery records
are readable. A change to an argument contract uses a new key. The
Worker defers before handoff when it cannot decode the guidance or when
the key is unknown, a required value is missing, or a value has the wrong
type. It returns a structured failure reason through the Delivery path
without sending a partial envelope or changing the record's input.
Retry requires a compatible Worker or corrected input and follows the
Delivery change's retry contract.

The Worker uses the envelope defined by `add-message-delivery`: rendered
shared guidance when applicable, the submitted body verbatim, then a
separately framed correlation token bound to the Delivery and session.
The body retains its original line endings. The token stays outside the
stored Message body. Runtime selection and pane handoff stay in the
Message and adapter paths.

Use the same rendered envelope for the native Claude Code and Codex
routes in v0.0.2 acceptance. The Herdr route requires a host-enforced
expected-session precondition, tracked by the delivery change as an
upstream dependency. If the host lacks that capability and no native
route can hand off, the delivery path records a visible deferral and
notifies the coordinator. The notification's framing and language policy
belong to `add-message-delivery`. Render the recorded outcome in status
and inbox views from its typed facts using the viewer's display language.

For seating, Run start, and Run end, localize the label for the actor
recorded by the lifecycle Event. Preserve the identity and actor kind
provided by `extend-run-lifecycle`, which owns the actor provenance and
lifecycle Events. Use the [Operator and coordinator Member terminology](../../../CONTEXT.md#formation)
from the domain glossary and preserve the separation described by
[ADR 0008](../../../docs/adr/0008-separate-formation-from-integration.md).
`connect-workers-to-server` owns Member token issuance and binding to
the Worker-verified pane and session.

### Transport error facts and render them at the edge

For an application error, the server returns a canonical code and named,
typed interpolation values approved for display. Transport status continues
to follow its existing contract. The server keeps operating logs in
English. Renderers resolve the code to a catalog entry, apply the values,
and use a generic localized diagnostic with the original code when a
server code is unknown or a required interpolation value is missing or
has an incompatible type. Never send raw driver errors or
secrets as interpolation values. Renderers escape values for the target
surface.

Derive CLI classification, retry safety, next commands, and exit status
from the existing typed failure mapping. Render terminal prose in the
chosen language and JSON prose from the English entry. Both use the same
message identity and arguments. Fields, identifiers, and commands keep
their canonical shape. Use `set_use_isolating(false)` for the terminal and
JSON Fluent bundles so formatting adds no directional marks around
interpolated literal values. Keep corrective command strings as typed data.
Logs use the existing English representation
independently of the selected display language. MCP exposes canonical
English machine output. This preserves the
[CLI conventions](../../../docs/conventions/cli.md#agent-first-interface)
and permits multiple client languages on one server.

## Risks and trade-offs

- A missing key or a placeholder typo could leave a surface incomplete.
  Validate the complete list of required message keys and both templates
  at build time. The product catalog checks parse both Fluent resources,
  reject missing and duplicate message IDs, and compare variable
  references across both languages with the adapters' declared arguments. Include selector arms in the check
  and exercise formatting in both languages. When Web localization lands,
  run `topcoat l10n check` for Web `t!` lookups. Missing Web translations,
  required variables, and unresolved references fail that check.
  CLI-only keys may appear as unused warnings in Topcoat's report. The
  shared catalog check still requires their translations in both languages.
- An early clap exit could bypass language selection. Exercise help,
  parse failures, and successful commands through the real binaries.
- Clients and the server may be upgraded separately. Keep transport
  status and identifier semantics stable. Test a newer error code against
  the generic display path of an older client.

## Verify latency and record the decision

Measure CLI help from process launch through output completion, with
separate English and Japanese samples. Apply the CLI budget to each
language, using the same baseline invocation for both.
Measure Worker guidance from decoded ledger facts through assembly of
outbound bytes, before the adapter call. Compare the CLI baseline and
candidate with the same invocation and capture output and exit status.
Compare Worker rendering with an equivalent pre-rendered baseline using
the same Delivery fixture, body bytes, and token. Verify byte equality
for the Worker fixture and CLI contract parity. Record any intended
differences in help prose.

Pin revisions, fixture digests, machine and toolchain, release profile,
cache state, and load. Measure one run at a time. Start with 30 A/A
samples per side, then alternate at least 30 A/B samples per side.
For Worker rendering use the median user-space retired instructions
per envelope as the primary metric, measured with `perf stat -e
instructions:u`. Subtract the paired pre-rendered baseline to report
the added work in instructions per envelope. Use elapsed milliseconds
at p50, p95, and p99 for CLI output completion and as supporting
evidence for Worker rendering. Report sample counts and A/A spread.
Investigate before adopting the implementation if a reproducible
regression exceeds 5 ms at CLI p95 or if Worker rendering adds more than
100,000 retired instructions per envelope. These initial budgets bound
the added work before process exit or handoff. Effects within baseline
variation are inconclusive. If counters are unavailable, leave the
Worker CPU result unmeasured. Record the results under
`docs/experiments/` and link the matching decision record. Web
request latency belongs to the future localized Web implementation.

## Migration plan

An installation without a language setting follows its locale and defaults
to English when no supported language resolves. The stored v1 Event
payloads remain readable with their original shapes. The lifecycle and
Message delivery changes own the new records and their persisted
contracts. Each new Event kind starts at `schema_version = 1`. Before
enabling new writes, deploy readers for the existing and new Event
kinds and Workers that understand the guidance contract. A rollback
after new writes requires readers that can still decode those records.
Rollback to a version that rejects unknown configuration keys
requires removing the optional `lang` entry before restarting.
