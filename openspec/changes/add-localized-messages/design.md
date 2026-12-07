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

### Embed one UTF-8 catalog

Keep one UTF-8 TOML file at `packages/i18n/messages.toml`. The
`azami-i18n` package embeds it at build time. Each entry uses a stable, namespaced message
key and declares its named parameters once. Every entry has nonempty
`en` and `ja` templates. Templates interpolate `{name}` and may reorder
the names for the target language. A name refers to a value supplied by
the caller. Interpolation treats values as text and never parses them as
templates.

CLI and picker render from the embedded catalog. The Web UI can build its
browser asset from the same source when it adds a renderer. Embedding
keeps installed renderers self-contained and lets one check reject
incomplete translations before release. Use count-neutral messages such
as "Messages: {count}" for v0.0.2. If a future surface needs grammatical
plural selection, it can evaluate a richer catalog format.

| Option | Interpolation and plural handling | Coverage checks |
| --- | --- | --- |
| Plain TOML with the workspace TOML parser | Named parameters with a small template grammar. Use count-neutral messages. | Validate each key, both templates, and both placeholder sets from one record. |
| Fluent | Named variables, selectors, and locale-specific plural rules. Each locale uses a Fluent resource. | Parse each resource. Compare message IDs and variables across locales and exercise selector branches. |
| rust-i18n | Compiles embedded translation data and supports variable interpolation. A complete two-language catalog still needs azami-specific checks. | Parse source entries and require both locales and matching variable sets. |

Use plain TOML for the v0.0.2 catalog. Its syntax covers the planned
messages and keeps translation completeness and parameter parity in one
check. Fluent would be useful once translations require grammatical
selectors or inflection. ICU4X plural rules are a component for that use
case and would still need a message catalog and formatter.

The options were compared using [fluent-bundle 0.16.0](https://crates.io/crates/fluent-bundle/0.16.0),
[fluent-templates 0.15.1](https://crates.io/crates/fluent-templates/0.15.1),
[rust-i18n 4.2.4](https://crates.io/crates/rust-i18n/4.2.4), and
[icu_plurals 2.4.0](https://crates.io/crates/icu_plurals/2.4.0).
The latter three had 2026 releases. Fluent selectors are specified in the
[Fluent guide](https://projectfluent.org/fluent/guide/selectors.html).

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
`XDG_CONFIG_HOME` when it overrides the default directory. The server
configuration reader accepts the shared user key without using it for
server behavior. System and project configuration retain their existing
roles for server settings.

Use the [POSIX message locale order](https://man7.org/linux/man-pages/man3/setlocale.3.html)
for the desktop fallback. The future Web UI uses the
[browser's preferred language](https://html.spec.whatwg.org/multipage/system-state.html#language-preferences)
for that slot. A browser uses only the inputs available in its own rendering
context. The server host's environment and config cannot set a browser
user's language. Use the specified POSIX variables directly. The
[sys-locale 0.3.2](https://crates.io/crates/sys-locale/0.3.2) platform
lookup, released in 2024, can also use native OS preferences. Adding it
would introduce an extra source when the specified variables are absent.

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

Allow `apps/cli`, the Herdr picker, and the future `apps/web` renderer
to depend on `azami-i18n`. The package has no workspace dependencies.
Keep it out of `apps/server` and its transitive workspace dependencies,
including `packages/core` and `packages/plugin-api`. Encode the allowed
edges and a server reachability rejection in the existing xtask dependency
check. Update the dependency rules in
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
with the client-side Herdr exception when the package is implemented.

Expose a small public Rust API from `azami-i18n` for locale selection,
validated catalog construction, and rendering a message key with named
values. Allow external Rust plugins to embed their own English and
Japanese catalog using the same format and validation, and to render
with the locale of their presentation context. Plugin catalogs are
independent of the bundled catalog and use plugin-owned message keys.
Keep hook and wire contracts in `azami-plugin-api`. The plugin protocol
does not expose bundled keys, catalog internals, or a locale negotiation
requirement.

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
  at build time. Parse placeholders and compare their names with the
  declared parameter set in both languages, allowing order to differ.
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
