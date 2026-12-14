# Superseded recovery design verification

The journal/cleanup implementation below was tested before the retention-only
contract replaced it. These historical results do not validate the new code.

# Agent skill installation recovery review

## Scope

Review corrections in the agent-skills-impl candidate. All filesystem tests use
temporary HOME trees; executable tests clear the environment and use an empty
PATH. No real provider directory or running service is used by these tests.

One operation directory holds intent, replacement payload and retired content.
Install and uninstall use the same state transitions. Intent precedes writes to
installed content; cleanup has an explicit marker and checks remaining files
against the recorded hashes. Status is read-only. Default uninstall chooses only
providers with ownership/operation records, regardless of executable detection.

## Interrupted-operation matrix

Each cell marked pass injects a stop at that named boundary, drops the operation
lock, and runs install again. Install reconciles a pending removal and then
installs the requested current bundle. A dash means that boundary does not occur.
These are process-interruption tests, not power-loss or filesystem-corruption tests.

| Stop after/before boundary | New install | Update | Uninstall |
| --- | --- | --- | --- |
| Operation directory created | Pass | Pass | Pass |
| Intent written | Pass | Pass | Pass |
| Payload directory created | Pass | Pass | — |
| SKILL.md written | Pass | Pass | — |
| agents/openai.yaml written | Pass | Pass | — |
| Ownership manifest written | Pass | Pass | — |
| Before moving installed directory | — | Pass | Pass |
| After retirement rename | — | Pass | Pass |
| Replacement published | Pass | Pass | — |
| Cleanup intent recorded | Pass | Pass | Pass |
| Retired SKILL.md deleted | — | Pass | Pass |
| Retired agents/openai.yaml deleted | — | Pass | Pass |
| Retired ownership manifest deleted | — | Pass | Pass |
| Empty agents directory removed | — | Pass | Pass |
| Empty retired directory removed | — | Pass | Pass |
| Cleanup marker removed | Pass | Pass | Pass |
| Intent removed | Pass | Pass | Pass |

There are 39 injected interruption cases. A partial/truncated intent or edited
partial payload is not inferred to be owned: install preserves it and gives
recovery guidance. Legacy stage/backup remnants from the unshipped implementation
are also preserved with explicit guidance, not adopted or recursively deleted.

## Concurrent-change and selection evidence

- Edit after verification but before retirement: the moved content fails its
  recheck; the edit is restored to the original destination if still free.
- Edit immediately after retirement: same preserving behavior.
- Edit after the retirement check: cleanup detects the changed hash and leaves
  the edited content at the reported retirement path.
- Replace a parent with a symlink or a different ordinary directory before
  retirement: stop before redirecting the mutation; the original tree remains
  in its moved location and the replacement target is unchanged.
- Default uninstall with an owned Codex installation and a foreign Claude
  installation selects Codex only, including when no executable is detected.
- Pending install can be recovered after provider detection disappears.
- Executable tests exercise both linked standard parents, in English JSON and
  Japanese terminal diagnostics, and verify the target contents remain unchanged.

Manual recovery preserves data first. If a diagnostic indicates a changed source
or retired file, retain that file and the entire enclosing operation directory.
Save and move the incomplete operation directory aside before retrying; also save
and move a modified installed skill if it still conflicts. Do not discard either
copy or edit the ownership hashes to make verification pass. A changed parent
layout must first be restored by its owner; the installer does not repair links.

## Validation

Focused storage/content tests passed, including the interruption matrix.
Three disposable-HOME executable tests passed. Focused Clippy passed after
correcting one collapsible condition and factoring the test callback type.
The first test run retained two obsolete stage/backup auto-recovery expectations;
those failed and were replaced with operation recovery and legacy-preservation
coverage. The legacy formats have never shipped in this candidate.

`mise run check` exited 0: 592 nextest tests passed, 29 skipped, and doc tests
passed. OpenSpec strict passed all 38 items; `git diff --check` exited 0. Real
Claude/Codex discovery, activation, subsequent-Task and compaction acceptance
trials remain unexecuted; these filesystem tests do not replace them. Other OS
and power-loss tests were not run. No new ignored tests were introduced.

## Size

Compared with the inherited uncommitted implementation, skills.rs changed from
256 to 257 lines and storage.rs from 459 to 730 lines: production code +272.
The storage/content test file changed from 237 to 485 lines: +248.
The two separate mutation paths were consolidated, but durable intent validation,
partial cleanup recovery and parent identity checks increased total code size.
Locale strings moved to the shared Fluent catalogs; there is no skills-specific
Japanese/English rendering branch.
