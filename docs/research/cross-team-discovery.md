# Cross-team discovery and contact: source research

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The need review found this necessary for Stage 2.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

Research only; no design, implementation, recommendation, or final verdict.

## Scope and evidence

- Inspected checkout: `06c2946dc8bd63fef53794232e0f0932486dbf48`, 2026-12-14. Initially clean. Compared with the locally available `origin/develop`: 9 commits unique to HEAD, 1 unique to origin. No fetch was performed. The origin-only commit was `548ddcd` (a documentation record); the checkout includes seated-authority and the historical seating operation with `--add` changes. Findings below describe this checkout, not an attestation of the installed binary or deployed server.
- The supplied incident says an infrastructure-repository coordinator could no longer contact the Azami coordinator directly and a person relayed the text; an earlier external communication tool had allowed direct contact. This is reported context, not a reproduced incident. The previous tool, failure cause, actual origins, and actual team seats were not inspected.
- Source references are relative to this worktree. “Fact” means inspected source/documentation. “Inference” identifies implications that were not tested. “Unknown” identifies missing deployment evidence.

## 1. Who can see another team's information today?

### Facts

There is no `team` command, `member list`, or a dedicated coordinator lookup command in this checkout. The top-level command enum is `apps/cli/src/lib.rs:77`; `MemberCommand` contains only `Current` at `apps/cli/src/member_current.rs:13`. Run operations contain status/start/seat/abandon-input/end, not a list operation (`apps/cli/src/formation.rs:1618`). The Formation RPC service likewise exposes no general Run directory (`packages/protocol/proto/azami/v1/formation.proto:112`).

| Actor | Existing read authority and limits | Source |
| --- | --- | --- |
| Operator | A known Run can be addressed, but authorization requires its stored owner to match. Status includes counts and Delivery/cancellation evidence. Report reads are allowed for the owner's Tasks; inbox itself requires a Member recipient identity. | `packages/application/src/authorization.rs:66`, `:85`, `:113`, `:123`; `packages/application/src/run_reads.rs:138`, `:207`, `:288` |
| Coordinator Member | Its token addresses only its own Run, even when another Run has the same Operator. Current Role and seat binding must match. In its own Run it can read status, Delivery evidence, Task reports, and the seating projection through the picker RPC. It cannot use its current Run token to inspect another Run. | `packages/application/src/authorization.rs:66`, `:95`, `:106`, `:123`; `apps/server/src/run_commands.rs:348` |
| Ordinary Member | Same Run scope check. Within that Run, status exposes aggregate counts but omits coordinator-wide Delivery evidence; cancellation detail is limited to its assigned Tasks. Report reads are limited to its Tasks; inbox is its own. It cannot read the picker seating projection, which requires Seat authority. | `packages/application/src/authorization.rs:113`, `:123`, `:132`; `packages/application/src/run_reads.rs:148`, `:188`, `:207`; `apps/server/src/run_commands.rs:350` |

the historical Run status command does not return a Member roster or a coordinator ID: its projection contains Formation ID, state, counts, sequence, and Delivery/cancellation evidence (`packages/application/src/run_reads.rs:207`). Picker seating does return Role/Member/Node/pane/session IDs for an explicitly selected, authorized Run (`apps/server/src/run_commands.rs:368`); that is an RPC used by seating, not an existing `member list` CLI. The coordinator Role is stored in the Formation definition (`domain/formation/src/definition.rs:31`), but PickerSeating's fields do not explicitly identify which Role is coordinator (`packages/protocol/proto/azami/v1/formation.proto:987`).

There is a separate deployment-wide pane inventory. Any authorized active Member, coordinator or ordinary, can call `ListMemberPanes` after validation against its own Run. The server then enumerates Worker observations without filtering them to that Run, returning Node ID, pane ID, label, freshness, eligibility, and seating issue. It deliberately omits session, binding, seating, and activity fields (`apps/server/src/run_commands.rs:274`). historical Member-authorized pane listing uses that restricted RPC (`apps/cli/src/formation.rs:1721`). Operator `pane list` uses the full picker observations, but its CLI rendering remains a pane inventory, not a Run directory (`apps/cli/src/formation.rs:1703`, `:1959`).

