# How Herdr tools orchestrate coding agents

Scope: Herdr TUI 0.9.5 and selected public implementations, surveyed on
2026-12-16. The installed binary reported 0.9.5. Discovery used the
[stable documentation index], [agent guide], the installed `herdr --skill`,
the [TUI marketplace], the [Herdr App gallery], GitHub searches for “herdr
plugin” and “herdr orchestration”, and a [GitHub topic search]. The TUI
marketplace discovers public repositories with a `herdr-plugin` topic and
manifest. The App gallery also carries desktop mods. The sample emphasizes
implementations with inspectable control or handoff code. Source links pin
the inspected revisions. Local checks were limited to version, help, skill
and installed plugin files. No plugin was installed, executed, or tested
against a running pane during this survey. “Unconfirmed” means the reviewed
source did not establish the behavior.

The clearest no-editor examples own the provider route. Pi Herdsman receives
work in a Pi extension, and the OpenCode mirror receives its ID from a
provider event. Herdr Supervisor is the closest Codex comparison: its
current direct-launch path keeps prompt readiness separate from identity,
and its optional bootstrap uses the terminal. The older thread-first
code illustrates a way to know the ID before starting the TUI. The
[Azami Codex fixture] independently demonstrates that a private App Server
can accept first-turn input through its native queue without a bootstrap turn.

## What the Herdr API supplies

| Surface | Observed contract |
| --- | --- |
| `agent start` | Starts a supported CLI in an existing interactive shell. The server encodes the shell command and submits it to the PTY. CLI success means the expected agent was detected and is ready for input. The agent's live name and readiness can exist before a provider session has been reported. [Launch source] · [Agent automation] |
| `agent prompt`, `agent send-keys`, `pane send-text`, `pane close` | `agent prompt` uses bracketed paste and Enter. It refuses a blocked target before input. Its wait follows lifecycle activity and can observe a previously active turn. A successful submission proves terminal writes, while a timeout or stalled response can follow those writes. Key commands and raw text target the terminal. Pane close is a pane lifecycle operation. The agent API has no provider-neutral interrupt, exit, clear or compact RPC. [Agent automation] · [Socket API] |
| `pane report-agent-session`, `pane report-agent`, `pane release-agent` | A reporter can supply provider identity and optional resume arguments. The session-only report can carry source, sequence, ID or path, and the reason for session start. Herdr accepts resume arguments only alongside applicable session evidence. Release drops the hook's lifecycle authority through an internal event. The handler sends no interrupt or termination to the process. [Reporting source] · [Release source] · [Integration authoring] |
| Provider integrations and Herdr restart | Claude Code and Codex report identity through provider start hooks. Pi can obtain a path or ID from its session manager at `session_start`. OpenCode has a TUI integration that reports the selected session. Herdr can resume an eligible reported session after a restart. Missing, unsupported, duplicate or stale references fall back to a shell. Herdr restores the conversation independently of an orchestrator's Role, Member or work assignment. [Integrations] · [Pi hook] · [OpenCode TUI source] · [Restore] |
| Plugin actions, events and startup | A manifest can declare commands for actions, lifecycle hooks and startup, and open plugin panes for UI. The commands get invocation context and can call the same CLI or socket API. Lifecycle events help a controller know when to reconcile, such as after `pane.agent_detected` or `pane.agent_status_changed`. The provider integration supplies conversation identity. [Plugins] · [Socket API] |

Claude Code documents a command `SessionStart` hook at launch before the
initial prompt, with separate sources for resume, clear, compact and fork.
For Codex, Herdr's shipped hook takes the provider's ID, requires a nonempty
transcript path field, and reports the ID over the local socket. That path
check does not inspect for an existing file. In the earlier [Azami Codex
fixture], a stock blank TUI reported no session to Herdr and had no standalone
queue target. A private App Server exposed a loaded thread before the first
turn and accepted the real first message through its native queue. The fixture
tested submission and turn-start evidence. Model completion was outside its
scope. [Claude Code hooks] · [Codex hook source] · [Codex App Server]

