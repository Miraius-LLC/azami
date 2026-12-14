## Decision

Read `[[skills.config]]` from the standard personal Codex config. A rule
uses exactly one `path` or `name` selector and a boolean `enabled`. The
last matching rule determines enablement. An absolute path or a
`~/` path selects the individual `SKILL.md` file, including a planned
destination that does not exist yet. A name selects the corresponding
bundled role. Apply these rules to the two standard personal Codex
destinations. Keep the existing refusal for unsupported settings and
layouts, including custom provider roots and duplicate skills.

Reject an install that includes Codex if either target is disabled
before changing any selected provider. Recheck enablement with the
existing locked preflight. Status keeps its existing file state and
reports a separate disable indication. Explicit Claude-only install
and verified uninstall are still available. The diagnostic offers
offline skill guidance and asks users to review their Codex setting
if they want to install. Azami never edits the configuration.

[Official skill configuration guide](https://learn.chatgpt.com/docs/build-skills#enable-or-disable-local-codex-skills) ·
[Codex selector implementation](https://github.com/openai/codex/blob/main/codex-rs/config/src/skills_config.rs) ·
[Codex home path expansion](https://github.com/openai/codex/blob/main/codex-rs/utils/absolute-path/src/lib.rs)

## Empty backups

A current installation exits before allocating a per-skill workspace. A fresh
installation uses its unique staging workspace for the atomic publish, then
removes the workspace if it is empty. Recheck its identity and use a nonrecursive
directory removal so a concurrent addition is preserved. Report a workspace
when it retains a previous installation or interrupted staging. Status ignores
preexisting empty directories without deleting them.
