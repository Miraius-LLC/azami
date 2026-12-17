# CLI defaults and shorter invocations

Research by member-8 on 2026-12-17. Baseline: `05595980`. This record
proposes changes. It does not change the CLI or select a rollout.

## Findings and evidence

- **The coordinator already has an all-open wait.** The installed workflow's
  private `wait.sh` reads a Team and Task IDs from its `open` file, supplies
  JSON, Progress, a two-hour deadline and an optional cursor, and prints the
  result with an exit code and return timestamp. Its temporary
  `team_actor_required` loop retries and saves a cursor when one is supplied
  on that failure. The script itself does not save the success cursor.
  The inspected open file had five rows and the separate cursor file had one.
  The coordinator reports using this workflow routinely. These are observations
  from one workflow, without a usage frequency or latency measurement.
- **The same objective already has a shorter invocation.** At this commit,
  `azami --json task wait -p` in an unambiguous coordinator seat waits on all
  readable open Tasks for one Team, including Tasks added while waiting and
  Tasks inherited from a predecessor. It can wait on an empty Team. The selection
  uses ledger order and the current coordinator's authority. It is broader than
  “Tasks I created” and broader than a manually curated list of five. Explicit
  Task IDs remain the way to watch a subset. The command defaults to 300 seconds
  and returns one match. Keeping the two-hour deadline requires
  `--timeout 7200`. Without `--after`, an open Task's Reports can appear again.
  [Help and cursor](../../apps/cli/src/task_wait.rs#L10),
  [coordinator scope and selection](../../packages/application/src/run_reads.rs#L690),
  [public workflow](../task-wait.md).
- **Members already have two useful defaults.** `member show` targets
  `self` and lists verified seats. `task write` and `task read` already
  omit the Task selector for one currently held open Task. The Member skill
  uses a selector-free Task list, teaches both defaults, and still carries
  exact Task and Team IDs in its write example. The coordinator skill still
  shows an explicit Team for all-open waits. Native delivery already gives
  compact per-delivery commands where safe, such as `task write SHORT -k result`
  and `message read SHORT`, with full identifiers and explicit scope as a
  fallback. These are published instructions and templates, without telemetry
  about how often each form is run.
  [Member skill](../../apps/cli/assets/skills/azami-member/SKILL.md#L18),
  [coordinator skill](../../apps/cli/assets/skills/azami-coordinator/SKILL.md#L21),
  [delivery templates](../../apps/worker/src/delivery.rs#L1450),
  [Task inference](../../packages/storage/src/ledger/member_entry.rs#L298),
  [self default](../../apps/azami/src/main.rs#L963).
- **Latest and unread are different.** Bare `message read` is already the
  received Message inbox, newest ledger sequence first, 20 entries per page.
  There is no read acknowledgement in this path. Delivery Receipt and
  `turn_started` describe delivery to the agent, without proving the Member
  used `message read`. An exact read is scoped to the authorized sender or
  recipient. Bare `task read` selects the unique eligible Task and reads its
  first page in ledger order. Reducing the page size to one would return the
  earliest Report, not the latest.
  [Message CLI](../../apps/azami/src/team_messages.rs#L83),
  [inbox query](../../packages/storage/src/ledger/messages.rs#L1359),
  [Report traversal](../../packages/application/src/run_reads.rs#L600).

## Replace the wait wrapper in two steps

1. **Use the existing path now.** Make the first example in help and in the
   coordinator skill `azami --json task wait -p`. Explain that `--team`
   is needed for ambiguous seating or to pin a recording, and explicit Task
   IDs watch a subset. Continue from `result.next_cursor` on success or the
   top-level `next_cursor` on an applicable failure. This replaces the open
   file and manual enumeration for the all-open workflow. Keep the
   `team_actor_required` workaround separate. A genuinely unauthorized
   seat must still stop, and this audit did not reproduce the transient
   rejection in the script. A wrapper's return timestamp is separate from
   the Report's time. Keep instrumentation outside the default workflow.
2. **Remember the all-open position across invocations.** Reuse the
   existing v2 cursor and prepared read channel. Load a small local
   checkpoint only after resolving the authoritative origin, immutable Team,
   Member, and ideally the placement generation already verified at Prepare.
   Separate Results-only from Progress mode. Persist only cursor metadata
   after successful output, without writing Report text or credentials.
   Update atomically and monotonically. Preserve the earlier position if
   writing the result fails, and prefer a repeat over skipping an unseen
   Report after a crash. A write to stdout cannot certify that a downstream
   consumer handled it, so keep a documented explicit replay path. Keep
   explicit Task lists and explicit `--after` deterministic and independent
   of the saved position. Give concurrent independent consumers an explicit
   cursor path rather than assigning them a shared subscription implicitly.

   On a new deployment, restored ledger or changed seat, do not silently
   reuse a position whose identity is unconfirmed. Use a ledger incarnation
   if the existing protocol exposes a reliable one. If it cannot distinguish
   the old ledger and replacement at the same origin, start with an opt-in
   remembered mode and document reset/replay before enabling it by default.
   Authorization and snapshot checks remain on every server read. Never
   advance on a failed body read or a rejected cursor. An open Result that
   was displayed but not accepted is still open in `task list`. Closure
   remains explicit. A large Report that returns only a body-read command
   needs an explicit continuation until that deferred read has a defined
   checkpoint rule.

   Acceptance for removing the wrapper: repeat the same brief invocation
   after a normal exit, a timeout, a canceled stdout consumer and a Server
   replacement. Cover Results and Progress, more than 16 open Tasks,
   Tasks added while idle, crossing Team and seat scopes, position reset,
   and two simultaneous waits. Compare returned Report IDs and sequence
   positions, including an unclosed Result. Verify definitive seat rejection
   remains visible and explicitly track the transient rejection separately.

## Selection rules

1. Resolve verified authority and scope first. An omitted Team means the
   single eligible verified Member context for the operation. Zero gives a
   typed no-match with a next step. Multiple eligible seats, names, or
   short IDs give a typed ambiguity with a few authorized candidates and
   copyable disambiguation. No write or Reader starts on an ambiguous target.
   Never fall back from a Member to Operator. Keep a deliberately multi-row
   view such as `member show`, `team list` or `pane list` a view.
2. Treat “latest” as an ordering within a verified scope and one defined
   kind of record. Ledger sequence breaks timestamp ties. It never picks a
   different Team, Task, sender, Member or destination. Prefer a before-write
   explanation over a guess. Destructive targets, cross-Team destinations,
   broadcasts, recovery tokens and retries keep explicit intent. Existing
   recovery guidance supplies immutable IDs, the original Command ID and
   original inputs, even when a fresh interactive action can be shorter.
3. Preserve display/JSON contracts when introducing a new mode. Keep
   canonical IDs and cursor fields in JSON. Abbreviate human display and
   copyable commands only where the existing short-reference resolver
   agrees. Keep list pagination and wait continuation separate from read
   checkpoints. Use the existing short-ID rules for collision behavior.
   [Short references](../../openspec/changes/shorten-cli-references/design.md).

## Inventory at 05595980

The tables cover the 45 public leaf invocations on macOS/Linux and three
hidden entries. Root and group help are included separately. Aliases and
positional/flag equivalents share an entry. Defaults are the behavior after
parsing, including values inferred by the Worker or Server. “Keep” means
retain the preceding behavior. Flags listed together have the same rule.

| Global input | Current default | Proposal |
| --- | --- | --- |
| `--lang LANGUAGE` | Leading CLI option, then `AZAMI_LANG`, user setting, OS locale and English fallback. | Keep. |
| `--json` | Off. Help and version remain display output. | Keep explicit so scripts do not depend on TTY detection or pipe heuristics. |
| `-h`, `--help`, `-v`, `--version`, `help [TOPIC]`, bare grouping | Short/detailed help and root version are explicit. No help topic renders the root. `setup` groups setup. Group names need a verb. | Keep. Improve the examples before adding shortcuts or default verbs. |

| Task command and inputs | Current default | Proposal |
| --- | --- | --- |
| `task wait [TASK]…`, `--task`, `--team` | No IDs means all open Tasks in one verified coordinator Team. IDs mean an explicit authorized subset. Omit Team only when one eligible seat resolves. | Keep selection. Lead the help with the all-open form. Do not reduce it to Tasks created by the current coordinator. |
| `task wait --after`, `--progress/-p`, `--timeout` | No cursor starts at zero. Result-only, overall 300 seconds. With explicit IDs the cursor tracks each Task and chiefly suppresses consumed Progress. All-open v2 also skips consumed Results. | Remember all-open positions as above. Keep `-p` and timeout choices explicit. |
| `task write [TASK]`, `--task`, `--team`, `--kind/-k`, `--command-id/-c`, stdin | Unique held open Task when omitted. Kind and stdin report text are explicit. A fresh ID is generated if absent. | Keep. Use `task write -k result` in the one-Task skill example. Keep copies pinned when the Task was explicitly delivered or the outcome is uncertain. Never infer Result from text or switch to the next Task. |
| `task read [TASK]`, `--task`, `--team`, `--page-token`, `--page-size` | Unique held open Task when omitted. First page from the start, 50 Reports by default and capped at 50; zero delegates to the server default. | Add a latest-Report view within the resolved Task. First expose it explicitly, then consider it for bare human use with an explicit way to list pages. Keep existing JSON and cursors. |
| `task list --team`, `--after`, `--all` | Current verified scope, first page, open view. `--all` includes closed/canceled history. | Keep view and paging explicit. Improve compact next commands. |
| `task create MEMBER/--member`, `--team`, `--summary`, `--touching`, `--acceptance`, `--command-id` | Recipient, summary and acceptance required; no editable paths if omitted; stdin is not a body; fresh ID if omitted. | Keep. The sole other Member is not necessarily the intended assignee. |
| `task close TASK/--task`, `--team`, `--command-id` | Explicit Task, verified coordinator scope, fresh ID if omitted. | Keep explicit Task and use the resolved ID in the wait result's close command. |
| `task cancel TASK/--task`, `--team`, `--operator`, `--reason`, `--command-id` | Explicit Task/reason. Verified Member coordinator by default; Operator mode is explicit and requires the Team. Fresh ID if omitted. | Keep target, reason and authority explicit. |

| Message command and inputs | Current default | Proposal |
| --- | --- | --- |
| `message read [MESSAGE]`, `--team`, `--page-token`, `--page-size` | No ID lists received Messages, latest first, first page of 20 (range 1–50). Exact ID, including eligible short IDs, reads one sent or received Message. Paging options are list-only. | Preserve an explicit inbox list. Pilot “next unread” separately before changing bare read. Define unread as successful explicit body output to the recipient CLI on the chosen scope, independent of the Delivery Receipt. If multiple are unread, the clearly named latest mode can order them by ledger sequence. Never fall back to a different scope or silently reclassify expired body metadata as a read body. Prefer a narrow local experiment over a new server read-marker protocol unless cross-machine synchronization is shown to matter. |
| `message write [DESTINATION] [MEMBER]`, `--member`, `--team`, stdin | Fresh send needs a destination (`coordinator`, `member` plus ID, or Team name/ID), or a broadcast flag. Member send can omit Team when scope is unique. Text from stdin; fresh Command ID assigned. | Keep explicit destination; the short `coordinator` target already selects the Team's coordinator. Do not guess whom to reply to from recent history. |
| `message write --all-coordinators/--all`, `--operator`, `-c/--command-id` | No broadcast or Operator fallback by default. `-c` selects lookup, without a destination and with stdin redirected from the null device, using the original Team (or explicit Operator mode). | Keep. Lookup after an uncertain write stays pinned; do not make omitted stdin or Command ID a guess. |

| Team and pane command and inputs | Current default | Proposal |
| --- | --- | --- |
| `team show [TEAM]/--team`, `--operator` | Verified Member scope if one resolves. Operator must name a Team. | Keep. |
| `team list --machine`, `--operator`, `--page-size`, `--page-token` | Active authorized Teams across Nodes unless filtered. Member directory can use verified seats without a Team selector; Operator explicit. First page of 50 (1–100). | Keep breadth and opt-in filter. This is the discovery command. |
| `team create NAME`, `--formation`, `--seat`, `--team`, `--operator`, `--command-id` | Name, Formation file and initial seat definitions required. Explicit Member source Team when needed, verified follow-on scope, or the enrolled unseated create path. Operator is explicit. Fresh Command ID if omitted. | Keep name and seat targets. Consider omitting Formation file only when a single repository-standard file at a canonical root is established. No search across unrelated roots and no implicit initial seating. |
| `team rename [TEAM]/--team`, `--name`, `--operator`, `--command-id` | Immutable Team ID, new name and Command ID required in practice. Help shows an optional positional, but normalization rejects missing Team. Member coordinator by default. | Keep explicit Team/name. Correct help. Consider an auto-generated ID only after verifying the same recoverable output contract as other writes. |
| `team close TEAM/--team`, `--operator`, `--command-id` | Explicit immutable Team ID. Member coordinator unless Operator is explicitly selected, fresh ID by default. | Keep. |
| `team abandon-input TEAM/--team`, `--operator`, `--delivery`, `--reason`, `--command-id` (hidden) | All recovery selectors explicit. | Keep. |
| `pane list --machine`, `--operator` | Authorized deployment inventory, not local Node only. Verified Member access or explicit Operator. | Keep. |

| Member command and inputs | Current default | Proposal |
| --- | --- | --- |
| `member show [MEMBER]/--member`, `--team`, `--operator` | Self, listing verified current seats. Explicit Member or `coordinator` selects a target, not an actor. Operator requires a Team and a non-self target. | Keep. Never turn a multiple-seat discovery view into a silent choice. |
| `member list [TEAM]/--team`, `--operator` | Verified Member context; Operator needs Team. | Keep. |
| `member add ROLE@LABEL…/--add`, `--new-role`, `--team`, `--operator`, `--command-id` | Explicit Role and label pairs; ready label must resolve uniquely; Member ID generated for a vacant or explicitly new Role. Member coordinator by default; new Command ID if absent. | Keep explicit pairs and explicit new Role mode. A ready pane is not evidence of a person's intent to seat it. |
| `member delete MEMBER…/--member`, `--team`, `--operator`, `--command-id` | Explicit Member targets, Member coordinator unless explicit Operator, fresh ID if omitted. | Keep. |
| `member move ROLE=MEMBER…/--move`, `--team`, `--operator`, `--command-id` | Explicit moves; default Member authority and generated ID. | Keep. |
| `member rebind MEMBER [TARGET]`, `--team`, `--operator`, `--command-id`, `--reconcile` | Target omission is preview (or explicit Operator recovery with an ID). Fresh ID only with a submitted target; reconcile takes the original Team, target and ID. Operator recovery uses immutable Team ID. | Keep preview-to-confirm boundary even for one visible target. |
| `member restart MEMBER`, `--team`, `--fresh`, `--command-id` | Explicit Member and fresh action, or existing ID with Team for lookup. No default to restarting another session. | Keep. |

| Setup and integration command and inputs | Current default | Proposal |
| --- | --- | --- |
| `agent run RUNTIME` | Runtime required; Claude is the only supported choice in this build. | Keep runtime explicit because the command launches a provider and the runtime set can grow. |
| `config explain` | Effective public config and sources, no selector beyond global output controls. | Keep. |
| `hooks install`, `hooks uninstall` | No selector; handle supported local Claude Code/Codex receipt hooks through existing platform/config discovery. | Keep. |
| `operator save`, `operator forget` | Current resolved server origin. Save requires token on stdin (terminal input hidden). Forget removes the local credential for that origin. | Keep origin resolution, explicit verb and input. No fallback to a token from a different origin. |
| `server start --config`, `--listen`, `--bind-address` | Configuration layering/default listener. Options override full listener or address only, respectively. | Keep. |
| `server check-ready --config`, `server migrate --config` | Same server configuration resolution. Readiness checks the configured loopback endpoint; migrate uses the resolved Ledger. | Keep and preserve config in retry guidance. No automatic migration from a read. |
| `skills show [ROLE]` | No role shows both bundles offline. | Keep offline. Avoid network seat discovery just to select one bundle; use the already short explicit role in guidance. |
| `skills install --agent`, `skills uninstall --agent`, `skills status` | Install/uninstall select detected providers when agent is omitted; status inspects local ownership/revisions. | Keep current local discovery and explicit override. |
| `worker start --config` | Uses configured/saved Worker origin, enrollment and Worker settings. | Keep. |
| `worker install --config`, `--executable`, `--working-directory` | Reuses a compatible existing registration; otherwise resolves the executable entry, user home and installation environment with enrollment validation. | Keep. |
| `worker status --config`, `worker restart --config`, `worker uninstall --config` | Service commands target the owned login service. The parser exposes global Worker `--config`; existing service selection and saved plan are authoritative for these operations. | Keep. No second service discovery rule. |
| `worker join SERVER`, `--replace`, `--config`, stdin | Server and pairing stdin required. Replacement is explicit or confirmed interactively. | Keep pinned origin and confirmation. The pairing output already supplies the next command. |
| `worker recover SERVER`, `worker pairing SERVER`, `worker revoke SERVER NODE` | Explicit origin (and Node for revoke). Pairing/revoke take explicit Operator stdin. Pairing issuance requires terminal stdout. | Keep. Never infer target Node, saved Operator authority or a new server origin for recovery. |
| `herdr-picker-popup` (hidden) | No command-specific CLI argument; requires a terminal and uses Herdr context. | Keep host-owned. |
| `hook-receipt` (hidden), installed `--worker-socket` + `--codex-home`, stdin | Private parser. Ordinary hook resolves local socket; installed Codex form pins both absolute inputs. Hook payload from stdin. | Keep generated machine-facing invocation. |

Additional implementation sources:
[command tree](../../apps/cli/src/lib.rs#L74),
[Team actions](../../apps/cli/src/formation.rs#L2808),
[Task arguments](../../apps/cli/src/formation.rs#L1113),
[Member actions](../../apps/cli/src/member_current.rs#L12),
[Member modifications](../../apps/cli/src/member_commands.rs#L9),
[Message arguments](../../apps/cli/src/team_messages.rs#L10),
[skills selection](../../apps/cli/src/skills.rs#L204),
[Worker service](../../apps/azami/src/worker_service.rs#L929),
[Worker entry](../../apps/azami/src/main.rs#L2320).

## Recommended order

1. **Help, skill, and delivery examples.** Make existing Team/Task omission
   discoverable and keep per-delivery IDs in action and recovery prompts.
   This saves the repeated IDs today, without a protocol change.
2. **Remember the coordinator's all-open wait cursor.** This is the highest
   value implementation from the observed workload. Reuse the current cursor
   and add the local continuation behavior before considering another command
   or server state model.
3. **Latest Report in the unique eligible Task.** An ordered read can shorten
   output without central read markers. Keep the paged history and explicit
   targets for scripts.
4. **Unread Message navigation.** Establish whether the real cost is finding
   the newest Message or retaining the read position across devices. Keep the
   current inbox as the fallback for short-ID ambiguity and recovery.
5. **Defer broader inference.** Keep explicit recipient, target for destructive
   operations, new Team name, Operator authority, recovery IDs and service
   administration. Revisit the Formation file default only if its canonical
   source is unambiguous in actual use.

Verification: read the baseline handlers, short-reference contract and local
workflow inputs. Compared English help for the command tree and public leaves
with the existing clean build identified as `05595980`. Inspected hidden
hook argument parsing in source. No functional commands against a server,
behavioral tests, or performance measurements were run for this record.
