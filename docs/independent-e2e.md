# Independent end-to-end checks

`tests/e2e` is the non-published `azami-e2e` workspace crate. It launches one
selected Azami executable for the Server, Worker and CLI. The harness owns a
temporary home, XDG directories, TLS identity, SQLite file and controlling
terminals. It reads CLI output and provider input on the same interfaces a user
or provider uses. Its only Cargo dependencies are external libraries.

Scenes run only when someone starts `cargo xtask e2e`. The everyday check
builds and lints the harness. A failing scene never blocks a push, CI, or
a merge to `develop`. Keep it in the result table as a known failure.
The suggested pre-merge run counts provide evidence for the integration
decision and do not set a passing requirement.

Run the suite when changing window identity, seating, delivery, receipts,
restart or replacement. Use `cargo xtask e2e --list` to list scenarios,
`cargo xtask e2e team` to
select a command family, or `cargo xtask e2e team/create` to select one action.
Use `--agents codex` for a single-agent Team or `--agents claude,codex`
for a mixed Team. Use `--real` or `--substitute` to restrict the execution
mode. With no filters, the runner selects the available Teams, modes and
Ledgers. It reports agent versions and gives a reason for each unexecuted
scene. See [E2E conventions](conventions/e2e.md#run-it) for the plan and
filters.

## First scenario

```rust,ignore
let team = starts_team(a, "example").await?;
let recipient = adds(a, b, &team).await?;
let message = a.sends_to(&recipient, BODY).await?;
b.conversation_shows_once(BODY).await?;
reads(b, &message, BODY).await?;
```

The scenario sends distinct bodies in both directions between the assigned peers. Keep setup and
transport in the harness. Put the expected outcomes next to the user actions.
Wait for readiness, a provider event, or command completion against an
absolute deadline. The delivery assertion reads the receiving conversation
and checks the input count. Set `AZAMI_E2E_DROP_INPUT=b` to exercise a receiver that drops an input.
The conversation assertion must fail even when the send is recorded.

## Checking a working Team

After an action that might disrupt a Team, call the same check from the
coordinator and two seated Members.

```rust,ignore
let selected = TeamCheck::new(&team);
assert_team_alive(selected, [
    Seat::new("lead", &mut coordinator),
    Seat::new(&first_id, &mut first),
    Seat::new(&second_id, &mut second),
]).await?;
```

Supply the other active Team IDs and windows in the same isolated run, and
any closed Team IDs and foreign input markers relevant to the scene.
The check uses fresh inputs to verify membership, Messages in both directions,
a complete Task, sender-visible delivery outcomes, and separation. Its error
names the failed property. To verify the checker against one broken property
at a time, run
`cargo test -p azami-e2e --lib diagnoses_each_broken_property -- --ignored`.

## Provider substitutes

The Claude peer registers its session file and exposes the real local
messaging socket. The Codex peer handles the local app-server requests used
to identify the loaded thread and submit input. The peers report an append to
their own conversation transcript. PTY ownership and cleanup are shared
with the existing terminal fixtures where the contracts match.

| Coverage | Initial choice |
| --- | --- |
| Storage | Disposable SQLite |
| Terminal | Two ordinary terminals |
| Providers | Claude and Codex substitutes, each receiving a Message |
| Later scenarios | PostgreSQL, terminal plugins (in their own packages), real agents, busy input, Task and Report, restart, replacement, conversation change and close |
