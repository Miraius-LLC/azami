# Command length in agent-facing guidance

This survey uses `develop` at `6e8eb417`. It samples the commands an agent
gets when accepting work, reporting, reading Messages, following a cursor,
and recovering from an error. Those recurring entry points stand in for
frequency. The ranking measures command length. There are no invocation logs
or model-token measurements behind it.

## How the examples were measured

The current column follows the checkout's literal syntax or formatter, with
synthetic values in dynamic fields. For help examples, shell line continuations
are folded to single spaces. The count covers the complete shell invocation,
including spaces, quotes, redirections, and environment prefixes. For the
Member skill's here-document, it includes only the first line. It excludes
surrounding prose, body text, and newlines. All measured examples use ASCII, so
`printf '%s' "$command" | LC_ALL=C wc -c` gives the character count. Values
shown in braces expand before counting. The table ranks by current count.
Repeated forms are included where the same guidance appears in distinct skills
or output surfaces.

| Symbol | Synthetic value or encoding |
| --- | --- |
| `{T}`, `{U}` | `run:command-length-study` and `member-8` |
| `{Q1}`, `{Q2}` | `task:assign-` followed by four repeats of `1234abcd` or `5678abcd`, respectively |
| `{R}`, `{D}` | `report-` or `delivery:assign-` followed by four repeats of `1234abcd` |
| `{C}`, `{M}` | `message-write-` followed by eight repeats of `1a2b3c4d`, with `message:` added for `{M}` |
| `{W}` | Minified JSON in field order `version`, `run`, `member`, `consumed`. Version 1, Team `{T}`, actor `member-1`, and consumed Task `{Q1}` at sequence 410123. `{Q2}` remains unconsumed. |
| `{L}`, `{L2}` | `v1:` followed by 64 lowercase hex characters, then `:410123`. The candidate is `v2:` plus the same 32 digest bytes in 43 unpadded base64url characters and the same suffix. |
| `{P}`, `{P2}` | Lowercase hex of the minified JSON `{"version":1,"endpoint":{"team":"run:command-length-study","member":"member-8"},"high":410180,"before":410123}`. The candidate has the `m1.` prefix and 48 binary bytes in 64 unpadded base64url characters. The bytes hold a 32-byte endpoint digest and two 8-byte positions. |

