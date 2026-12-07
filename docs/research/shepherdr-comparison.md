# Shepherdr and azami

Shepherdr gives people a browser workspace for starting and supervising coding
agents across their own machines. Its web host brings together project chats,
task lists, and approvals. Azami's design centers on a server that owns
assignments and delivery evidence across a team of agents. The most applicable
ideas from Shepherdr are task isolation and an operator view that shows what
needs a decision. Azami can use those ideas while keeping coordination in its
central ledger.

This comparison covers [eliasstravik/shepherdr v3.2.33][release], commit
[`e727b5d9e21d22b5f30c9979e83ea30ce33e6280`][revision], dated 2026-12-03.
Every upstream source below refers to that revision or its release. Findings
come from documentation and source inspection. Runtime behavior, operating
scale, and reliability were not independently measured. Azami entries describe
the project's pre-release design. See the [orchestration survey] for other
projects.

## Problem and unit of work

Shepherdr starts with a project space and its assistant. A request in chat can
become one or more tasks, each with a brief and, for Git repositories, its own
worktree. The interface brings questions and reviews to the person supervising
the work. Review and merge behavior can vary with task settings. [Overview][readme]
· [Task commands][task-cli]

**Azami application.** Show the assignment, its scope and acceptance criteria,
and the decision it needs in one place. Offer worktree isolation for repository
tasks. Preserve the distinction between an assignment, the member seated in a
role, and the agent session carrying out that assignment.

## Architecture and authority

Shepherdr runs a Bun service alongside herdr-core on a machine that serves the
web app. Fully installed peers can run their own services. The serving machine
holds a shared, versioned herdr-core document for data such as the list of
spaces and the app's settings. Peer services read and update it over herdr-core
links. Task files and task execution remain on the task's machine. An operator
can move the web host and its shared data to an always-on machine.
[Web service and host move][web] · [Shared document implementation][store]

**Azami application.** Give the web client a unified view backed by the central
API. Let the server own the assignment ledger and authorize transitions. Node
workers deliver messages and return observations and receipts. Hosting a
shared view and owning work state are separate responsibilities in the
[azami architecture].

## Agent integration

Shepherdr starts Claude Code or Codex in herdr-core sessions and uses that
runtime to interact with the agent's terminal. Provider hooks support
question and permission cards. The installer can leave the providers' hook
configuration untouched. The terminal remains available when input must be
given directly to the agent. [Install and hook integration][install]
· [Chat and terminal handoff][chat] · [Terminal send implementation][send]

**Azami application.** Keep provider and terminal differences in the worker
integration. Give people a route to the underlying session when an agent
needs their input. Expose Formation operations through azami's CLI and MCP
clients, with provider-specific receipts feeding the same server contract.

## Delivery and persisted state

Shepherdr stores task lists in local JSON files and serializes writes with a
lock. Its web send path deduplicates requests by a client-supplied ID and
keeps completed send results on disk for one hour. Messages held for the
agent's turn remain in memory in this path. Terminal submission includes a
check of the input box and can surface a stuck message. These observations
describe the web send path and task store. [Task store][tasks] · [Send result
cache][send-cache] · [Terminal send implementation][send]

**Azami application.** Reuse the idea of retrying the same intent by identity
and showing uncertain delivery. Keep the attempt and its evidence in the
[delivery ledger], with separate sent, received, and turn-started stages.
Treat terminal observations as supporting evidence. A terminal submission
result alone cannot establish receipt or execution.

## Multiple machines and capacity

Shepherdr lists linked herdr-core machines, with spaces and tasks grouped by
host. It copies task helpers and role instructions to peers. Task admission
can hold new work when the selected machine crosses its CPU load, memory,
or disk thresholds. Peer services perform task checks and schedules on their
own machines. [Multi-machine overview][readme] · [Peer service roles][web]
· [Task queue and machine thresholds][queue]

**Azami application.** Show why work is queued and which node can run it. A
Node is a worker host that reports its capabilities and resources to the
server. Keep heavy work such as builds and checks behind server-managed node
reservations and per-node concurrency limits. A host's current load is useful
for placement, while a reservation accounts for capacity already promised
to other work. [Azami load and failure policy][delivery ledger]

