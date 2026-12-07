# Documentation

## Find what you need

| I want to | Start here |
| --- | --- |
| Build azami and start a local server | [Getting started](getting-started.md) |
| Deploy and operate a server | [Server deployment](operations/server.md) |
| Make a contribution | [Contributing](../CONTRIBUTING.md) |
| Write a Formation file | [Formation file guide](formation-file.md) |
| Look up an azami term | [Context glossary](../CONTEXT.md) |
| Understand a design decision and its trade-offs | [Architecture decision records](adr/) |
| Set up development tools and run checks | [Development](development.md) |
| Publish a release as a maintainer | [Releasing](release.md) |
| Find prior research and its sources | [Research](research/) |
| Plan a measurement or reproduce a result | [Experiments](experiments/README.md) |
| Find out whether an improvement was tried or adopted | [Improvement decisions](experiments/decisions/README.md) |

## Folders

- [adr/](adr/) records architecture decisions and the reasons behind them.
  - [0001 — Architecture](adr/0001-architecture.md)
  - [0002 — Repository layout and dependency boundaries](adr/0002-layout-and-boundaries.md)
  - [0003 — Protocol, transport, and authentication](adr/0003-protocol-transport-and-auth.md)
  - [0004 — Delivery and state](adr/0004-delivery-and-state.md)
  - [0005 — Storage and speed](adr/0005-storage-and-speed.md)
  - [0006 — Plugins](adr/0006-plugins.md)
  - [0007 — Phase 1 scope and central server](adr/0007-phase-1-scope-and-central-server.md)
- [architecture/](architecture/) records system designs, including planned features.
  - [Web UI and monitoring](architecture/web-ui-and-monitoring.md)
  - [Metrics](architecture/metrics.md)
  - [Nodes and checks](architecture/nodes-and-checks.md)
  - [Agent and shell integration](architecture/agent-and-shell-integration.md)
- [conventions/](conventions/) describes shared CLI and naming conventions.
  - [CLI conventions](conventions/cli.md)
  - [Naming conventions](conventions/naming.md)
- [operations/](operations/) contains the [server deployment guide](operations/server.md).
- [research/](research/) records investigations and their sources.
  - [Codex CLI implementation references](research/codex-cli-references.md)
  - [Orchestration references](research/orchestration-references.md)
  - [Shepherdr and azami](research/shepherdr-comparison.md)
- [experiments/](experiments/README.md) holds experiment plans, measurement conditions, and results.
- [experiments/decisions/](experiments/decisions/README.md) holds one record per improvement proposal.
- `release/` holds public records for individual versions, with upgrade guidance, user-visible changes, and measured results when available.