## Public implementations

| Implementation | External controls and terminal input | ID before the first turn | Role/work after replacement |
| --- | --- | --- | --- |
| [Herdr Supervisor] | Launches a controlled pane and verifies the process and reported identity. Task prompts and the optional journaled identity bootstrap go through Herdr's PTY submission. The bootstrap is a first turn. No native compact or interrupt path was established for its ordinary Herdr pane workflow. [Launch and identity] · [Prompt transport] | The sampled code authorizes **direct launch** for new Codex sessions, waits for native identity, and requires explicit bootstrap configuration to prompt if identity is pending. Its custom `SessionStart` reporter verifies a single matching foreground Codex process. The older App Server `thread/start` path allocated an exact ID before the pane launch and resumed that ID. Current preparation code handles it for legacy recovery. The architecture overview still describes thread-first. [Authorization] · [Identity wait] · [Custom reporter] · [Legacy recovery] · [Overview] | Records intent before pane/start effects. Pins the old owners, verifies the new pane/session pair, and publishes ownership only after both checks. Unknown creation is reconciled or abandoned. The legacy helper avoids repeating a `thread/start` found in flight after a restart. [Owner replacement] · [Legacy journal] |
| [Synapse] | A daemon submits ordinary prompts with `agent.prompt`. For slash controls such as compact/clear it checks state and identity, then uses `pane.send_text` and a separate Enter so a pasted slash command is interpreted as a command. Restart/retire go through the control dispatcher. Its guarded send also checks for a visible draft. [Control dispatch] · [Draft check] | Reads provider session evidence from Herdr and treats it separately from terminal/pane identity. The code explicitly accounts for Codex replacement identity arriving after a bootstrap brief begins. Pre-turn identity on arbitrary blank Codex launches is unconfirmed. [Session metadata] · [Late report] | Rebinds by session evidence and can advance its own roster generation. A different conversation can keep the member name and read position while restarting the briefing. A same-ID compact phase triggers rebriefing without rotating the generation. [Rebind rules] |
| [Horchestra] | Sends with `agent prompt`; the outbox checks screen state and can defer while a draft is present. Its Claude/Antigravity respawn uses two Ctrl+C keys, waits for the shell, then starts with the exact recorded session. A Claude clear path submits `/clear` through its prompt wrapper. [Outbox] · [Respawn] · [Clear path] | Reads Herdr's session field. The attempt to respawn stops if no session ID is known. Fresh pre-turn allocation was unconfirmed. [Session lookup] · [Respawn] | Stores Role-to-session/terminal data. It can recognize a changed conversation on the last verified terminal or follow Claude transcript lineage after clear; exact-session resume preserves the conversation on restart. The terminal-based adoption rule is Horchestra's, independent of provider identity. [Role check] |
| [horch] | Launches workers with Herdr. Restart sends `/exit` to Claude/Codex or `/quit` to Pi through the pane, waits for shell evidence, then starts a fresh process. Its separate release operation can close a pane and verify process cleanup. Delivery uses Herdr prompt submission. [Restart] · [Delivery] · [Release] | Live readiness and a stored launch registration drive the inspected restart path. No pre-turn native ID acquisition was found in that path. [Restart] | Keeps claim/dispatch state, replaces the active dispatch after the new worker is ready, then briefs it again. Release can transfer responsibility to another live worker. An unconfirmed brief stops the restart flow for inspection. [After restart] · [Release] |
| [Cadence] | Uses `agent start` and `agent prompt`; cancellation sends Ctrl+C and cleanup can close the tab. No clear or compact implementation was confirmed in the inspected control path. [CLI adapter] · [Cancel source] | Uses Herdr agent name and tab/pane tracking for the managed worker. Acquisition of a pre-turn conversation ID was unconfirmed. [Worker record] | Persists run and worker state. Its `resume` concerns the run in its recorded workspace. A native session handoff was unconfirmed in that path. [Run resume] |
| [Pi Herdsman] | Starts managed Pi agents in Herdr and uses an in-process Pi extension and its mailbox for managed work. The receiving extension calls `sendUserMessage` and can abort through Pi's context. Managed task delivery does not type into the pane. External exit/clear/compact parity across providers was unconfirmed. [Mailbox receiver] · [Abort] | The extension observes `session_start` and obtains Pi's ID and session file from the in-process session manager. This is a provider-owned identity path. [Startup] · [Session evidence] | Continuation creates a distinct agent generation with bound provenance and carried evidence. It restores a saved directory and prepares a continuation handoff. [Resume contract] |
| [Herdr Oh My Agent] | An OpenCode extension mirrors an existing child into a Herdr pane using `opencode attach --session`. The launch command goes to a shell. The extension observes the existing child and optionally closes its mirror on idle/delete. It does not dispatch the child's work through the editor. [Attach and report] · [Lifecycle] | Reads the OpenCode ID from `session.created` or `session.updated` and reports it with `pane report-agent-session`. The creation event supplies the ID without needing an editor prompt from this plugin. Relative timing of the child's first model request was untested. [Lifecycle] | Maps a child session ID to a mirror pane. Reattaching that ID presents the same conversation. Task reassignment is outside the observed mirror code. [Attach and report] |
| [Herdr Agent Team] | Manifest actions initialize Markdown role files and start a leader. The start action focuses an existing named leader or opens/starts a pane and hands it the initial brief with `agent prompt`. No dedicated interrupt, clear, compact or restart controls were confirmed. [Team actions] · [Leader start] | It uses the Herdr name and pane ID at startup. The reviewed launch action does not request a native session ID before prompting. [Leader start] | The Markdown playbook and roles are available to the next leader. Verified conversation or assignment handoff was unconfirmed. [Team actions] |
| [Orchestrator Inbox] | A Herdr App gallery layout for triage, focus and transcript review. It reads Core state through the Herdr App mod API. [Inbox view] | Displays available agent/session records. No pre-turn ID acquisition path was confirmed. [Inbox view] | Retained transcripts support review. No seat or Task transfer was confirmed. [Inbox guide] |

