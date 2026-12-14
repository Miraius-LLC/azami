# Stage 1 integration checkpoint

Implementation is not complete. No push or live service/configuration changes
were performed. The three integration inputs are a97ecd0 (help/skills), 668b939
(public documentation), and 7ad0a3d (command surface guard).

## Executed checks

- CLI library: 125 passed after fixing version-flag parsing and explicit release
  of installation locks. Earlier runs exposed obsolete help/skill expectations,
  an undefined generated version argument, a required version field, and one
  transient skill lock failure. The lock regression retains a duplicated file
  descriptor and verifies that releasing ownership unlocks it deterministically;
  no sleep or retry makes that test pass.
- Command-surface guard: zero findings. Eight guard tests passed, including a
  seeded forbidden new-side upgrade command. Completed checklist lines retain
  historical spelling; the centralized policy explicitly names superseded
  command designs and continues checking new/current designs and guidance.
- OpenSpec strict: 47 passed. Archive-order informational notices are not archive
  verification. The workspace check and PostgreSQL tests remain unexecuted.
- Executable smoke tests: the latest complete run before the replay regression
  had 71 passing, one failing and six ignored. The remaining old actor argument
  was corrected. Earlier runs failed on obsolete paths, Operator defaults,
  changed scoped JSON nesting and localized help. Those failures were retained
  during migration rather than bypassed with compatibility parsing.
- The focused post-end replay regression below fails reproducibly. An initial
  exact filter omitted the module prefix and selected zero tests; the corrected
  fully qualified filter executed one test and failed as described below.

## Blocker: recorded creation after the source Team ends

`worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes`
now repeats the original seated Team creation with its identical command ID and
content after both the source and created Team end. The expected original result
is retained. The CLI instead returns `member_selection_no_match`, exit 2, before
reaching recorded command replay.

`resolve_member_selection` always needs a discovered actor after removal of the
caller-supplied actor flag. Active-seat discovery intentionally excludes ended
Teams. Explicit Team selection alone cannot recover the historical acting Member
with the current discovery contract. Do not classify ended seats as current,
guess identity, fall back to Operator authority, namespace command IDs, or weaken
the content-based replay requirement to make this test pass. Historical replay
identity resolution needs a coordinated decision before implementation continues.
The coordinator has been notified with a Progress report; no completion Result
has been sent. The broader smoke tail and final workspace check are pending.

## Resolution: require a current seat for Member replay

Stage 1 rejects the attempted write when the source Team has ended and a
current seat cannot authenticate the original actor. The CLI keeps the
no-match classification and directs the caller to inspect the record, with
explicit Operator syntax for the owning Operator. The message treats Team
closure as conditional because a missing seat does not prove closure. The
focused smoke test passed: the retry was refused, the original history was
preserved, and explicit Operator inspection still worked in both languages.
Historical actor verification is a separate TODO.
