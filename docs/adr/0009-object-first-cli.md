# 0009 — Object-first CLI

## Context

People and agents need to find an operation by the object they work on.
A mixture of bare verbs, implicit actions, and nested categories makes
that harder as the CLI grows. Herdr's top-level object groups and
object-local actions provide the model; its separate preparation guidance keeps preparation visible without crowding routine work.

## Decision

- Put object names directly below `azami`, with verbs below each object.
  Object names must be nouns, not verbs such as `assign`.
  Use the project's domain vocabulary. Do not add a classification prefix
  such as `formation` between the executable and the object.
- Present human preparation and maintenance through `azami help setup`.
  Keep operational help object-first; setup guidance is not an authority boundary.
- Use five identity/authority options consistently: --team for the Team,
  --member for the target person (including self/coordinator), --task for the
  Task, --machine for a registered machine by immutable ID in Stage 1 (names are Stage 2), and --operator for explicit Operator authority. The actor comes from
  the verified seat, never from a target option; do not expose --as-member or
  --as-team. Omission means own context, and Task omission requires exactly one
  eligible owned Task. Writes require one verified seat; reads can list multiple own seats with scope.
  Destructive actions require explicit targets even when only one candidate exists.
- Each verb has one primary target kind that may also be positional. Named and
  positional forms resolve identically; conflicting values stop before action.
  Inspect a person with member show; omitted target means the caller, and multiple
  own seats are returned as a list. Content
  and display options are separate from identity. Local Worker enrollment/rename uses its documented Worker credential rather
  than a Member seat. Offline guidance and explicit
  global listings retain their documented scope without inventing an actor.
- Use Team for the coordinated execution of a Formation in public and domain
  vocabulary. The CLI object is `team`: `run` does not readily suggest the
  group of agents. Historical storage and wire names remain compatibility
  details, not a second public object. `team list` names the server-wide active
  Team directory, not the caller's memberships; the owning specification
  defines its explicit metadata permission separately from Team detail access.
- Agent operations belong to their objects: `task write` writes Task progress or a Result; `task read` reads reports,
  and `task list` reads a Member's incoming work. Do not retain bare root
  report/inbox operations or exceptions for frequently used operations.

The [CLI conventions](../conventions/cli.md) own interface rules such as
parsing, output, and failures. The
[CLI organization change](../../openspec/changes/organize-cli-by-noun/proposal.md)
owns the command mapping and release-specific upgrade instructions. This ADR
sets the enduring shape, not those release-specific details.

The [Task rename](../../openspec/changes/rename-assignment-to-task/proposal.md)
owns the domain terminology change and its data and protocol implications.

The [Team rename](../../openspec/changes/rename-run-to-team/proposal.md)
owns its cutover, frozen data boundaries and targeted Member read. It also
defines member show (including the coordinator target) and member list access
independently of directory visibility.

- Keep one canonical spelling in help, completion and generated references.
  Explicitly approved convenience aliases are input-only, not additional commands;
  do not infer aliases for destructive operations. `help OBJECT` equals object
  --help. A bare object performs no operation. Removed commands get ordinary
  parser rejection rather than a dedicated migration router.

## Shared operational verbs

| Verb | Meaning across objects |
| --- | --- |
| create | Make a new object |
| list | Enumerate entries in the authorized scope |
| show | Inspect a selected object; own-seat discovery can return scoped entries |
| add | Insert into a containing object |
| delete | Remove from a container, retaining history |
| move | Move the same identity to another location or Role |
| rename | Change a label without changing identity |
| close | Complete normally |
| cancel | Abandon without asserting normal completion |
| write | Record content on the selected object (Task progress/Result; later Message content) |
| read | Read recorded content |
| wait | Wait for explicit evidence |
| update | Align an installed integration with the invoking Azami version |

Objects implement only meaningful verbs. Do not invent start/status/end synonyms
for create/show/close in agent workflows. Coordinator is a Member selector value,
not a verb. Batch membership changes preserve one atomic plan and command replay;
Stage 1 batches contain one verb only; mixed plans and Transfer are deferred.
Administrative setup and recovery retain their specialized operations under help
setup; they are not competing agent workflow vocabulary. Stage 1 skills update,
hooks update and worker update share the update meaning. Worker restart retains
the saved executable for recovery; update selects the invoking executable while
preserving saved settings. There is no server update.

## Alternatives

- **Prefix operations with `azami formation`.** This follows an internal
  classification but lengthens common commands before naming their target.
  Keep domain boundaries in the code without adding that command level.
- **Invent another name or a permanent alias for the category.** A second public category
  synonym requires users to learn a second vocabulary and choose
  between equivalent entry points. Use domain objects directly.
- **Move the foundation down one level.** Putting server, Worker, and
  configuration under a foundation or administration command separates
  concerns but adds navigation depth. A help section supplies the same
  separation while keeping objects at the top level.
- **Keep separate current/self verbs.** Rejected: member show handles both
  self and named targets with the same default rules.
- **Rename only the CLI to team.** This leaves Run and Team competing in
  domain explanations; use one vocabulary behind explicit compatibility adapters.
- **Use `whoami`.** It suggests an account or login identity and does not
  identify which object's context is being read. Object-local `member show`
  makes the Member scope explicit.
- **Keep bare report and inbox for brevity.** Rejected: naming the object
  consistently makes navigation predictable. Task list shows assigned work and cancellation notices; Task read reads reports. Member inspection uses show, preserving the same object-and-verb shape.

Message is a separate object for questions, replies and peer communication.
Its write/read verbs ship in a later stage; coordinator lookup never sends.
The owning design table defines stage boundaries and mandatory-input exceptions.

## Consequences

New command groups can follow one discoverable pattern. Help must distinguish
routine work from preparation. Changes to published syntax require clear
upgrade instructions in the owning OpenSpec change. CLI structure does not rename
`domain/formation`, change package boundaries, or grant new authority.
Existing executable spellings remain documented until their OpenSpec
migration is implemented; accepting this decision does not itself add
commands to the binary.