The surveyed controllers' release paths use their own roster and process
cleanup. The only occurrences of `pane.release_agent` in the inspected public
controller trees were schema fixtures. For example, horch verifies its own
worker release and pane cleanup. That operation is distinct from Herdr
giving up a hook reporter's lifecycle authority. [Release] · [Release source]

## Installed plugin files

These three public checkouts were present under `~/.config/herdr/plugins/`.
Their presence does not establish whether the running Herdr session enabled them.

| Plugin | Controls, early ID, input and handoff |
| --- | --- |
| clauth | The Herdr actions and detection/status hooks publish account metadata. Its Claude Code integration can supply `clauth resume` as a Herdr resume command using `pane report-agent-session` without overriding the observed provider ID. That path resumes the same conversation under the recorded profile. A separate headless MCP delegate path pins a Claude session ID at launch, can cancel the managed job, and resumes by an exact transcript ID. The headless job is independent of the interactive pane's editor and does not transfer a Formation seat. [Herdr manifest] · [Resume reporter] · [Delegate launch] |
| Auto Title | Reads available observations and applies labels. The inspected code does not establish early conversation IDs, inject work, manage agent exits, or migrate assignments. [Title reads] · [Label write] |
| Reviewr | Manifest actions/events manage its review pane and track surrounding agent activity. The inspected pane close is for the review UI. Early provider ID acquisition, injecting work and transferring agent ownership were unconfirmed. [Reviewr manifest] · [Review pane lifecycle] |

## Options for Azami