## Plugins

Shepherdr's web features register contributions such as panels, cards, and
commands. Some bundled features can be switched off in Settings. Adding a
web plugin follows a source registration and build step.
[Plugin registry and build process][plugins]

**Azami application.** Name extension points so their effects are visible
to the operator. Use the [azami plugin contract] for server and worker
actions and filters. Keep installation and enablement separate, and keep
presentation extensions from becoming an alternate authority for assignment
or delivery state.

## CLI

Shepherdr exposes service administration through `shepherdr`, task operations
through `shepherdr-task`, and terminal operations through herdr-core's `hc`.
The task CLI accepts a target machine and provides JSON output for many
operations. [Administration parser][admin-cli] · [Task parser][task-cli]
· [Web service integration][web]

**Azami application.** Keep the useful distinction between routine operations
and setup in a single agent-first command surface. Put `report`, `send`,
`inbox`, and `status` first. Follow the [CLI conventions] for one call per
intent, observed context, JSON output, and failures that tell callers whether
a retry is safe and what to do next. A routine assignment operation should
use azami's interface without requiring the agent to drive the terminal tool.

## Distribution and licensing

Shepherdr documents a checkout-based installation for Linux and macOS. The
installer builds the web client with Bun and sets up the service. The stack
requires herdr-core 0.1.17 or newer and uses Tailscale for browser access.
The main project is MIT-licensed. Its notices identify Apache-2.0 Herdr-derived
parts and other separately licensed assets. [Install requirements][install]
· [Root license][license] · [Third-party notices][notice]

**Azami application.** Keep installation and diagnostics easy to find. Azami
is MIT-licensed and plans packaged releases through Homebrew, mise, and
checksum-verified direct installation. Ship platform-specific artifacts and
provide a setup flow that handles the integrations it installs. [Azami
license][azami license] · [Distribution design]

## Maturity and evidence

Shepherdr has tagged releases, an upgrade guide covering the 3.1 to 3.2
transition, and tests for send deduplication and machine-limit settings.
Version 3.2 moved the main interface from a Herdr desktop layout to the web.
These are observable maintenance signals. They do not quantify deployment
scale or establish recovery guarantees. [v3.2.33 release][release]
· [Upgrade guide][upgrading] · [Send tests][send-tests]
· [Machine-limit tests][machine-tests]

**Azami application.** Publish upgrade behavior and supported versions as
the product develops. Evaluate azami's own maturity against observable
multi-node delivery and restart cases, including reconciliation while
assignments are in flight. [Azami delivery and restart requirements][delivery ledger]

[revision]: https://github.com/eliasstravik/shepherdr/commit/e727b5d9e21d22b5f30c9979e83ea30ce33e6280
[release]: https://github.com/eliasstravik/shepherdr/releases/tag/v3.2.33
[readme]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/README.md
[web]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/docs/web.md
[store]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/service/store.ts
[install]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/docs/install.md
[chat]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/docs/chat.md
[tasks]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/mods/tasks/bin/shepherdr_task/store.py
[send]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/core/send.js
[send-cache]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/service/send-once.ts
[queue]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/mods/tasks/bin/shepherdr_task/queues.py
[plugins]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/docs/plugins.md
[admin-cli]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/bin/shepherdr
[task-cli]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/mods/tasks/bin/shepherdr_task/cli.py
[license]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/LICENSE
[notice]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/NOTICE
[upgrading]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/docs/upgrading.md
[send-tests]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/service/send-once.test.ts
[machine-tests]: https://github.com/eliasstravik/shepherdr/blob/e727b5d9e21d22b5f30c9979e83ea30ce33e6280/service/machine-limits.test.ts
[orchestration survey]: orchestration-references.md
[azami architecture]: ../adr/0002-layout-and-boundaries.md
[delivery ledger]: ../adr/0004-delivery-and-state.md
[azami plugin contract]: ../adr/0006-plugins.md
[CLI conventions]: ../conventions/cli.md
[azami license]: ../../LICENSE
[Distribution design]: ../adr/0005-storage-and-speed.md#distribution-and-performance
