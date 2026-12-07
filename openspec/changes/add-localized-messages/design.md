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
| Display language | Each client resolves `--lang`, `AZAMI_LANG`, the user's `lang` setting, and its locale preferences. In Web rendering the browser supplies the preference. | Azami-authored CLI, picker, and Web UI text. |
| Communication language | Repository policy in `azami.toml`, `language.communication`. | Message bodies, Assignment text, and reports in that repository's Formation. |
| Artifact language | Repository policy in `azami.toml`, `language.artifact`. | Code, comments, documentation, and commit messages. |

The shared configuration change, `add-shared-config`, owns repository
language policy storage. The table names the policy fields its consumers
use. Shared configuration also owns the file location and its relation
to project operational settings, including precedence, unknown-key
validation, and `config explain`. Its implementation updates the
Configuration section of the CLI conventions. Member guidance and
Message handling obtain the policies through their own adapters.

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
`ja.ftl`. The CLI embeds both resources at build time and passes them
to `azami-i18n`, which formats them using `fluent-bundle` 0.16 directly.
Apply stable surface prefixes such as `cli-status-help`,
`picker-select-formation`, and `web-run-summary`. Each adapter owns its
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

Use Topcoat's `accept_language` in a request layer. It orders valid tags
by preference, keeping header order for ties and skipping wildcard and
zero-weight entries. Match its ordered preferences against `en` and
`ja`, normalizing regional tags to the supported primary language.
Choose English when none match. Put that locale in
the request context before rendering and set the page's `lang` attribute.
Serve localized pages with `Vary: Accept-Language` when they are cacheable.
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

Read the display `lang` through `azami-config` from the user
configuration layer. Use
`$XDG_CONFIG_HOME/azami/config.toml` when `XDG_CONFIG_HOME` is an absolute
path and `~/.config/azami/config.toml` otherwise. The server accepts the
key in the user layer and ignores it for server behavior. Use a separate
user-layer schema around the common settings. System and project files,
including an explicit `--config` project override, reject `lang` as unknown.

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
   misplaced options, and the `--` terminator.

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

### Make message data and localization reusable

Use `packages/messages` (`azami-messages`) for locale-free message keys
and named scalar values. It has no workspace dependencies.
Use `packages/i18n` (`azami-i18n`) for language selection, validation
of caller-supplied catalogs, and formatting. It may depend on
`azami-messages` as its only workspace dependency. Both APIs use generic
keys and values. Formation, Run, Role, and Herdr vocabulary, types, and
delivery behavior belong to the code that uses those APIs.

Permit the CLI and future Web renderer to use both packages. The
protocol adapter may map server error codes and values to the
locale-free message data package. The API server and its dependencies
remain independent of `azami-i18n`. The Herdr UI manifest invokes the
CLI picker. The renderer stays in `apps/cli`. The launcher, pane
integration, and hook registration stay in `plugins/herdr`.

Add the allowable edges to xtask and assert that neither reusable
package can reach `domain/formation` or `plugins/herdr`. Reject direct
and transitive server paths to `azami-i18n`. Record these edges and
constraints in
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
during implementation.

Expose versioned public Rust APIs for generic keys and values in
`azami-messages`, and locale selection, validated catalog construction,
and formatting in `azami-i18n`. Apply semantic versioning to both APIs
and to the supported catalog format. A future feature can use either API
with its own message keys and resources. External plugin authors may embed their own resources and use
the API in their presentation code. The bundled Herdr plugin keeps its
existing dependency boundary and obtains picker rendering through the CLI. Keep the bundled catalog private and keep the
public hook and wire contracts in `azami-plugin`. Explain in
[ADR 0006](../../../docs/adr/0006-plugins.md#hooks-and-manifest) that this
optional presentation library is independent of the required plugin
contracts. External plugins remain language-agnostic processes.

When external plugin presentation is added, the host supplies its
resolved `en` or `ja` as an optional `display_locale` field in the
versioned presentation request. A plugin uses that value to render
host-visible messages. With an older host that omits the field, a plugin
uses English for responses in that context. An older plugin can continue
to return structured data. Keep this metadata out of operational hook
inputs and server error facts. Document and test the handoff with the
future external presentation protocol.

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

## Migration plan

An installation without a language setting follows its locale and defaults
to English when no supported language resolves. Deployment requires no
ledger migration. Rollback to a version that rejects unknown configuration
keys requires removing the optional `lang` entry before restarting.
