# 0018 — Keep Azami independent of host plugins

**Status** Accepted (2026-12-20).

## Context

Azami started with Herdr as the place where agents run, so Herdr names
and pane assumptions spread into the CLI, Worker, setup, skills and
documentation. The crate graph stayed acyclic while knowledge crossed the
boundary in both directions. Left alone, Azami would become usable only
together with Herdr.

## Decision

This section describes the boundary that Azami commits to reach.
[Scope and current state](#scope-and-current-state) describes what remains.

Azami works as a command-line product without any host plugin. A *host* in
this record is a terminal host, such as Herdr, where agents run. A host
plugin adds a place to work from and is never a prerequisite. Azami and a
plugin do not depend on each other. Both depend on the public contract in
`packages/plugin`.

### Decide ownership with one question

**Should this work without the host?**

- If it should, Azami owns it. Provide it through CLI commands or services
  that the CLI starts.
- If it cannot work without the host, the plugin owns it.

Many features have both parts. Split the feature first, then ask the
question of each part. Observing, operating and displaying in the host
belong to the plugin. Decisions, recorded state and the CLI entry belong
to Azami.

| Feature | Azami | Plugin |
| --- | --- | --- |
| Choosing a Member in a picker | Eligible targets, authorization and seating | Host panes, keys and rendering |
| Starting Codex | Launch, conversation and proof of ownership | Opening a pane and reporting its foreground process |

### Rules

1. **Dependency direction.** Azami crates and plugins depend on the
   public contract. The `azami` executable alone selects and wires a
   bundled plugin. It holds no plugin policy.
2. **Neutral contract.** The public contract describes targets, facts and
   optional host operations. It names no host product and no agent product.
   Host-specific types and settings stay in the plugin.
3. **Neutral core.** Outside that wiring, commands, arguments,
   configuration, environment variables, error codes, localized text, core
   skills and core documentation name no host and assume no panes. Use
   *target* for an eligible execution endpoint and *seat* for an authorized
   placement.
4. **Trust stays in Azami.** The plugin reports what it observes. Azami
   verifies the agent and decides seats, Delivery and recorded state.
5. **Failure stays local.** Losing a host or its plugin leaves CLI-owned
   agents, their seats and the Worker working.
6. **Skills stay separate.** A host-only skill ships in the plugin
   directory and is installed with the plugin. Core skills do not teach
   host operations.
7. **Setup offers, the user chooses.** Interactive setup offers an
   optional plugin for explicit confirmation. General `azami setup --yes`
   leaves activation unchanged. After setup, use `azami plugin install`
   (`add`, `update`) and `azami plugin uninstall` (`remove`).
   Only an active installation registration allows host I/O. When the host has
   its own plugin registry, the executable checks both its Worker setting and
   the active installation in that registry before it uses a host endpoint.

When a change needs an exception, amend this ADR first and explain why
neither owner can provide the behavior through the contract.

### Scope and current state

The rules apply to every host plugin. [ADR 0002](0002-layout-and-boundaries.md#workspace-dependency-rules)
owns the crate dependency rules and [ADR 0006](0006-plugins.md) owns the
plugin lifecycle. The rules also replace the Herdr-first priority in
ADR 0002.

The Herdr plugin owns Picker rendering, display text, selection state and
the order in which it presents scoped results. The executable selects the
activated plugin, opens the terminal surface and provides scoped services.
Those services verify the caller and selected window, authorize seating
changes and reconcile them by Command ID.

The installed acceptance checks and other public surfaces remain in the
boundary migration.
The [boundary migration](../../openspec/changes/isolate-terminal-host-boundary/design.md)
lists the remaining exceptions and their order. New changes follow the
rules now and add no exception to that list. Reaching the boundary is a
minimum condition for releasing v0.0.3. The workspace checks host
vocabulary and builds without the plugin. The release checks also
exercise a standalone round trip and the installed bundled integration.

## Alternatives

- **Require Herdr.** This keeps one way of working and less code. It ties
  every user, platform and release of Azami to another product.
- **Enforce only the crate graph.** The graph was already acyclic while
  product names and pane assumptions leaked through types, commands and
  skills. Dependency checks are necessary and insufficient.
- **Ship one skill for both.** Agents without Herdr would receive
  instructions they cannot follow.