1. **Verify a native launch before seating.** For an existing Claude Code
   pane, use the startup report from the installed integration and keep the
   current binding checks. For managed Codex launch, the strongest local
   evidence is the earlier private App Server case: a loaded ID and a native
   queue already worked before a turn. A launch owner would need to prove
   that the ID is the exact foreground thread in its pane, including on a
   thread/tab change or replacement. Test an untouched blank pane, seat it,
   and deliver the real Task once through the native queue. A startup UUID,
   a launcher reply, or a successful session report alone does not prove that
   the queue can accept the address. Keep `seat_identity_pending` where either
   proof is missing. [Azami Codex fixture] · [Azami observation] · [Seat revision]
2. **Use the owning provider for lifecycle actions.** An owned Codex App
   Server exposes `turn/interrupt` and `thread/compact/start`. The latter
   responds before compaction finishes, so await provider evidence. Clearing
   context can start a fresh thread. Closing a client or unsubscribing from a
   thread differs from terminating the provider process. For an existing
   arbitrary TUI, this survey found no stable Herdr RPC that performs those
   provider operations without writing terminal input. A plugin can present
   capability and status for a verified binding. Its startup hook or action
   does not itself grant provider control. [Codex App Server] · [Socket API]
3. **Hand off the logical assignment with an explicit identity change.**
   Keep same-conversation resume, same-ID compaction, and a new conversation
   separate. Use a newly verified Node/pane/session revision for the new
   seat, invalidate old delivery authority, then make current Tasks and
   results available through Azami. Reuse existing seating/Task state as the
   source of truth. A label, reused pane, observed idle state, or saved
   resume command alone is insufficient. Persist the expected old and new
   binding for a retryable handoff and reconcile an unknown launch or
   delivery before another submission. Synapse's rebrief and Supervisor's
   ownership journal show useful precedents. Azami also needs the existing
   delivery and Receipt guarantees across that transition. [Rebind rules] ·
   [Owner replacement] · [Seat revision] · [Azami delivery]

[stable documentation index]: https://herdr.dev/llms.txt
[agent guide]: https://herdr.dev/agent-guide.md
[TUI marketplace]: https://herdr.dev/tui/plugins/
[Herdr App gallery]: https://herdr.dev/gallery/
[GitHub topic search]: https://github.com/search?q=topic%3Aherdr-plugin+orchestration&type=repositories
[Agent automation]: https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/agent-automation.mdx
[Socket API]: https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/socket-api.mdx
[Launch source]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/agents.rs#L145-L225
[Reporting source]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/panes.rs#L1599-L1656
[Release source]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/panes.rs#L1890-L1909
[Integration authoring]: https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/add-herdr-support.mdx
[Integrations]: https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/integrations.mdx
[Pi hook]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/integration/assets/pi/herdr-agent-state.ts#L229
[OpenCode TUI source]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/integration/assets/opencode/herdr-tui-session.js
[Restore]: https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/session-state.mdx#native-agent-session-restore
[Plugins]: https://github.com/herdrdev/herdr/blob/v0.9.5/docs/next/website/src/content/docs/plugins.mdx
[Claude Code hooks]: https://code.claude.com/docs/en/hooks#sessionstart
[Codex hook source]: https://github.com/herdrdev/herdr/blob/v0.9.5/src/integration/assets/codex/herdr-agent-state.sh#L51-L90
[Codex App Server]: https://learn.chatgpt.com/docs/app-server
[Azami Codex fixture]: codex-fresh-seat.md
[Azami observation]: ../../plugins/herdr/src/observation.rs#L254
[Seat revision]: ../../apps/server/src/workers/registry.rs#L754
[Azami delivery]: ../adr/0004-delivery-and-state.md

