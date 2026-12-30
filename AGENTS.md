# AGENTS.md — Azami

Use this file for repository-wide working rules and the
[documentation index](docs/README.md) to find detailed references.
[Contributing](CONTRIBUTING.md) owns the contribution workflow.
[Architecture decision records](docs/README.md#folders) explain lasting
design decisions. The [development guide](docs/development.md) owns setup
and verification procedures.

## Project overview

Azami is an MIT-licensed project for developers who coordinate coding
agents. Formation is the first feature. A coordinator gives Members
bounded Tasks in a Team and receives their reports. Keep the
workflow understandable to people and predictable to automation.

Prefer changes that make the documented defaults work for first-time
users and contributors. Keep contributions self-contained and usable from
a standalone checkout. Solve setup problems in the documented flow so
users can follow it without environment overrides or manual workarounds.

## Non-negotiable rules

- Write code, comments, documentation, and commit messages in English.
  Keep contributions safe to publish. Never commit secrets, personal
  data, or internal hostnames.
- Use Rust by default for scripts, tests, checks, and experiment fixtures.
  Use POSIX sh only for thin entry points that call a command. Do not add
  Bun, Node.js, TypeScript, JavaScript, or Python. Invoke OpenSpec only as
  an external command.
- Forbid unsafe Rust code throughout the workspace, including unsafe blocks,
  functions, and implementations. Every crate must inherit the workspace lints.
- Use typed errors for new failure paths. Define error enums with
  `thiserror` and derive the public error code, retry safety, next
  commands, and exit code from the same classification. Keep `anyhow`
  out of project code. Follow the
  [CLI failure conventions](docs/conventions/cli.md#agent-first-interface)
  when exposing a failure to callers.
- Preserve existing Ledger records at server startup. v0.0.3 starts on a
  fresh Ledger with matching server, Worker, and CLI builds. Subsequent RPC
  retirements follow [ADR 0003](docs/adr/0003-protocol-transport-and-auth.md#rpc-and-request-retirement).
  Declare Ledger
  reuse separately for each development-build replacement and verify a
  backup before switching. Treat stored event payloads as versioned
  contracts and declare each migration's policy in
  [the storage adapter](packages/storage/src/compatibility.rs). Keep migration
  history and event versions independent. See
  [ADR 0013](docs/adr/0013-fresh-ledger-release-cutover.md).
- Create database pools only in [storage](packages/storage/). Route
  database access through the storage adapter for the deployment's
  single database.
- Commit generated protocol bindings with their source changes.
  Regenerate them and verify that generated output matches the tracked
  files.
- Keep verification effective. Preserve the coverage of existing checks
  when changing them. Add safeguards only to prevent real harm to people
  using or upgrading Azami. Match their cost to the operation's frequency
  and reversibility. Reuse the caller's established authority and verified
  context, such as the selected Team, for routine actions. Guard rare,
  hard-to-reverse actions at the point where they take effect. Report what
  actually ran, including failures and skips. Label checks you only inspected
  as unexecuted. Record every performance or latency trial in
  its [experiment record and generated index](docs/experiments/README.md#shared-experiment-contract)
  with the change they support. Preserve stopped and unmeasurable attempts,
  and check that the indexed decision matches before merging. Keep other verification in its owning project documents.

## Read before starting

Start with the [context glossary](CONTEXT.md) for project vocabulary,
the [ADR list](docs/README.md#folders) for the decisions that apply,
and the [development guide](docs/development.md) for the check entry points.
Then read the references for the work you are doing.

| Work | Read before changing it |
| --- | --- |
| Formation definitions or lifecycle | [Formation file guide](docs/formation-file.md), [delivery and state](docs/adr/0004-delivery-and-state.md), and the related [OpenSpec changes](openspec/changes/). |
| CLI or agent integration | [CLI conventions](docs/conventions/cli.md) before designing a command, then [agent and shell integration](docs/architecture/agent-and-shell-integration.md) for setup, skills, completion, and MCP. |
| Server, protocol, or authentication | [Repository boundaries](docs/adr/0002-layout-and-boundaries.md), [protocol and authentication](docs/adr/0003-protocol-transport-and-auth.md), and the [Phase 1 scope](docs/adr/0007-phase-1-scope-and-central-server.md). |
| Storage or migrations | [Storage and version compatibility](docs/adr/0005-storage-and-speed.md#migrations-and-version-compatibility) and [Phase 1 ledger data](docs/adr/0004-delivery-and-state.md#phase-1-ledger-data). |
| Plugins or host integration | [Host plugin independence](docs/adr/0018-keep-azami-independent-of-host-plugins.md), [plugin lifecycle and hooks](docs/adr/0006-plugins.md) and the [workspace dependency rules](docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules). |
| End-to-end tests | [End-to-end test conventions](docs/conventions/e2e.md) before adding or changing a scene, an agent provider, or the harness. |
| Naming | [Naming conventions](docs/conventions/naming.md) before naming files, directories, crates, or identifiers. |
| Refactoring, dependencies, performance, or check changes | Search the [improvements index](docs/experiments/improvements/README.md) and [historical decision records](docs/experiments/decisions/) by path and approach. Follow the [experiment guide](docs/experiments/README.md). |
| Release or distribution | [Release guide](docs/release.md) before touching tags, installation channels, or release assets. |

## Development workflow

1. Work on a branch based on `develop`. Identify the entry point and the
   behavior the change must preserve before editing.
2. Create an [OpenSpec change](CONTRIBUTING.md#propose-a-change) before
   implementing a user-visible behavior change. Contributor-only changes
   to CI, Git hooks, and development tasks are outside OpenSpec. Record
   lasting architectural decisions in an ADR.
3. Verify the relevant entry points. Exercise rejected inputs and
   previously stored data when those are part of the contract. Review the
   final diff for unrelated changes and current public documentation.
4. Run the workspace check before pushing. For a pull request, follow the
   [check and review instructions](CONTRIBUTING.md#check-your-work-and-open-a-pull-request)
   and include the relevant specification or decision. The maintainer runs
   local checks on macOS, Windows, and Linux for integration candidates.
   GitHub Actions runs the full platform checks before tagging a release.

## Design principles

- Keep improving three things: latency, memory use, and cost. Cost includes
  the effort azami asks of people and other agents, such as checking whether
  a Message arrived, sending it again, or reconnecting a window. It also
  includes the code to build and maintain, so reach the goal with the smallest
  implementation. CPU, traffic, storage, and the text agents read count too.
  Measure before and after a change, and never trade reliable delivery for a
  smaller number.
- Deliver the simplest complete workflow first. Set responsibilities,
  dependency direction, names, and placement before building on them.
- Use Rust edition 2024, Tokio for asynchronous work, and Topcoat for the
  web UI. Follow [the library baseline](docs/adr/0005-storage-and-speed.md#library-baseline)
  when choosing dependencies.
- Keep Formation vocabulary and pure rules in
  [the Formation domain](domain/formation/). Keep transport, storage,
  and terminal integration at their owning boundaries. Follow the
  dependency rules before adding a workspace edge.
- Define public plugin contracts in [`azami-plugin`](packages/plugin/) and keep hook
  execution in [core](packages/core/). Plugins use the declared hooks
  to extend behavior. Keep the core independent of plugin implementations.
- Azami must work from the CLI without a host plugin such as Herdr. Split
  a feature into its parts and ask whether each should work without the
  host. If so, Azami owns it. If it cannot, the plugin owns it, including
  its skill and settings. Keep
  host names and pane assumptions out of the core and the public contract.
  Follow [ADR 0018](docs/adr/0018-keep-azami-independent-of-host-plugins.md).
- Follow [ADR 0019](docs/adr/0019-build-on-a-proven-foundation.md) for the
  foundation. Reproduce a defect in a failing test before fixing it. Judge
  delivery by the conversation that received the body. Keep host tests inside
  the host's plugin. Define each agent once in
  [`packages/agent-runtime`](packages/agent-runtime/) and ask for a capability
  instead of branching on an agent name. Keep settings in
  [`packages/config`](packages/config/). Remove a guard when one sentence
  cannot name who it protects and from what harm. The CLI's commands,
  arguments, and output are settled, so refactor behind them.
- Derive CLI help and completion from clap. Keep one intent per invocation
  and resolve observable identifiers from the system. Read the CLI
  conventions for how flags, TOML, and output fit together.

## Commands and environment

Run commands from the checkout root. Use
[`mise install` and the setup procedure](docs/development.md#set-up-and-check-a-checkout)
for a fresh checkout.

- Use `mise run check` for the standalone workspace check. The
  [checkout verification procedure](docs/development.md#set-up-and-check-a-checkout)
  describes when record-only changes skip the full check, how to run
  `cargo xtask check` directly, and the optional shared test runner.
- Run `mise exec -- sh .config/openspec-ci validate --all --strict` when
  editing OpenSpec artifacts.
- Regenerate protocol bindings with
  `cargo run --locked -p azami-protocol --example regenerate`. The
  [generated binding test](packages/protocol/tests/generated.rs) checks
  the committed output against regeneration.

## Points to watch

- Keep property tests bounded and reproducible. Use focused histories and
  modest case counts, as in the
  [Formation replay tests](domain/formation/tests/run_lifecycle.rs).
  Mark tests that require PostgreSQL as ignored by default and run them
  with a [disposable PostgreSQL service](docs/development.md#continuous-integration).
- For speed claims, compare the same inputs and entry point under
  controlled conditions. Preserve outputs and document variation and
  sample counts in the experiment record before recording a decision.
- Check actual availability before documenting a command or an example.
  The [README](README.md#try-it) describes the current entry points.
  Treat planned operations in architecture documents as designs until
  the executable supports them.
