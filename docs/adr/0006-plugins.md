# 0006 — Plugins

## Context

Azami needs extensions that can react to events, adjust selected values,
and integrate with the tools agents use. An operator needs to know what
an extension will run, where it will run, and what access it requires
before enabling it.

## Decision

The workspace provides the public Rust hook contract in `packages/plugin`
and the hook runtime in `packages/core`. The bundled Herdr provider uses
this contract to register a server startup action. The Herdr UI manifest,
activation and installation lifecycle, and external plugin wire protocol
remain planned.

[ADR 0018](0018-keep-azami-independent-of-host-plugins.md) decides which
capabilities belong to a host plugin and which to Azami.

### Hooks and manifest

The design has two kinds of named hooks, following the WordPress model.

- **Actions** react to Events. v0.0.2 exposes the Server startup action.
  Member loss and Delivery Receipt actions are proposed hook points.
- **Filters** are planned. A filter receives a value such as a Message or
  a Node placement and returns the value the core uses.

Plugins depend only on the public hook and versioned wire contracts. They
extend Azami through these contracts without patching the core.

The planned `azami-plugin.toml` manifest declares its ID, version,
minimum Azami version (`min_azami_version`), supported platforms,
execution location (`runs_on`, either `server` or `node`), hooks, filters,
and required permissions. Each filter declares a `timeout` and an
`on_error` policy. The policy is `pass` to continue or `block` to stop the
operation when the filter fails.

### Loading and activation

Phase 1 calls for bundled plugins to use the same manifest and hooks as
other plugins. In v0.0.2, the Rust provider at `plugins/herdr` is compiled
into Azami and uses the public hook contract. Its manifest and registration
lifecycle are planned.

Phase 2 adds user-authored drop-in plugins under
`~/.config/azami/plugins/<id>/`. These plugins can be written in any
language. Azami launches them as external processes and exchanges
versioned JSON messages with them.

The planned plugin registry tracks installations. Installation and
permission to run are separate steps. A plugin runs only after the
user confirms enablement, because a server-side filter can stop a
delivery. `azami setup` is the combined first-run workflow; a confirmed
setup selection uses the same lifecycle implementation as the focused
commands.

The ongoing management command family is `azami config plugin`
(decided 2026-12-20). `enable <id>` activates or repairs the integration.
`disable <id>` deactivates it while keeping its registration and
settings. `remove <id>` removes its managed registration. All three
reconcile the declared skill through the shared installer. Disable
and remove preserve locally edited files. The planned `list` command
inspects installed plugins.

### Localization in standalone Rust plugins

A standalone Rust plugin can opt in to `azami-i18n` as a Cargo Git
dependency. Replace `<release-tag>` with a published Azami release tag
that contains `packages/i18n`. The crate is distributed as source in the
Azami repository.

```toml
[dependencies]
azami-i18n = { git = "https://github.com/Miraius-LLC/azami", tag = "<release-tag>" }
```

Supply the plugin's own Fluent resources to `Catalog::new` for each
supported language. Render a message key with `Catalog::render` and
pass argument names and `MessageValue` values from the plugin.
This optional renderer runs in the plugin process. External plugins
continue to use the versioned JSON wire contract regardless of their
language or renderer. Bundled plugins follow the
[workspace dependency rules](0002-layout-and-boundaries.md#workspace-dependency-rules).

### Installation and updates

In v0.0.2, `azami install hooks` and `azami uninstall hooks` managed
Delivery Receipt hooks. From the v0.0.3 cutover, `azami hooks install` and
`azami hooks uninstall` manage
[Delivery Receipt hooks](../architecture/agent-and-shell-integration.md#delivery-receipt-hooks).
The plugin manager and its lifecycle below are planned.

Azami-owned role skills use the concrete `azami skills install/status/uninstall/show`
flow described in the [agent integration guide](../architecture/agent-and-shell-integration.md#bundled-role-skills).
`skills install` explicitly updates unchanged owned files to the bundled revision;
starting a new binary does not automatically modify skills. This specific flow
supersedes the generic planned update/reconciliation policy below for Azami-owned
skills. Third-party plugin lifecycle remains planned.

Future external package acquisition and updates may use
`azami install <target>` and `azami update <target>`, for example with a
local plugin directory or a GitHub source. The bundled integration
uses the [plugin management commands](#loading-and-activation) for
activation, disablement and removal. Its files ship with Azami.

When the bundled Herdr integration is enabled, the host registers
its UI manifest and installs its declared skill in the selected
agent destinations. The host records ownership, reconciles unchanged
files on an explicit update, and removes unchanged owned files on
disable or removal. These operations run during confirmed setup or
explicit plugin management. Starting an Azami binary does not
modify installed skills.

External plugin updates skip any version whose `min_azami_version` is
higher than the installed Azami version. When an update expands the
required permissions, such as extending execution from a node to the
server, the plugin requires explicit enablement again.

## Alternatives

- **Load third-party dynamic libraries into the host process.** This
  would make third-party plugins depend on a native ABI and run in
  Azami's address space. External processes use the same versioned
  message contract across languages and keep third-party code outside
  the host process.
- **Compile all plugins into Azami.** This works for officially bundled
  Rust plugins. It ties every user extension to a rebuild of the binary,
  while an external process can be installed and updated independently.
- **Allow plugins to patch core code.** This would require plugins to
  follow internal implementation changes. Named hooks give the core
  explicit places to hand off an event or accept a transformed value.
- **Enable every plugin on discovery or installation.** This reduces the
  number of setup steps but lets newly discovered code affect deliveries
  before the operator has approved its access.

## Open questions

- Which permissions appear in the public manifest, and how are they
  enforced for bundled and external plugins?
- How do external processes negotiate wire protocol versions, and which
  changes are compatible across Azami releases?
- How are compatible plugin versions discovered and verified when
  installing or updating from a remote source?
