# End-to-end test conventions

These rules apply to everything in `tests/e2e/` and to the end-to-end files
inside a host plugin. The suite exists to show that a Team works for the
people and agents using it. [ADR 0019](../adr/0019-build-on-a-proven-foundation.md)
explains the decision and defines a working Team.

## What the suite protects

People and coding agents rely on Azami to form a Team and to reach each
other. The suite protects them from five harms:

| Harm | Who it hurts | What catches it |
| --- | --- | --- |
| A Team cannot start, or starts half made | The person starting it | Membership |
| A Message or Task never arrives, or arrives twice | The recipient, who misses or repeats work | Messages, Tasks |
| Text enters another conversation or an earlier Team's | Both Teams | Separation |
| The sender cannot tell what happened | The sender, who resends or waits | Clear outcome |
| A restart, replacement or refused command breaks a working Team | Everyone in it | The whole check, after the event |

The right column names the parts of a working Team in
[ADR 0019](../adr/0019-build-on-a-proven-foundation.md#define-a-working-team).
Every scene protects against at least one of these harms. If it protects
against none, it does not belong here.

The suite does not cover internal functions, every option, message wording
or speed. Faster tests beside the code and the experiment records own those.

## How the suite is built

```text
cargo xtask e2e            picks scenes, prints what was real, counts results
  └─ scene                 one event for one command
       ├─ world            temporary home, Ledger, Server, Worker, terminals
       ├─ provider         starts and reads one agent, substitute or real
       └─ team             the one check that the Team works
```

Everything below the scene is shared. A scene drives real processes in
terminals through the world, starts its agents through a provider, and hands
the seated windows to the Team check:

```text
terminal A (coordinator) ─┐              ┌─ Worker ─┐
terminal B (Member)       ├─ azami CLI ──┤          ├─ Server ── Ledger
terminal C (Member)      ─┘              └──────────┘
        ▲                                                │
        └──────── the text that entered a conversation ──┘
```

A host plugin replaces only the terminals. The scene, provider and check
stay the same.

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
  pass. When the time boundary is the behavior under test, hold the event
  until the scheduled observation or use the grace period shown by the CLI.
  A closure recovery check repeats the same Task and Command ID once after
  that grace period.
- Use the shared window inventory wait before seating a window. It may
  observe an initial refusal while the caller is still unpublished.
  `pane/list` separately judges the first inventory response from a newly
  opened window. A pending observation must give an actionable next read.
  Judge that first response even if a later inventory would succeed.
- Give every loop that waits for a signal an absolute deadline.
- Fix an order of events with a signal the harness controls. When a defect
  depends on order, cover the orders together.
- Name the event and the failed part in the failure message, so a reader
  knows what broke without opening the code.

### Server restart negative control

Run the ordinary-terminal substitute scene with the pre-shutdown Task
discarded at the recipient boundary.

```sh
AZAMI_E2E_DROP_INPUT='reviewer:Read your assigned Task after planned maintenance.' \
  cargo xtask e2e server/restart --agents claude --substitute
```

Expect a nonzero exit at the held-input deadline. The Message can reach the
gate, but that acknowledgement does not satisfy the missing Task.

The Herdr `server/restart-auto-resume` scene attaches a client after restarting
Herdr and checks its default agent auto-resume with substitutes. The Herdr
`server/restart` scene restores shells for explicit substitute resume.

## Do not add needless guards

A check costs time on every run and has to be maintained. This applies to
scenes and to the product changes they lead to.

- Before adding a check, complete this sentence: "Without it, *someone*
  suffers *this harm*." If you cannot, leave it out.
- Check each fact once, in the place that owns it. The Team check already
  covers the five parts, so a scene does not repeat them.
- Do not add a scene for a case an existing scene already breaks on. Add
  the event to that scene, or replace it.
- Do not assert incidental details, such as the order of unrelated lines,
  generated IDs or exact wording that no one depends on.
- Do not test that a guard exists. Test that the harm does not happen, so
  the guard can be removed or replaced without touching the scene.
- A failing scene is not a reason to add a condition to the product. Find
  the place that made the wrong decision and correct it. Prefer a fix that
  removes code.
- Delete an older test once a scene covers the same harm with the same
  events. Keep the faster test when it covers many orders a scene cannot.

Do not recreate machine load such as CPU contention. For a defect first
seen under load, use a signal to reproduce the order of events that causes
the defect.

### First Task through a dedicated listener

Run `cargo xtask e2e task/create --agents codex,codex --substitute --ledger sqlite`
to check the original Delivery's submission and start Receipt. Run the same
command with `AZAMI_E2E_FIRST_TASK_WITHOUT_LISTENER=1` to park the disposable
recipient listener after seating. The negative control must record the Task
and fail at the dedicated submission check for that Delivery.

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

## Test what people use now

The suite proves that Azami works with the agents and hosts in use today.
It does not exist to keep compatibility.

- Run the installed, current version of each agent and host. Print the
  versions, and declare no minimum or range.
- When an agent or host changes its behavior, follow the new behavior and
  delete the old path, its test and its substitute in the same change.
- Do not add a scene, a substitute or a product branch for an older agent,
  host, Azami build, option or stored format. A past defect becomes a scene
  only when the current versions can still cause its event.
- Substitutes imitate the current versions. When they differ, the real
  program is right.
- Replacing the running build with the next one is a normal event, not
  compatibility. Test that the Team keeps working through it.

## State what was real

Substitute agents and SQLite make every run quick. They do not prove that
real agents or PostgreSQL work.

| Run | Executable | Agents | Ledger |
| --- | --- | --- | --- |
| While developing | Built from the checkout | Substitute | SQLite |
| Before integrating a foundation change | The one to be installed | Substitute and real | SQLite and PostgreSQL 19 |
| Herdr `message/codex-child-thread`: one parent Message and Result during child work, after child completion, and with a side chat open | Candidate | Real Claude Code and Codex with a local model | SQLite |

- Print the executable's version, the agents, the Ledger, the host and the
  platform with every result. Never report a substitute run as a real one.
- Real agents use a local stand-in for the model, so a run spends no quota.
- When a real agent behaves differently from its substitute, correct the
  substitute and add the difference to the suite.
- Cover new and reopened conversations on the platforms that support the
  workflow. Follow the runner's platform skips and keep Windows manual
  pickup evidence separate from Unix automatic delivery.

Scenes and their helpers never open a visible window. On Windows, start
every process through the shared launcher, which uses a pseudoterminal
or a no-window flag. Report any scene that needs a visible window as
skipped, with the reason, unless the person at the machine requested it.

## Stay away from everyday state

Use a temporary home, Ledger, credentials and loopback ports. Never connect
to an installed Worker, a configured Server or an existing Ledger. Verify
that before the first process starts. Stop the processes a run started, and
keep its logs when it fails.

After an interrupted run, use the run output to identify its temporary
directory. Check process arguments and working directories for that exact
path before cleanup.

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
A selector that matches no scene fails. Unavailable prerequisites are
reported with the reason. An explicitly requested agent that is missing
makes the command fail.

## Keep the basic workflow passing

The baseline covers ordinary terminals and host panes. Create a Team by
name, add Members, deliver and read one Message in each direction, and
assign a Task that returns a Result and closes. Leave and close the Team,
then form it again in the same window. Verify Messages and Tasks again after
restarting the Server, Worker, host or agent, or replacing the build.

Compare each run with the baseline. Record regressions and known failures
in the result table, with the step where each will be addressed.

## How many times

Keep the run and scene counts in `tests/e2e/src/counts.rs` and use them
from the runner and scenes.

| Purpose | Runs |
| --- | --- |
| While writing a scene | 1 |
| Claim a pass, record a baseline, or compare builds | 5 per build. Alternate builds when comparing. |
| Estimate how often an intermittent scene passes | 10 |
| After fixing the cause of an intermittent failure | 20 consecutive runs |
| Evidence before merging into develop | 1 full run, or 5 for changes to windows, seats, delivery, or restart. |
| With real Claude Code and Codex | 3 for formation, Messages, Tasks, and the workflow after restart. 1 for other scenes. |

Report a series as passing when all its runs pass. Four passes out of five
mean an intermittent failure. Keep each result and continue to the next
scheduled run without retrying a failure.

| What the scene exercises | Count |
| --- | --- |
| Team | 1 coordinator and 2 Members, with 1 neighboring Team |
| Shared Team check | 4 Messages across 2 bidirectional pairs and 1 Task through Result and closure |
| Messages | 10 in sequence, 14 simultaneous sends, and 13 overlapping replies |
| Tasks | 3 in sequence, 1 next Task arriving during work, and 2 simultaneous Tasks for different Members |
| Form, close, and form again | 3 cycles |
| Restart or replacement | 3 consecutive events in the same scene |

Increase a count only when the scene names the defect that requires it.

With no filters, run the available single-agent Teams and both coordinator
and Member assignments for mixed Teams
with substitutes and real agents on SQLite, plus mixed Teams with
substitutes on PostgreSQL 19. The runner probes the registered tools
once, reports their versions, and records missing prerequisites as
unexecuted. Substitute runs require the corresponding agent CLI to be
installed. An explicitly selected missing agent, or a machine without
any agent CLI, makes the command fail. The offline Antigravity fixture is selected only
with `--agents agy` or as one role in an explicit pair. It runs the
registered ordinary-terminal scenes without resolving an installed
Antigravity executable.

The `quick` stage uses one mixed Team (or the only installed agent) with
substitutes and SQLite. The `confidence` stage runs all available Teams
with substitutes on SQLite five times. The `release` stage adds real
SQLite runs and a PostgreSQL 19 run with substitutes for each Team.
`--agents claude,codex` selects one Team with a Claude coordinator and
Codex Members. A single name assigns both roles. The same order applies
to real agents and substitutes. `--list` and the results label coordinator
and Member separately. `--real` and `--substitute` select the
mode, and `--ledger` selects the database within the plan. Use `--jobs N` to
run up to N independent scene attempts at once, including repetitions.
The default is one scene at a time. The runner prints each attempt's
output together. Use `--members N` to increase the Task Team’s size beyond
the two default Members. The coordinator is additional. Other scenes report
their fixed sizes. A stage sets the trial and Member counts, so combine
`--stage` with `--jobs` only when changing these execution limits.

A scene that shares one launch across several events registers their names
in its scenario file. It prints `EVENT BEGIN <name>` before the event,
calls `assert_team_alive` exactly once, and prints `EVENT PASS <name>` after
the check and the event assertions succeed. The runner reports how many of
the requested runs passed and how many reached the shared check, for both
the scene and each named event. If the launch stops early, events that did
not run stay in the denominator.
An explained seating refusal in `worker/start` leaves delivery unreached.
The runner reports the reason and counts it as unexecuted.
A scene that cannot use the selected agents prints `SKIP <scene>: <reason>`
and exits with code 77 before any Team check. The runner reports it in the
same way. Any other use of that code is a failure.
A command that names one scene fails with the reason when none of its runs
executes. A family or the whole matrix can still leave scenes out.

## Run it


```sh
cargo xtask e2e --list            # names every scene
cargo xtask e2e                   # runs the default platform and agent matrix
cargo xtask e2e --stage confidence
cargo xtask e2e --stage release
cargo xtask e2e team/create --runs 20
cargo xtask e2e team --agents codex --real
cargo xtask e2e member            # runs one noun
cargo xtask e2e member/add        # runs one scene
cargo xtask e2e member/resume-elsewhere --agents codex,claude --substitute --runs 20
cargo xtask e2e member/resume-elsewhere --agents claude,agy --substitute --runs 3
cargo xtask e2e member/resume-before-closing --agents claude,agy --substitute --runs 3
cargo xtask e2e member/replace-agent --agents claude,codex --substitute --runs 3
cargo xtask e2e member/resume-coordinator --agents claude,codex --substitute --runs 20
cargo xtask e2e task/write-while-closed --agents claude,codex --real --runs 3
cargo xtask e2e member/reject-other-conversation --agents codex,claude --substitute --runs 10
cargo xtask e2e team/create --azami /path/to/azami --ledger postgres --substitute
```

Member recovery runs in both terminal suites. The coordinator scene under
`member` uses Herdr. `task/write-while-closed` checks the coordinator in an
ordinary terminal with real agents. The different-conversation refusal runs in an ordinary
terminal.

A supplied executable runs the Server, Worker and CLI. To test replacing
a build, set `AZAMI_E2E_PREVIOUS_AZAMI` to the old executable and use
`server/restart --azami` with the new executable. PostgreSQL 19 uses a
temporary, socket-only cluster. Set `AZAMI_E2E_POSTGRES_BIN` to its
`bin` directory if `pg_config --bindir` points elsewhere.

A run continues past a failed scene and prints the command that repeats it.
Scenes run only when someone starts `cargo xtask e2e`. The everyday check
builds and lints the harness. A failing scene never blocks a push, CI, or
a merge to `develop`. Keep it in the result table as a known failure.
The suggested pre-merge run counts provide evidence for the integration
decision and do not set a passing requirement.
