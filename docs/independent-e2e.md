# Independent end-to-end checks

`tests/e2e` is the non-published `azami-e2e` workspace crate. It launches one
selected Azami executable for the Server, Worker and CLI. The harness owns a
temporary home, XDG directories, TLS identity, SQLite file and controlling
terminals. It reads CLI output and provider input on the same interfaces a user
or provider uses. Its only Cargo dependencies are external libraries.

Run it locally with `cargo xtask e2e` when changing window identity, seating,
delivery, receipts, restart or replacement. The normal check compiles and
lints the harness. Use `cargo xtask e2e --list` to list scenarios, `cargo xtask e2e team` to
select a command family, or `cargo xtask e2e team/create` to select one action.
A plugin provides an `e2e` example that takes the Azami executable followed
by `--list` or a scenario name. The example prints a reason and exits 77
when it cannot run the selected scenario.

## First scenario

```rust,ignore
let team = world.starts_team(&claude, "example").await;
team.adds(&codex, "reviewer").await;
team.shows_both_members().await;
let message = claude.sends_to(&codex, BODY).await;
codex.conversation_shows_once(&message).await;
codex.reads(&message).await;
```

Run the same steps with Claude and Codex as the recipient. Keep setup and
transport in the harness. Put the expected outcomes next to the user actions.
Wait for readiness, a provider event, or command completion against an
absolute deadline. The delivery assertion reads the receiving conversation
and checks the input count. A receiver that drops an input must fail that
assertion even when the send is recorded.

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
