## Decision

Read `[[skills.config]]` from `$CODEX_HOME/config.toml`, defaulting to
`~/.codex/config.toml`. Inspect the active Codex home's legacy skill root
for duplicates. Continue installing into `$HOME/.agents/skills`.
A rule uses exactly one `path` or `name` selector and a boolean `enabled`. The
last matching rule determines enablement. Paths select an individual
`SKILL.md` file, including a planned destination. Resolve relative paths
against the config directory and `~/` against the user's home. A name selects the corresponding
bundled role. Apply these rules to the two standard personal Codex
destinations. Ignore sibling keys in `[skills]`. Warn and ignore an
invalid skills section or rule array. Within a valid array, warn and
skip entries without exactly one usable selector. Keep refusing
unreadable config files, invalid TOML and unsafe layouts. The read-only
Codex config may be a symlink to a regular file. Relative selectors and
diagnostics still use the active Codex home and config path.

Reject an explicit Codex install if either target is disabled.
Recheck enablement with the
existing locked preflight. Status keeps its existing file state and
reports a separate disable indication. Explicit Claude-only install
and verified uninstall are still available. The diagnostic offers
offline skill guidance and identifies the active config file for users
who want to install. Azami never edits the configuration.

[Official skill configuration guide](https://learn.chatgpt.com/docs/build-skills#enable-or-disable-local-codex-skills) ·
[Codex selector implementation](https://github.com/openai/codex/blob/main/codex-rs/config/src/skills_config.rs) ·
[Codex home selection](https://github.com/openai/codex/blob/main/codex-rs/utils/home-dir/src/lib.rs) ·
[Codex config path resolution](https://github.com/openai/codex/blob/main/codex-rs/config/src/loader/mod.rs) ·
[Codex config symlink coverage](https://github.com/openai/codex/blob/main/codex-rs/core/src/config/edit_tests.rs#L464) ·
[Codex skill discovery roots](https://github.com/openai/codex/blob/main/codex-rs/ext/skills/src/host_roots.rs)

### Automatic install behavior

With an omitted `--agent`, warn for each disabled Codex role and omit it
from the install plan. The warning identifies the active config file and
the line of the winning `enabled = false` value. Apply the ordinary
ownership checks to the remaining targets, including Claude, and exit
successfully if they succeed or if nothing remains. Leave disabled roles
and configuration untouched. Recheck the rules after acquiring the
selected locks. A newly disabled target is skipped, and a target left
out of the original plan stays out until the next invocation.
A disabled role's legacy Codex copy is excluded from duplicate checks
for automatic installation. Legacy copies of eligible roles still block it.

## Empty backups

A current installation exits before allocating a per-skill workspace. A fresh
installation uses its unique staging workspace for the atomic publish, then
removes the workspace if it is empty. Recheck its identity and use a nonrecursive
directory removal so a concurrent addition is preserved. Report a workspace
when it retains a previous installation or interrupted staging. Status ignores
preexisting empty directories without deleting them.