the historical current-seat command finds all active seats matching the verified local binding, not all teams or other Members. Storage scans Run histories, skips ended Runs, and matches the exact seat binding (`packages/storage/src/ledger.rs:809`, `:825`, `:837`). Output contains Run, Member, Role, and next commands (`apps/cli/src/member_current.rs:18`, `:43`). A session already seated in multiple Runs can discover those seats. Discovering a seat does not itself authorize a subsequent operation (`docs/member-current.md:50`).

Ended Runs are not active discovery results. Member reads after Run end are restricted to the final coordinator's late Receipt path; owning Operator reads remain distinct (`packages/application/src/authorization.rs:139`).

## 2. Same server or different servers for different repositories?

### Facts

- The documented architecture is one central server and one ledger per deployment, serving multiple Nodes (`docs/adr/0007-phase-1-scope-and-central-server.md:15`). Storage is the adapter for the deployment's single SQLite or PostgreSQL database (`docs/adr/0002-layout-and-boundaries.md:69`). Server startup connects its configured database (`apps/server/src/lib.rs:373`). The discovery query enumerates distinct Run IDs from that ledger (`packages/storage/src/ledger.rs:825`).
- Formation and Run-start structures do not carry a repository identity: Formation stores ID, coordinator Role, Roles, and Task defaults; RunStart stores the definition/digest and version facts (`domain/formation/src/definition.rs:31`; `domain/formation/src/run.rs:18`). A repository path is not the Run authorization boundary.
- System/user configuration selects a single `server_url`; repository policy has no `server_url` field (`packages/config/src/schema.rs:15`, `:36`, `:60`). `AZAMI_SERVER_URL` can override system/user selection (`docs/configuration.md:47`). Saved credentials are scoped to origin and credential kind (`docs/configuration.md:95`).
- The present client bearer maps to the fixed deployment Operator identity `operator`, not to distinct human accounts (`apps/server/src/lib.rs:140`; `packages/application/src/authorization.rs:55`). The domain still checks the stored owner (`packages/application/src/authorization.rs:85`).

### Inferences and unknowns

Different repository working directories can use the same deployment and therefore the same ledger. A different repository does not, by itself, imply a different server. Separate configured origins/deployments remain possible, but the inspected API has no server federation or cross-origin Run directory (`packages/protocol/proto/azami/v1/formation.proto:23`, `:112`). Changing an origin alone does not establish Member authority in that deployment.

The infrastructure and Azami teams' actual origins, database arrangements, and shared or separate credentials are unknown. No live configuration, database, Worker, or Herdr inspection was performed.

## 3. What exists, and what is absent, after finding a coordinator?

### Facts

- Wire `Message` already holds a stable ID and body. `Delivery` adds Run, Task/legacy assignment ID, recipient Member, pane, expected session, and action (`packages/protocol/proto/azami/v1/formation.proto:379`, `:406`).
- The current public creation path is `CreateAssignment`/Task creation, not arbitrary send. It authorizes the current coordinator and an assignee seated in that same Run (`packages/application/src/authorization.rs:116`). The server creates and dispatches the associated Delivery and Message (`apps/server/src/run_commands.rs:440`, `:513`). Operator status/seating authority does not itself grant Task creation authority.
- Domain Delivery registration requires an open Task and that Task assignee's current binding (`domain/formation/src/run.rs:726`). Worker rendering requires Run/Member/Task context and includes a result-report command (`apps/worker/src/delivery.rs:988`).
- Native submission already handles Codex queue and Claude socket routing after identity verification (`apps/worker/src/delivery.rs:1141`). Codex process completion alone is recorded as uncertain (`apps/worker/src/delivery.rs:1184`).
- The reusable `azami-message` adapter accepts text, destination, correlation key, and deadline; authorization, retry policy, and durable records belong to its caller (`packages/message/src/lib.rs:19`, `:43`). It is a library contract, not a public cross-team messaging endpoint.

### Gap description (inference from these contracts, not a design)

A discovered coordinator ID supplies neither authority to act in its Run nor a Task-independent send operation. The current contracts do not represent a sending Member in Run A contacting a coordinator in Run B, acceptance policy for that contact, or a non-Task conversation's durable lifecycle and inbox presentation. Existing text transport is therefore only part of the path. With separate deployments, destination-server discovery/authentication/routing are additionally absent from the inspected service surface. No new command, schema, or authorization policy is proposed here.

