# Clearing an agent conversation while keeping its Azami seat

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The need review found this necessary and deferred it.

## Sources and method

- Candidate: Azami `5d9f806`. The [earlier seat restoration research](seat-restoration-fixture.md)
  exercised a real disposable Azami deployment with a simulated Herdr. Changing
  only its reported conversation ID stopped discovery and old-credential use.
  The ledger still held the seat and its open Task.
- This trial used Codex CLI 0.177.4, Claude Code 2.1.346, and Herdr 0.9.5 on
  macOS. Headless Herdr, shell, agent homes, XDG directories, and installed hooks
  were private to the trial. The agents completed synthetic turns and compaction
  with fixed responses from a local fixture. No daily panes or Azami server were
  used. Read the pane and its native `agent_session` via `herdr pane get`;
  native transcript metadata is separate evidence.
- [Codex commands](https://learn.chatgpt.com/docs/developer-commands?surface=cli)
  distinguish `/clear` (new chat plus cleared display), `/new` (new chat),
  `/compact` (summary of the current chat), and resuming a saved conversation.
  [Claude Code commands](https://code.claude.com/docs/en/commands) list `/new`
  as an alias of `/clear`, and `/compact` summarizes earlier context.
  [Claude Code resume](https://code.claude.com/docs/en/how-claude-code-works)
  retains the session ID. [Claude Code hooks](https://code.claude.com/docs/en/hooks#sessionstart)
  distinguish startup, clear, compact, and resume. [Herdr integrations](https://acrogenesis.com/herdr/docs/integrations/)
  report native session identity separately from screen-derived activity.

## Observed native IDs in disposable Herdr

A–D denote distinct IDs within each agent's trial. The Herdr pane ID and
terminal ID stayed the same throughout each row and between operations.
The session source also stayed constant (`herdr:codex` or `herdr:claude`).

| Operation, in order | Codex | Claude Code |
| --- | --- | --- |
| Initial conversation and successful `/compact` | A → A; TUI showed context compacted | A → A; TUI showed compacted |
| `/clear` then a turn | Herdr still showed A before the turn, B after it | B already visible before the turn |
| `/new` then a turn | Herdr still showed B before the turn, C after it | C already visible before the turn |
| `/exit`, then resume C by explicit ID | No session after exit or before the resumed first turn; C after it | No session after exit; C already visible on resume before a turn |
| `/exit`, then bare launch | No session before the first turn; D after it | D already visible before the first turn |

Codex's first pass without approved hooks produced distinct local rollouts and
a compaction record but no native Herdr ID. The table uses the repeat with the
installed hook approved through `/hooks` in the disposable home. The fact that
Herdr can temporarily show the previous ID is an observation about its report
timing. This does not establish whether an Azami command or Delivery would
succeed in that interval. No real provider credentials, Azami authorization
reproduction, Herdr restart, Mac reboot, or workspace test suite were used.
Disposable scripts and output are in `<hook fixture directory>` and
`<seat fixture directory>` (`trial.py`, `evidence.txt`).

## Code facts

- The seat binds Node, pane, and session (`domain/formation/src/run/seating.rs:25`).
  The session component is the native ID namespaced by its source and agent
  kind. A display label remains separate (`plugins/herdr/src/observation.rs:340`,
  `:347`). A terminal ID or title cannot substitute for that tuple.
- Fresh Worker verification requires the exact session on the exact pane
  (`apps/worker/src/observations.rs:75`). The server requires a current
  matching observation (`apps/server/src/observations.rs:169`) and keeps a
  revision across observations only while the session matches (`:303`).
  Credential confirmation and use recheck the seat and revision
  (`apps/server/src/worker_access.rs:138`, `:171`). A new conversation leaves
  the recorded seat and work in place, but cannot use that seat's authority.
- The installed Herdr hooks report an ID and a start source. Those describe
  the new session to Herdr. Azami consumes source, agent kind and ID; it has
  no evidence linking that session to authorized succession from the old
  seat. The trust boundary is the Worker/OS user, not process isolation
  (`docs/member-current.md:45`). Herdr's hook trust or process detection
  does not itself attest which agent is entitled to an Azami seat.
- Leaving a role checks open Tasks and unresolved input notices; a coordinator
  cannot be vacated alone (`domain/formation/src/run/seating.rs:291`).
  Moving a Member requires the original binding and a different role
  (`:355`). Adding a seat cannot reuse a retired Member ID. The domain
  Transfer capability checks the exact Task set and unresolved input, but
  is not exposed by Stage 1 CLI (`openspec/changes/rename-run-to-team/design.md:194`).
  Registered Deliveries retain their original destination
  (`domain/formation/src/run.rs:798`, `:843`), so an ID change alone cannot
  redirect pending delivery.

## Inferences and existing options

- The same pane, title, agent kind, and an ended previous process are
  compatible with both an intended restart and a replacement agent in the
  same pane. A genuine `clear` or `startup` event can establish lifecycle,
  not permission to inherit work. Automatic recognition would depend on
  separately verifiable authorization from the original seat or owning
  Operator, plus verified continuity to the specific successor and checks
  against stale observations, concurrent changes, and unresolved deliveries.
  Even a settled Task answers only whether handoff is convenient, not who
  is authorized. A coordinator replacement would otherwise inherit authority
  across the Team.
- If the aim is fewer context tokens, `/compact` keeps a summary and keeps
  the same conversation. This can fit between accepted Tasks. It still
  carries old information and does not prove work is closed. If the aim is
  empty conversation context, a fresh chat meets that aim but loses the
  current seat binding. A plain restart and a resume are different:
  resume restores the old context and can retain the seat after the same
  Node, pane and namespaced session are verified again.
- With current commands, run `azami member show` after resume or compaction
  and check the intended Team before accepting further work. A Result alone
  does not close a Task. If a fresh conversation is required, settle old
  work and any uncertain input before replacing eligible seats. An owning
  Operator can inspect `pane list --operator` and `team show --operator`.
  For an ordinary vacant role, current add/delete operations can place a
  fresh Member; they do not transfer Tasks or preserve its old ID.
  Rebuilding a coordinator seat also has the coordinator-presence guard.
  Documentation or existing help can explain these paths without a new
  command. Routine frequency and cost on real projects are unmeasured.
