# Agent skill retention verification

This supersedes the journal/cleanup design in [the earlier review](agent-skills-recovery.md).
All filesystem tests use disposable HOME trees. CLI tests clear the environment.
No user provider folders or running services are touched.

## Contract and interruption evidence

Old skill directories are renamed, never deleted. Staging and ownership metadata
are published together. Earlier temporary directories remain untouched and are
reported on the next install. Retention paths are outside provider discovery.

| Boundary | Fresh install | Update | Uninstall |
| --- | --- | --- | --- |
| Work directory created | Pass | Pass | Pass |
| New directory created | Pass | Pass | — |
| SKILL.md written | Pass | Pass | — |
| agents/openai.yaml written | Pass | Pass | — |
| Manifest written | Pass | Pass | — |
| Before retaining old directory | — | Pass | Pass |
| Old directory retained | — | Pass | Pass |
| New directory published | Pass | Pass | — |

The 17 injected stops verify that retry installs current content while every
previous retained file and directory remains present with unchanged bytes.
Late edits immediately before and after retention survive. Replacing the provider
parent before retention is rejected without modifying the replacement tree.
These deterministic interruption tests do not simulate power loss or guarantee
race-free behavior against an adversarial process replacing arbitrary paths.

Focused results: 12 unit tests and 3 executable CLI tests passed. The first run
had one test-hook failure: it edited the coordinator a second time while removing
the member skill. Restricting the hook to the intended coordinator operation
fixed the fixture; the repeated focused run passed.

## Size and remaining checks

`storage.rs` decreased from 730 to 562 lines, but misses the original 459-line
target by 103 lines. Retained-path enumeration/output, unique timestamped staging,
and parent identity checks remain alongside existing ownership/hash checks,
provider detection, duplicate/layout rejection and locks. No journal, cleanup,
partial-deletion classifier or production file deletion remains. These safeguards
were not moved into another file merely to meet the line target.

Real Claude Code/Codex discovery, explicit activation, subsequent Task/compaction
behavior and power-loss durability remain unexecuted. PostgreSQL checks require
the CI disposable service. See tasks for outstanding provider acceptance.

Final checks: `mise run check` exited 0; strict OpenSpec validation passed all
38 items; `git diff --check` passed. The workspace run skipped PostgreSQL tests
and ignored documentation examples as configured. No commit or push was run.

## Text and cutover follow-up

Coordinator requests now include brief evidence-based acknowledgement and a
courteous scope/location/acceptance example. Silence alone establishes neither
progress nor a stall. Cross-filesystem rename failures have a typed localized
layout error explaining that files remain preserved and `skills show` is available.
The diagnostic is tested with a synthetic CrossesDevices error; no mounted disk
or real user HOME is used.

The bundled-command inventory extracts inline and fenced calls from both assets
and exercises the actual clap parser. Its explicit missing-command list covers
member current, run status, task create/reports/close and report --task. At the
coordinated cutover, remove that list as commands become available and run:

```sh
mise exec -- cargo test -p azami-cli all_bundled_commands_parse_after_task_cutover -- --ignored
```

That future acceptance test is registered in NON_POSTGRES_IGNORED. It is not
claimed to pass before the cutover. Provider sessions remain unexecuted.

Follow-up focused attempts first exposed an incorrect Language enum name, then
a 553-word coordinator body exceeding the 550-word limit. Both were corrected
without weakening checks.

Final follow-up results: focused skills tests passed 14 with the cutover test
ignored; `mise run check` exited 0 (589 passed, 30 skipped); strict OpenSpec
validation passed 38 items. PostgreSQL and real provider trials were not run.