## 4. Information exposure boundaries

### Facts

- Another Run is rejected for a Member before loading its history (`packages/application/src/run_reads.rs:337`). Owner matching protects Operator Run operations at the application boundary (`packages/application/src/authorization.rs:85`).
- Current deployment authentication provides only one Operator identity. The present configuration is not evidence of multi-Operator tenant isolation (`apps/server/src/lib.rs:153`; `packages/application/src/authorization.rs:55`).
- Pane labels are already deployment-visible to ordinary Members; documentation explicitly says not to put private work names or secrets in them (`docs/seated-run-commands.md:23`). The restricted Member projection excludes raw sessions and other Runs' seating/Task content (`apps/server/src/run_commands.rs:290`). Full picker seating includes session IDs (`apps/server/src/run_commands.rs:375`).
- Task inbox content includes assigned Task notices, and report bodies are retrieved only after Task-read authorization (`packages/application/src/run_reads.rs:245`, `:288`, `:323`, `:546`). Status is not a generic Task-body dump (`packages/application/src/run_reads.rs:207`).
- Binding discovery trusts the Worker/OS-user boundary; it is not process isolation among agents sharing an OS user (`docs/adr/0003-protocol-transport-and-auth.md:122`).

### Risks inferred, not observed leaks

Reusing a full picker or unrestricted Run history as a team directory could expose more than names: session IDs, seating relationships, cancellation reasons, or work content. A label may itself reveal a project even when Task bodies are absent. A future multi-Operator interpretation cannot assume today's shared pane inventory is tenant-filtered. These are implications of the cited projections, not evidence that this incident leaked information or a proposal for new safeguards.

## 5. Existing commands, configuration, and documentation paths

### Facts and their limits

| Existing path | What it can establish | What it does not establish |
| --- | --- | --- |
| `azami config explain` | Selected settings and provenance, locally and without contacting the server. Origin selection and origin-scoped credentials are documented. | Does not list teams, grant another Run's authority, or send contact. Not executed in this research. (`docs/configuration.md:33`, `:43`, `:47`, `:95`) |
| the historical current-seat command | The verified current pane's active Run/Member/Role seats, including multiple seats. | Not other coordinators or a deployment team list. (`apps/cli/src/member_current.rs:13`; `packages/storage/src/ledger.rs:837`) |
| historical Member-authorized pane listing | Deployment pane labels and readiness using existing Member authority; may give a human a naming clue. | No authoritative mapping from label to team/coordinator; no contact operation. (`apps/server/src/run_commands.rs:274`; `apps/cli/src/formation.rs:1721`) |
| Historical status for an explicitly selected Run and Member | Status for a Run where that Member is actually authorized. Operator mode can read its owned known Run. | No roster, coordinator lookup, or arbitrary other-Run access. (`apps/cli/src/formation.rs:1620`; `packages/application/src/run_reads.rs:207`) |
| Existing seating and Task/report workflow | Authorized Operator/coordinator can seat a session in an existing vacant Role; a coordinator can then give a bounded Task to that same-Run Member, whose report is readable under the normal rules. | This changes seating/work state and creates actual work; it is not a read-only lookup or existing cross-team message command. None was performed. (`apps/cli/src/formation.rs:1647`; `packages/application/src/authorization.rs:116`, `:123`; `docs/seated-run-commands.md:45`) |

### Inferences and unknowns

If the incident is only a lost local seat or mistaken origin, existing discovery/configuration documentation may explain it without adding functionality; there is no incident evidence establishing that cause. Already-authorized membership in a shared Run can use the current Task/report workflow, subject to its actual work semantics. Supplying known IDs alone cannot overcome Run scope. A manually shared directory or the previously used external tool could convey contact information outside Azami, but its availability, permissions, and direct-send behavior were not investigated. None of these observations is a selected solution.

## Verification record

Executed: the assigned inbox read; Git status/HEAD/divergence/log inspection; repository text searches and source/document reads. Some initial path/glob searches failed because those guessed paths did not exist; corrected searches located the relevant sources. Reviewed this file and final worktree status.

Not executed: workspace checks, OpenSpec validation, automated tests, live cross-Run access probes, configuration explanation, provider delivery trials, or service inspection. No server, Worker, Herdr, user settings, implementation, or design files were changed. Only this uncommitted research file was written; no commit or push.
