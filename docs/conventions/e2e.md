# End-to-end test conventions

These rules apply to everything in `tests/e2e/` and to the end-to-end files
inside a host plugin. The suite exists to show that a Team works for the
people and agents using it. [ADR 0019](../adr/0019-build-on-a-proven-foundation.md)
explains the decision and defines a working Team.

## Judge from the outside

- Run the real Server, Worker and CLI as separate processes. The harness
  depends on no Azami crate and never opens the Ledger.
- Accept only what a user or an agent can see: CLI output, exit codes, and
  the text that entered a conversation. A Ledger record or a Worker log is
  diagnostic material, never a reason to pass.
- Take expected results from the settled command line: its help, output and
  documented behavior. Never derive them from product code.
- Changing how the product works inside must not change a scene. If a
  refactoring needs a scene edit, stop and find out which observable
  behavior changed.

## Put files where the command is

| Path | What belongs there |
| --- | --- |
| `tests/e2e/src/scenarios/<noun>/<verb>.rs` | Scenes for `azami <noun> <verb>`. |
| `tests/e2e/src/providers/<agent>/` | Everything specific to one agent. |
| `tests/e2e/src/team.rs` | The one check that a Team works. |
| `tests/e2e/src/world.rs` | Temporary home, Ledger, processes and terminals. |
| `plugins/<host>/examples/e2e/scenarios/<noun>/<verb>.rs` | Scenes that need that host. |

Place a scene under the command that causes its event. Put helpers for one
noun in that noun's module, and helpers for several nouns in the harness.
Keep only nouns and their module files directly under `scenarios/`.

## Write a scene

Every scene has the same shape:

1. **Set up** a Team whose windows have conversations.
2. **Cause one event**, such as a restart, a closed window or a refused
   command.
3. **Call `assert_team_alive`**, the shared check.
4. **Add only what this event needs** beyond that check.

- Never copy or weaken the shared check. Extend it when every scene
  benefits.
- Keep a neighboring Team running when the event could affect it.
- Count an input by its whole body and its delivery. An excerpt quoted in a
  notice is not a second input. The same body entering twice always fails.
- Wait for something observable, with one absolute deadline for the step.
  Do not add a sleep, raise a deadline or retry a write to make a scene
  pass.
- Fix an order of events with a signal the harness controls. When a defect
  depends on order, cover the orders together.
- Name the event and the failed part in the failure message, so a reader
  knows what broke without opening the code.

## Define each agent once

More agents will be added. Adding one must not touch a scene.

- `providers/<agent>/` is the only place that knows an agent's name,
  executable, environment, sockets, files, input method and conversation
  format. It holds both ways to run the agent: the substitute and the real
  program.
- Register the agent with one line in `providers.rs`.
- Scenes, `team.rs`, `world.rs`, the runner and host plugins name no agent.
  They ask the provider for an action, such as starting, reopening, holding
  a turn or reading the conversation.
- A host plugin supplies the window and runs the command the provider
  returns. It does not define another launch for the agent.
- An action an agent cannot perform is declared by its provider with a
  reason and reported as skipped. A scene never branches on the agent.
- Agent names come from the product definitions in
  `packages/agent-runtime/definitions/`, read as data. An agent defined
  there without a provider is reported as unsupported, so a missing one is
  visible.

To add an agent, create its provider directory, add its registration line,
and run every scene. Nothing else in the suite changes. If something else
has to change, the shared part has a gap: fix that first, separately.

## Keep hosts inside their plugin

- The shared harness and runner never name a host. The runner finds plugin
  suites by looking for their end-to-end targets.
- Host scenes run the installed host in a separate session with temporary
  state. Use a substitute host only for an order the real one cannot hold
  still, and say why in the scene.
- When the host is not installed, report its scenes as skipped with the
  reason.

## State what was real

Substitute agents and SQLite make every run quick. They do not prove that
real agents or PostgreSQL work.

| Run | Executable | Agents | Ledger |
| --- | --- | --- | --- |
| While developing | Built from the checkout | Substitute | SQLite |
| Before integrating a foundation change | The one to be installed | Substitute and real | SQLite and PostgreSQL 19 |

- Print the executable's version, the agents, the Ledger, the host and the
  platform with every result. Never report a substitute run as a real one.
- Real agents use a local stand-in for the model, so a run spends no quota.
- When a real agent behaves differently from its substitute, correct the
  substitute and add the difference to the suite.
- Cover new and reopened conversations. The same scenes run on macOS, Linux
  and Windows; only the harness differs.

## Stay away from everyday state

Use a temporary home, Ledger, credentials and loopback ports. Never connect
to an installed Worker, a configured Server or an existing Ledger. Verify
that before the first process starts. Stop the processes a run started, and
keep its logs when it fails.

## Treat a failure as evidence

1. Compare the result with the command line's documented behavior.
2. When the scene is wrong, such as an outdated argument, correct it there.
3. When the product is wrong, keep the scene failing. Record the event, the
   part of the shared check that failed, and the log. Never accept the wrong
   answer as expected, not even an unclear one such as an unknown outcome
   for a delivery that is known to be missing.
4. Fix the product in its own change, at the one place that owns the
   decision. The scene stays as it was.

Before trusting a new check, break the behavior it guards and see it fail.
A run that selects no scene fails. Report passed, failed and skipped scenes
separately.

## Run it

```sh
cargo xtask e2e --list            # names every scene
cargo xtask e2e                   # runs all of them
cargo xtask e2e member            # runs one noun
cargo xtask e2e member/add        # runs one scene
cargo xtask e2e team/create --azami /path/to/azami --ledger postgres --agents real
```

A supplied executable runs the Server, Worker and CLI. PostgreSQL 19 uses a
temporary, socket-only cluster. Set `AZAMI_E2E_POSTGRES_BIN` to its
`bin` directory if `pg_config --bindir` points elsewhere.

A run continues past a failed scene and prints the command that repeats it.
The suite runs on request. GitHub Actions and `mise run check` do not run
it; the workspace check only compiles and lints it.