[Herdr Supervisor]: https://github.com/Ejlonn/herdr-supervisor/tree/3c60fde4c196ca91a9a46ef567537be599b736e6
[Launch and identity]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_sessions.py#L956-L1060
[Prompt transport]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_cli.py#L262-L300
[Authorization]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_sessions.py#L1667-L1673
[Identity wait]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_sessions.py#L651-L671
[Custom reporter]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_native_identity.py#L21-L69
[Legacy recovery]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_sessions.py#L1867-L1890
[Overview]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/docs/ARCHITECTURE.md#L13
[Owner replacement]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_sessions.py#L1953-L1977
[Legacy journal]: https://github.com/Ejlonn/herdr-supervisor/blob/3c60fde4c196ca91a9a46ef567537be599b736e6/src/herdr_codex_reset.py#L409-L426
[Synapse]: https://github.com/vitalysim/herdr-synapse/tree/b8a5c5f27ddc4ddb23a4b6ee929ee3adc3bb9f6a
[Control dispatch]: https://github.com/vitalysim/herdr-synapse/blob/b8a5c5f27ddc4ddb23a4b6ee929ee3adc3bb9f6a/herdr_team/daemon.py#L4153-L4320
[Draft check]: https://github.com/vitalysim/herdr-synapse/blob/b8a5c5f27ddc4ddb23a4b6ee929ee3adc3bb9f6a/herdr_team/daemon.py#L5870-L5920
[Session metadata]: https://github.com/vitalysim/herdr-synapse/blob/b8a5c5f27ddc4ddb23a4b6ee929ee3adc3bb9f6a/herdr_team/roster.py#L298-L358
[Late report]: https://github.com/vitalysim/herdr-synapse/blob/b8a5c5f27ddc4ddb23a4b6ee929ee3adc3bb9f6a/herdr_team/daemon.py#L3081-L3095
[Rebind rules]: https://github.com/vitalysim/herdr-synapse/blob/b8a5c5f27ddc4ddb23a4b6ee929ee3adc3bb9f6a/herdr_team/daemon.py#L2979-L3016
[Horchestra]: https://github.com/simonedaniotti/horchestra/tree/94de94a1666a28489bb124388ca379d618ef899f
[Outbox]: https://github.com/simonedaniotti/horchestra/blob/94de94a1666a28489bb124388ca379d618ef899f/outbox.py#L196-L269
[Respawn]: https://github.com/simonedaniotti/horchestra/blob/94de94a1666a28489bb124388ca379d618ef899f/team.py#L1286-L1345
[Clear path]: https://github.com/simonedaniotti/horchestra/blob/94de94a1666a28489bb124388ca379d618ef899f/team.py#L2596-L2607
[Session lookup]: https://github.com/simonedaniotti/horchestra/blob/94de94a1666a28489bb124388ca379d618ef899f/team.py#L284-L307
[Role check]: https://github.com/simonedaniotti/horchestra/blob/94de94a1666a28489bb124388ca379d618ef899f/team.py#L196-L217
[horch]: https://github.com/ellingtonsp/herdr-orch/tree/83b701fed49f48a2a16a9cad3f5613aef615639d
[Restart]: https://github.com/ellingtonsp/herdr-orch/blob/83b701fed49f48a2a16a9cad3f5613aef615639d/internal/daemon/workers.go#L548-L661
[After restart]: https://github.com/ellingtonsp/herdr-orch/blob/83b701fed49f48a2a16a9cad3f5613aef615639d/internal/daemon/workers.go#L663-L709
[Delivery]: https://github.com/ellingtonsp/herdr-orch/blob/83b701fed49f48a2a16a9cad3f5613aef615639d/internal/daemon/delivery.go#L415-L439
[Release]: https://github.com/ellingtonsp/herdr-orch/blob/83b701fed49f48a2a16a9cad3f5613aef615639d/internal/daemon/workers.go#L803-L879
[Cadence]: https://github.com/zhenyufu/herdr-cadence/tree/8a8f8b988d832741567fff7a28bbc413254a878e
[CLI adapter]: https://github.com/zhenyufu/herdr-cadence/blob/8a8f8b988d832741567fff7a28bbc413254a878e/src/herdr.rs#L214-L228
[Cancel source]: https://github.com/zhenyufu/herdr-cadence/blob/8a8f8b988d832741567fff7a28bbc413254a878e/src/app.rs#L1398-L1447
[Worker record]: https://github.com/zhenyufu/herdr-cadence/blob/8a8f8b988d832741567fff7a28bbc413254a878e/src/model.rs#L73-L109
[Run resume]: https://github.com/zhenyufu/herdr-cadence/blob/8a8f8b988d832741567fff7a28bbc413254a878e/src/app.rs#L193-L234
[Pi Herdsman]: https://github.com/boadij/pi-herdsman/tree/b2a64ca869a743da1f6bf4ab4b2f7b0c07f449a4
[Mailbox receiver]: https://github.com/boadij/pi-herdsman/blob/b2a64ca869a743da1f6bf4ab4b2f7b0c07f449a4/extension/managed-agent-runtime.ts#L3632-L3649
[Abort]: https://github.com/boadij/pi-herdsman/blob/b2a64ca869a743da1f6bf4ab4b2f7b0c07f449a4/extension/managed-agent-runtime.ts#L3444-L3475
[Startup]: https://github.com/boadij/pi-herdsman/blob/b2a64ca869a743da1f6bf4ab4b2f7b0c07f449a4/extension/managed-agent-runtime.ts#L3977
[Session evidence]: https://github.com/boadij/pi-herdsman/blob/b2a64ca869a743da1f6bf4ab4b2f7b0c07f449a4/extension/managed-agent-runtime.ts#L552-L581
[Resume contract]: https://github.com/boadij/pi-herdsman/blob/b2a64ca869a743da1f6bf4ab4b2f7b0c07f449a4/docs/reference/agent.md#resume_agent
[Herdr Oh My Agent]: https://github.com/GavinTomlins/herdr-oh-my-agent/tree/5fa4c2ff8e022861998722cad54f8cedd0fbd41d
[Attach and report]: https://github.com/GavinTomlins/herdr-oh-my-agent/blob/5fa4c2ff8e022861998722cad54f8cedd0fbd41d/packages/herdr-subagent-panes/index.ts#L151-L205
[Lifecycle]: https://github.com/GavinTomlins/herdr-oh-my-agent/blob/5fa4c2ff8e022861998722cad54f8cedd0fbd41d/packages/herdr-subagent-panes/index.ts#L207-L236
[Herdr Agent Team]: https://github.com/gdli6177/herdr-agent-team/tree/12e43cdd1cba7f78897a46564a88ddf8b90948df
[Team actions]: https://github.com/gdli6177/herdr-agent-team/blob/12e43cdd1cba7f78897a46564a88ddf8b90948df/herdr-plugin.toml
[Leader start]: https://github.com/gdli6177/herdr-agent-team/blob/12e43cdd1cba7f78897a46564a88ddf8b90948df/src/start-team.mjs#L25-L92
[Orchestrator Inbox]: https://github.com/asantos00/herdr-orchestrator-inbox/tree/aae3935e7023a93676bd3c9c8ccb05000c1d69ce
[Inbox view]: https://github.com/asantos00/herdr-orchestrator-inbox/blob/aae3935e7023a93676bd3c9c8ccb05000c1d69ce/mods/orchestrator-inbox/main.js
[Inbox guide]: https://github.com/asantos00/herdr-orchestrator-inbox/blob/aae3935e7023a93676bd3c9c8ccb05000c1d69ce/README.md
[Herdr manifest]: https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/herdr-plugin/herdr-plugin.toml
[Resume reporter]: https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/src/hook_resume.rs#L145-L210
[Delegate launch]: https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/src/mcp/mod.rs#L4140-L4190
[Title reads]: https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/internal/app/app.go#L191
[Label write]: https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/internal/labels/labels.go#L187
[Reviewr manifest]: https://github.com/persiyanov/herdr-reviewr/blob/bb71050caa5d3a0b1a414527783eb7a772447f9f/herdr-plugin.toml
[Review pane lifecycle]: https://github.com/persiyanov/herdr-reviewr/blob/bb71050caa5d3a0b1a414527783eb7a772447f9f/src/herdr.rs#L356-L371