Task and ordinary CLI Command IDs use a 32-hex generated suffix. Message
writes generate a 64-hex suffix server-side. User-supplied IDs and Team names
vary, so rows are comparable examples with the declared values.
[CLI ID generator](../../apps/cli/src/formation.rs#L3458),
[Task and Delivery ID construction](../../apps/server/src/run_commands.rs#L754),
[Message ID construction](../../packages/storage/src/ledger/messages.rs#L227),
[Message Command ID generator](../../packages/storage/src/ledger/messages.rs#L517).

## Ranked examples

Candidates combine existing shorter syntax with possible changes. Omitted
Team selectors assume one verified seat on the intended Team and the same
operation right. Retry and reconciliation rows retain the original Team
where it pins the operation. Options such as `-c` are proposed aliases. The
Message notification's eight-character address is the agreed direction. All
other proposals are survey estimates.

| Surface | Current invocation | Chars | Candidate invocation | Chars | Source |
| --- | --- | ---: | --- | ---: | --- |
| Wait resume · error | `azami task wait '{Q1}' '{Q2}' --team='{T}' --timeout=300 --progress --after='{W}'` | 312 | `azami task wait 1234abcd 5678abcd --team='{T}' --timeout=300 -p --after='{W}'` | 228 | N1 |
| Message next page | `azami message read --team='{T}' --page-size=10 --page-token='{P}'` | 303 | `azami message read --team='{T}' --page-size=10 --page-token='{P2}'` | 150 | N2 |
| Task create · coordinator skill | `azami --json task create --team '{T}' --member '{U}' --summary 'Review the agreed change; do not edit files.' --acceptance 'Report defects with file references and evidence, or explicitly report none.'` | 227 | `azami --json task create {U} -s 'Review the agreed change; do not edit files.' -a 'Report defects with file references and evidence, or explicitly report none.'` | 165 | S2 |
| Abandon input · help usage example | `azami team abandon-input --operator --team='{T}' --delivery='{D}' --reason='No Receipt after lease expiry' --command-id=abandon-1` | 195 | `azami team abandon-input --operator {T} --delivery='{D}' --reason='No Receipt after lease expiry' -c abandon-1` | 176 | H3 |
| Team create · missing Operator configuration | `AZAMI_SERVER_URL='https://server.example' azami team create --operator 'sample-team' --formation='path with spaces/formation.toml' --seat='lead=lead-member@Lead pane' --command-id='sample-id'` | 191 | `AZAMI_SERVER_URL='https://server.example' azami team create --operator sample-team --formation='path with spaces/formation.toml' --seat='lead=lead-member@Lead pane' -c sample-id` | 177 | E2 |
| Task create · multi-condition help | `azami task create --team team-id --member member-2 --summary "Review the patch" --acceptance "Review every changed file" --acceptance "Report findings" --command-id assign-review-1` | 180 | `azami task create member-2 -s "Review the patch" -a "Review every changed file" -a "Report findings" -c assign-review-1` | 119 | H1 |
| Report Progress retry | `azami task write --team='{T}' --task='{Q1}' --kind=progress --command-id='{R}'` | 175 | `azami task write 1234abcd --team='{T}' -k progress -c '{R}'` | 116 | E1 |
| Report Result retry | `azami task write --team='{T}' --task='{Q1}' --kind=result --command-id='{R}'` | 173 | `azami task write 1234abcd --team='{T}' -k result -c '{R}'` | 114 | E1 |
| Task wait · coordinator skill | `azami --json task wait '{Q1}' '{Q2}' --team '{T}' --progress` | 161 | `azami --json task wait 1234abcd 5678abcd -p` | 43 | S2 |
| Message send outcome lookup | `azami message write --team='{T}' --command-id='{C}' </dev/null` | 158 | `azami message write --team='{T}' -c '{C}' </dev/null` | 148 | E3 |
| Message notification · exact read | `azami message read '{M}' --team='{T}'` | 141 | `azami message read 1a2b3c4d` | 27 | D2 |
| Message exact read · both skills | `azami message read '{M}' --team '{T}'` | 141 | `azami message read 1a2b3c4d` | 27 | S1/S2 |
| Task Report · Member skill | `azami task write --team '{T}' --task '{Q1}' --kind result <<'AZAMI_REPORT'` | 135 | `azami task write 1234abcd -k result <<'AZAMI_REPORT'` | 52 | S1 |
| Task list · retry with cursor | `azami task list --team='{T}' --after='{L}'` | 134 | `azami task list --team='{T}' --after='{L2}'` | 113 | E4 |
| Task body read · retry | `azami task read '{Q1}' --team='{T}' --page-size=5 --page-token='410121'` | 132 | `azami task read 1234abcd --team='{T}' --page-size=5 --page-token='410121'` | 94 | E1 |
| Task Report · Delivery notice | `azami task write --team='{T}' --task='{Q1}' --kind result` | 118 | `azami task write 1234abcd -k result` | 35 | D1 |
| Task wait · retry default timeout | `azami task wait '{Q1}' --team='{T}' --timeout=300` | 110 | `azami task wait 1234abcd --team='{T}'` | 58 | N1 |
| Team close · same command retry | `azami team close --team='{T}' --command-id='close-1234abcd1234abcd1234abcd1234abcd'` | 104 | `azami team close {T} -c close-1234abcd1234abcd1234abcd1234abcd` | 83 | E5 |
| Task close · coordinator skill | `azami task close '{Q1}' --team '{T}'` | 97 | `azami task close 1234abcd --team '{T}'` | 59 | S2 |
| Task read · Member skill | `azami task read '{Q1}' --team '{T}'` | 96 | `azami task read 1234abcd` | 24 | S1 |
| Task write unknown outcome · inspect | `azami task read '{Q1}' --team='{T}'` | 96 | `azami task read 1234abcd --team='{T}'` | 58 | E1 |
| Team create · coordinator skill | `azami team create 'review-team' --formation 'formation.toml' --seat 'lead=member-1@Lead pane'` | 93 | `azami team create review-team --formation formation.toml --seat 'lead=member-1@Lead pane'` | 89 | S2 |
| Message to Member · Member skill | `azami message write member --member '{U}' --team '{T}'` | 80 | `azami message write member {U}` | 35 | S1 |
| Message to Member · coordinator skill | `azami message write member --member '{U}' --team '{T}'` | 80 | `azami message write member {U}` | 35 | S2 |
| Message to Member · help | `cat reply.txt \| azami message write member --team run:source --member member-8` | 78 | `azami message write member member-8 < reply.txt` | 47 | H2 |
| Cross-Team Message · reply example | `cat reply.txt \| azami message write run:original-source --team run:your-team` | 76 | `azami message write run:original-source < reply.txt` | 51 | H2 |
| Team create · help | `azami team create example --formation formation.toml --seat lead=lead@lead` | 74 | `azami team create example --formation formation.toml --seat lead=lead@lead` | 74 | H1 |
| Message lookup · help | `azami message write --team run:source --command-id review-1 </dev/null` | 70 | `azami message write --team run:source -c review-1 </dev/null` | 60 | H2 |
| Team directory · bad cursor | `azami team list --page-size=50 --machine='node:sample-node' --operator` | 70 | `azami team list --machine='node:sample-node' --operator` | 55 | E6 |
| Cross-Team Message · coordinator skill | `azami message write 'run:other-team' --team '{T}'` | 70 | `azami message write 'run:other-team'` | 36 | S2 |
| Message cross-Team · durable address help | `cat message.txt \| azami message write run:target --team run:source` | 66 | `azami message write run:target < message.txt` | 44 | H2 |
| Message to own coordinator · Member skill | `azami message write coordinator --team '{T}'` | 65 | `azami message write coordinator` | 31 | S1 |
| Task cancel · Operator inspect | `azami team show --operator --team='{T}'` | 60 | `azami team show --operator --team='{T}'` | 60 | E5 |
| Message cross-Team · name help | `cat message.txt \| azami message write target --team source` | 58 | `azami message write target < message.txt` | 40 | H2 |
| Task list · Delivery scope | `azami task list --team='{T}' --json` | 56 | `azami task list --json` | 22 | D1 |
| Task cancellation · history notice | `azami task list --team='{T}' --all` | 55 | `azami task list --all` | 21 | D1 |
| Closed Task · error history | `azami task list --team='{T}' --all` | 55 | `azami task list --team='{T}' --all` | 55 | E4 |
| Message new write · conflict diagnostic | `azami message write target --team=source < message.txt` | 54 | `azami message write target < message.txt` | 40 | H2 |
| Message inbox · Member skill | `azami message read --team '{T}'` | 52 | `azami message read` | 18 | S1 |
| Message inbox · coordinator skill | `azami message read --team '{T}'` | 52 | `azami message read` | 18 | S2 |
| Member list · Member skill | `azami member list --team '{T}'` | 51 | `azami member list` | 17 | S1 |
| Team show · coordinator notice | `azami team show --team='{T}'` | 49 | `azami team show` | 15 | D3 |
| Team show · help | `azami team show --team team-id` | 30 | `azami team show` | 15 | H1 |
| Coordinator skill discovery · notice | `azami skills show coordinator` | 29 | `azami skills show coordinator` | 29 | D3 |
| Task write · invalid-input guidance | `azami task write --help` | 23 | `azami task write --help` | 23 | E7 |
| Task list · Member skill | `azami task list --json` | 22 | `azami task list --json` | 22 | S1 |
| Receiver seat diagnosis | `azami member show` | 17 | `azami member show` | 17 | E7 |
| Task list · coordinator skill | `azami task list` | 15 | `azami task list` | 15 | S2 |
| Generic help · next command | `azami --help` | 12 | `azami --help` | 12 | E7 |

### Sources

| Ref | Location |
| --- | --- |
| S1 | [Member skill](../../apps/cli/assets/skills/azami-member/SKILL.md) |
| S2 | [Coordinator skill](../../apps/cli/assets/skills/azami-coordinator/SKILL.md) |
| D1 | [Task Delivery and cancellation renderer](../../apps/worker/src/delivery.rs#L1435) and [localized text](../../locales/en.ftl#L3), [cancellation text](../../locales/en.ftl#L578) |
| D2 | [Message notice renderer](../../apps/worker/src/delivery.rs#L1390) |
| D3 | [First coordinator notice](../../locales/en.ftl#L978) |
| E1 | [Report retry and recovery](../../apps/cli/src/formation.rs#L1365), [Task read retry](../../apps/cli/src/formation.rs#L1753), [prepared Report path](../../apps/azami/src/formation_entry.rs#L594) |
| E2 | [Operator Team create retry](../../apps/cli/src/formation.rs#L3114) |
| E3 | [Message outcome lookup guidance](../../apps/azami/src/team_messages.rs#L225) |
| E4 | [Task list continuation and failures](../../apps/cli/src/formation.rs#L1995), [closed-Task recovery](../../apps/cli/src/failure.rs#L445) |
| E5 | [Team close retry](../../apps/cli/src/formation.rs#L134), [Operator cancel inspection](../../apps/cli/src/formation.rs#L1619) |
| E6 | [Directory cursor recovery](../../apps/cli/src/team_directory.rs#L118) |
| E7 | [CLI failure next commands](../../apps/cli/src/failure.rs#L615) |
| N1 | [Task wait retry formatter](../../apps/cli/src/task_wait.rs#L172) |
| N2 | [Message paging output](../../apps/azami/src/team_messages.rs#L440), [token encoding](../../packages/storage/src/ledger/messages.rs#L1088) |
| H1 | [Task create and Team show examples](../../locales/en.ftl#L205), [Team create example](../../locales/en.ftl#L593) |
| H2 | [Message help and input-error examples](../../locales/en.ftl#L796) |
| H3 | [Abandon-input argument definitions](../../apps/cli/src/formation.rs#L2745) |

## What accounts for the length

| Cause | Smallest candidate | Behavior to preserve |
| --- | --- | --- |
| Full Message and Task IDs | Render the agreed eight lowercase hex characters for Message read when they uniquely identify a visible record. Apply the same display rule to generated Task IDs only after adding typed prefix resolution. Accept the full ID for older output and collision fallback. | Keep full IDs in the Ledger and JSON identity fields. Resolve a prefix within the verified endpoint and object type, then use the immutable full ID. For Message reads, authorize both the received and sent routes that exact reads already support. Return a generic refusal for an unauthorized match. An ambiguous prefix must require more characters or the full ID. Never choose the newest row. |
| Delivery IDs and receipt metadata | Keep the full Delivery ID in the handoff frame. If Delivery IDs become a frequent manual input, show a short reference alongside full recovery details in authorized Team history. | Delivery identity spans offers, retries, Receipts, and unresolved-input recovery. The frame has a separate 64-hex correlation token. Shortening an argv selector does not shorten or replace that token or the durable Delivery identity. |
| Repeated `--team` and the `run:` prefix | Omit `--team` for an ordinary invocation from one verified seat on the intended Team. For durable Team targets, keep the full ID. For ordinary interactive targeting, an existing exact name can be shorter. | Multiple or missing seats need explicit selection. A moved seat must not redirect a stored command. Explicit Operator operations keep `--operator` and required targets. Team names are reusable and can collide with Message address keywords. A saved cross-Team destination and a retry keep the original durable address. Stripping `run:` globally changes the meaning of names and IDs. |
| Member selector repetition | Use the existing positional recipient for `task create`. Consider a positional recipient after `message write member` while retaining its long form. | The recipient is a chosen target, even when the acting Member can be inferred. Two Members with similar IDs or a different Role occupant must not silently replace the intended recipient. Never infer the author from the recipient field. |
| Command IDs and reconciliation | Omit caller-chosen IDs in initial examples whose goal is ordinary first submission. Keep the full original value during retries and use a short option such as `-c` in command displays. | An operation may have failed before its ID was stored. A prefix lookup cannot identify that operation safely. An uncertain Report retry still needs its original Team, Task, kind, input and Command ID. Message write lookup still needs the original source and `</dev/null` for safe copying in a pipeline. A changed payload or a new Command ID can represent new work. |
| Cursor payloads | Use an unpadded base64url digest for Task list and compact versioned fields for Message pages. Preserve cursors in copies of explicit waits. Use typed short Task selectors independently of that cursor. | Task list binds its cursor to the Team, Member and placement. Message paging binds to the endpoint and carries both snapshot bounds. Wait preserves per-Task progress and supports keeping a subset of targets. A numeric shortcut or a single prefix would lose this state. Keep old decoders and revalidate current authority. |
| Long flags and defaults | Retain the long forms in help. Short aliases such as `-s` and `-a` for Task create, `-k` for Report kind, and `-p` for wait progress shorten frequently repeated input without dropping values. Skip emitted defaults such as `--timeout=300` and `--page-size=50` if they are still the same for the destination command. | Preserve actual scope, acceptance criteria, Progress versus Result, nondefault wait budgets, paging options, and filter choices. Keep `--kind` explicit in meaning. Turning an omitted kind into Result would change a write rather than shorten its syntax. |
| Shell wrappers and quoting | Use `< file` instead of `cat file \| …` for a one-file example. Leave quotes around values that need them. | Preserve exact stdin and the command's behavior in a pipeline. Only elide quotes on an established safe character set. Quoting is required for text, paths with spaces, and IDs that can contain shell metacharacters. |

The sample Message notice replaces a full Message ID and repeated Team
scope with one lookup within the verified seat. The surrounding Message
header and handoff frame are separate text. With the sample IDs, the
machine trailer is **133 characters** for a Task Delivery and **180
characters** for a Message Delivery, excluding the preceding blank line.
Every handoff retains that trailer under the current protocol. These
lengths use the exact frame construction and its 64-character token.
[Delivery frame](../../packages/message/src/lib.rs#L62),
[Message Delivery naming](../../packages/storage/src/ledger/message_notices.rs#L128).

The Message notice command saves 114 characters in the sample. Removing the
Team argument saves 34. The address drops 22 prefix characters, 56 hex
characters, and two quotes. The 118-character Task Report command can
already become the 30-character `azami task write --kind result` when the
caller is on the intended Team and has exactly one eligible Task. The
35-character candidate in the table keeps an explicit Task selector.
[Task selection contract](../adr/0009-object-first-cli.md#decision).

Where history or recovery can outlive a seat change, retain a way to copy
the full identifier. Prefix resolution must check for ambiguity across the
authorized records that the full-ID command can address, including older
records. Changing the default view from open to closed Tasks must not
redirect a short reference to a different Task.

The most useful first reductions are the agreed Message notification,
existing positional selectors in examples, and omitting a Team selector
only when the verified seat already determines the right context. The
longest sample rows carry paging or recovery state. An encoding can reduce
their length while preserving that state. Repeated examples that only
suggest `--help` offer little reduction.

## Verification

Compared both bundled skills, Worker notice templates, typed error guidance,
and localized help examples at the survey base. Rendered English Task create,
Message write, and abandon-input help with the installed clean binary at
`1dcd04cf`.
The diff from that binary's commit to the survey base touches only the xtask
test inventory. Command lengths were calculated from the expanded sample
strings. The candidate commands describe possible interfaces. They remain unexecuted.
