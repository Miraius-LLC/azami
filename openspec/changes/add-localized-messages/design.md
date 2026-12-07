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

### Embed a shared Fluent catalog

Keep one authoritative catalog in `packages/i18n/locales/`, with UTF-8
Fluent resources named `en.ftl` and `ja.ftl`. Fluent resources describe
one locale each. The `azami-i18n` package embeds both resources at build
time and formats them using `fluent-bundle`. Use stable, namespaced Fluent
IDs such as `cli-server-ready`. Map wire error codes to message IDs in the
renderer. Named values use Fluent variables such as `$address`. Values
are passed to the formatter as data.

| Option | Interpolation and plurals | Coverage checks |
| --- | --- | --- |
| Shared Fluent resources | Named variables and locale-specific plural selectors. Both the Rust formatter and Topcoat read the same source resources. | Parse each resource and compare message IDs and required variables against the renderer contract. Test selector branches as well as plain interpolation. |
| Plain TOML with the workspace parser | Named parameters require a template grammar. Count-neutral text can avoid plural rules in the first release. | Compare both templates and placeholder sets in one record. Topcoat would also need a format adapter or converted resources. |
| rust-i18n | Embeds catalogs and provides variable interpolation. | Requires project-specific parity checks and a separate bridge to Topcoat's Fluent loader. |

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
`messages!("../../../packages/i18n/locales/{locale}.ftl")`. The macro
provides `t!` for the same Fluent IDs, including hyphenated IDs passed
as string literals. Topcoat's catalog source uses `fluent-bundle` 0.16.
This path needs neither generated translation files nor a copied catalog.
[Topcoat localization documentation](https://docs.rs/topcoat/0.12.1/topcoat/l10n/index.html),
[macro path resolution and embedding source](https://docs.rs/crate/topcoat-l10n-grammar/0.12.1/source/src/fluent/messages.rs),
[Topcoat catalog source](https://docs.rs/crate/topcoat-l10n/0.12.1/source/src/fluent/catalog.rs).

Use Topcoat's `accept_language` in a request layer. It orders valid tags
by preference, keeping header order for ties and skipping wildcard and
zero-weight entries. Resolve the first resulting browser tag using the
shared language normalization and English fallback. Put that locale in
the request context before rendering and set the page's `lang` attribute.
Serve localized pages with `Vary: Accept-Language` when they are cacheable.
The Web presentation layer is an Azami API client even when its HTML is
server-rendered. It translates API error facts for each request. The
`apps/server` API and operational logs remain locale-independent.
[Topcoat header parser source](https://docs.rs/crate/topcoat-l10n/0.12.1/source/src/request.rs).

### Resolve one language per rendering context

Select the first nonempty setting, then normalize that value. Trim
whitespace, strip POSIX encoding and modifier suffixes, and split at the
first region or script separator (`_` or `-`). Compare the primary
language case-insensitively against `en` and `ja`. Values such as
`C.UTF-8`, `POSIX`, and unsupported languages resolve to English at the
winning source. An empty value allows the next source to apply.

The picker uses the same resolver with the settings available to its
invocation.
Read `lang` from the user configuration layer only, honoring
`XDG_CONFIG_HOME` when it overrides the default directory. The server configuration reader accepts the key in the user layer and
ignores it for server behavior. Keep a separate user-layer schema around
the common settings so `lang` is rejected as an unknown key in system
and project files, including an explicit `--config` project override.

Use the POSIX message locale order for the desktop fallback. Read the
specified environment variables directly. The native lookup in
`sys-locale` would introduce an extra preference source when the
specified variables are absent. The Web presentation layer uses the
request's browser preference in place of the OS locale variables. Server
startup settings do not supply a Web display language.
[Locale environment precedence](https://man7.org/linux/man-pages/man3/setlocale.3.html),
[sys-locale 0.3.2](https://crates.io/crates/sys-locale/0.3.2).

### Build localized help before the full parse

1. Use a bootstrap read of the global `--lang VALUE` or `--lang=VALUE`
   option before help or validation. Share the argument definition,
   respect the argument terminator and option-value boundaries, and defer
   malformed invocations to the full parser.
2. Resolve the locale. Walk the clap command tree by stable command and
   argument IDs. Fill `about`, `long_about`, `help`, `long_help`, and
   examples with catalog messages. Use a localized `help_template`,
   argument headings, and the subcommand heading. Keep clap-generated
   usage syntax and command and option names.
3. Run the full parser with that command tree. Keep `--help` and
   `--version` on the success path. Map parser failures to the existing
   typed CLI reports and render their prose from the catalog.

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

### Keep localization dependencies on client surfaces

Place the Herdr picker renderer in `apps/cli`. The Herdr plugin's UI
manifest calls the CLI for picker actions, as it does for other UI
actions. The launcher and hook registration stay in `plugins/herdr`.
Allow `apps/cli` and the future `apps/web` renderer to depend on
`azami-i18n`. The package has no workspace dependencies. Keep it out
of `apps/server` and its transitive workspace dependencies, including
`packages/core` and `packages/plugin-api`. Encode the allowed edges
and a server reachability rejection in xtask. Record the client edges
in [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules).

Expose a versioned public Rust API from `azami-i18n` for locale selection,
validated catalog construction, and rendering a message key with named
values. Apply semantic versioning to the API and the supported catalog
format. Plugin authors may embed their own resources and use the API in
their presentation code. Keep the bundled catalog private and keep the
public hook and wire contracts in `azami-plugin-api`. Explain in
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
and use a generic localized diagnostic with the original code when a new
server code is unknown to an older client. Never send raw driver errors or
secrets as interpolation values. Renderers escape values for the target
surface.

Derive CLI classification, retry safety, next commands, and exit status
from the existing typed failure mapping. Render terminal prose in the
chosen language and JSON prose from the English entry. Both use the same
message identity and arguments. Fields, identifiers, and commands keep
their canonical shape. Logs use the existing English representation
independently of the selected display language. This preserves the
[CLI conventions](../../../docs/conventions/cli.md#agent-first-interface)
and permits multiple client languages on one server.

## Risks and trade-offs

- A missing key or a placeholder typo could leave a surface incomplete.
  Validate the complete list of required message keys and both templates
  at build time. Parse both Fluent resources, reject missing and duplicate
  message IDs, and compare variable references across both languages
  with the declared argument sets. Include selector arms in the check
  and exercise formatting in both languages. When Web localization lands,
  also use Topcoat's translation checker for keys called by `t!`.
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
