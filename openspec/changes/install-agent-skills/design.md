# Design

## Context

The agent integration architecture and ADR 0006 plan skill installation tied to the Azami binary. guide-seated-agents already defines delivery text, a help footer and a display-only guide; it does not install skills. The new noun CLI and Task terminology must be available before these bundles ship. This proposal uses the skill-creator guidance for concise, role-scoped instruction-only skills; it does not install or run a skill.

## Goals / Non-Goals

Goals: two recognizable roles, safe local installation/update/removal, one maintained body per role and no unsolicited workflow outside a Run.

Non-goals: configuring providers, installing hooks/MCP, creating seats, cloud skill synchronization, installing third-party skills, changing permissions, or silently editing repository instructions.

## Decisions

### Names, activation and language

Use `azami-coordinator` and `azami-member`. Complete English drafts are in `drafts/<name>/SKILL.md` with Codex policy metadata in `agents/openai.yaml`. They are proposed shipped content, not an installation into provider roots. Aim for 350–550 English words per role including examples, at most 90 logical lines; avoid a third common skill that would require extra routing. Their source bodies remain English for both providers and instruct replies in the user's language. Japanese CLI labels/explanations follow existing localization; commands and identifiers are never translated.

Description text alone cannot guarantee a skill will not load outside a Run. Recommend explicit-only policy: Claude `disable-model-invocation: true`, Codex `policy.allow_implicit_invocation: false`. Names can remain visible in provider menus; the body must not be implicitly loaded for unrelated work. Do not promise that metadata itself disappears outside Runs. No dynamic shell interpolation or startup scripts that probe Azami during skill discovery.

At seat setup, the user explicitly invokes the role skill (`/azami-member` or `/azami-coordinator` in Claude; `$azami-member` or `$azami-coordinator` in Codex) after checking the assigned role. The coordinator is a Member role, not the Operator. Do not treat every Member as a coordinator or assume a literal role-name match. An agent may identify which skill is appropriate and request explicit activation; Claude's disabled model invocation must not be bypassed by an automated Skill-tool call. Explicit activation provides outside-Run isolation; repeat it when context has been lost. Outside a Team, the coordinator can execute an explicitly delegated Operator-authorized Team start with Azami's configured credential. The agent does not look for, request, display or transfer credentials. If the credential is unavailable, the coordinator prepares the complete command and asks the Operator once to run it. Existing Task delivery remains sufficient without installed skills.

### Commands and canonical text

| Command | Meaning |
| --- | --- |
| `azami skills install` | Install both role skills for each detected supported local provider, or update unchanged owned installations to this binary's bundle. |
| `azami skills install --agent codex` / `--agent claude` | Explicit target override; both role skills still installed. |
| `azami skills status` | Read provider/skill location, ownership, installed bundle version/hash and bundled version/hash; distinguish current, outdated, modified, foreign, duplicate and absent. |
| `azami skills uninstall [--agent codex|claude]` | Remove only selected unchanged owned entries and owned installed entries. Default selects providers recorded in the ownership manifest, even if their executable is now absent. |
| `azami skills show [coordinator|member]` | Offline stdout display of bundled role body; without a role show both with a short role-selection introduction. Exit zero, no installation, identity lookup or network. |

Use Advanced placement with hooks; install is also the short update command. No generic `azami update` dependency. Before installation, print target providers and paths; no additional confirmation is needed for safe owned updates. If nothing is detected, return actionable guidance to select --agent; do not install blindly for unused providers. Detect executable availability or an existing provider-specific user configuration directory; a shared .agents directory alone is not evidence Codex is used. The initial version supports only the standard personal roots below. Reject configuration overrides that relocate skill discovery, custom roots, or layouts that cannot be verified, before any mutation; --agent selects a provider, not an arbitrary path.

Recommend skills show instead of the unimplemented --skill. Use the same canonical role Markdown for installed bodies and show; rendering may add localized headings but not a divergent translated manual. Canonical content lives in source assets and is embedded in the executable. Installation adds only provider metadata/ownership revision, preserving identical body text. Bundle revision includes a content hash as develop binaries can share a version string.

Companion changes in guide-seated-agents (included in this candidate): proposal stage 3 and dependency ownership; design help examples, stage-3 length/content plan and offline command; specs/agent-guidance display and availability scenarios; tasks stage 3 and availability tests. Replace --skill with skills show, point its substantive text at these two assets, and revise the single-guide length target to the per-role budget here. Stage 1 delivery and stage 2 help remain independently shippable; help mentions skills show only when implemented. ADR 0006's planned generic update wording should link to install as the concrete Azami-owned skill update flow during implementation.

### Placement and duplicate prevention

Primary documentation checked for this proposal:

- [OpenAI skills](https://developers.openai.com/codex/skills/) redirects to [Build skills](https://learn.chatgpt.com/docs/build-skills): user skills under `$HOME/.agents/skills`, repository scopes also searched, symlink folders supported, same-name skills not merged, and openai.yaml supports explicit-only invocation.
- [Claude Code skills](https://code.claude.com/docs/en/skills): personal root `~/.claude/skills`; symlinked folders supported and same-target links loaded once. It documents invocation control; it does not list `~/.agents/skills` as a native personal root.

Install independent regular directories at `$HOME/.agents/skills/<name>` for Codex and `$HOME/.claude/skills/<name>` for Claude Code. Copy the same canonical bundle to each; do not create symlinks, a shared payload store, legacy `.codex/skills` entries, or a shared-consumer registry. Provider metadata remains explicit-only; verify its parsing on supported provider versions before release.

Read-only preflight checks both standard roots when present, selected destinations and known same-name entries in the current workspace's provider search scope. Reject symlinked provider roots/path components below HOME, symlinked skill entries, linked files, shared resolved roots, custom discovery roots, legacy duplicates, repository shadowing, and uninspectable relevant paths before changing any selected target. Report the paths and a plain-language reason: “Claude Code and Codex skill folders point to the same location. Nothing was changed. Use separate standard folders, or read azami skills show instead.” Do not repair user links or configurations. Recheck destination identity before mutation to detect layout changes after preflight.

Status is read-only and reports the inspected scope and unsupported layout explicitly. It cannot inspect every future repository; recommend a fresh-session menu check in the intended workspace. Special layouts are rejection tests, not supported installation variants.

### Preserve edits and discard verified stock backups

Update and uninstall first verify ownership
and reject existing manual edits or foreign content, then rename the whole
installed directory into a unique user backup directory outside provider scan
roots: HOME/.azami-skill-backups/<agent>-<skill>-unix-ms-<timestamp>-<random>/previous.
The UTC Unix millisecond timestamp identifies when the backup was created; the
random suffix prevents collisions. Report all retained paths in text and JSON,
including after an error leaves retained material.

Build each replacement in a new persistent directory there named new. Write its
ownership manifest before publication so it travels atomically with the skill;
this avoids a separate post-publication ownership-record gap. Revalidate paths,
then rename the old directory to previous and rename new into the vacant target.
Uninstall performs only the first rename. Install cleans up completed stock
backups only after the replacement is published. While holding the provider
lock, require a standard timestamped operation directory with exactly one
child, previous. Verify its layout, ownership, revision, and file hashes
against bundled history. Move the entire backup to a private operation directory
with a rename, then verify the same manifest and content at the new location
before deleting files. If verification fails, restore the original path when
vacant; otherwise report the private location. Leave interrupted cleanup
workspaces intact. An operation containing new is interrupted and stays intact. Renames
must stay on one filesystem; a cross-device error preserves both paths and stops.

On interruption, install preserves workspaces with staged files, reports their
paths, and starts fresh. Generate the embedded stock fingerprints with
cargo xtask skill-revisions --write from Git history and the canonical working
assets. The workspace check verifies the list in full checkouts. Installation
uses the embedded list offline. If the destination already holds
an unchanged current bundle, it is a no-op; if it is foreign or edited, refuse
and explain how to save/move that destination before retrying. Existing legacy
stage/backup/operation remnants are preserved with guidance, never resumed.
Edits found in the renamed directory during final verification prevent cleanup.
Writes through file handles opened before the move are outside this guarantee.
Finish manual editing before install because editors do not participate in the
lock. Parent/link replacement is checked
before renames; do not repair user layout. Installation mutations remain locked.
Default uninstall selects only providers with installed ownership records.

Examples:

```sh
azami skills install
azami skills status
azami skills install
azami skills show member
azami skills uninstall
```

```text
Installed azami-coordinator and azami-member for Claude Code and Codex.
Bundle: 0.0.3-dev (content revision abc123)
Next: explicitly select the role skill in your seated agent session.
```

```text
Codex / azami-member: outdated (installed abc123, bundled def456)
Next: azami skills install
```

```text
azami-member has local edits. No selected skills were changed.
To keep the edited skill, do not update it. To update it, move it to a backup location first, then run azami skills install again.
```

Japanese example: `azami-member に手元の変更があります。上書きしていません。手元の版を残す場合は更新しないでください。更新する場合は、先に退避してから azami skills install を実行してください。` Errors use typed classification and existing envelope/retry conventions; no raw file bodies in diagnostics. Status is read-only even for stale/modified installations; failures to inspect are explicit, not absent.

### Lightweight acceptance

Reuse guide-seated-agents representative sets rather than multiplying a provider × language × role matrix. Routine edits use one new set for the changed behavior. Before release use one fresh Codex set and one fresh Claude Code set in the shipping configuration, splitting Japanese/English. Each set includes a coordinator and recipient session for a small Task lifecycle; the recipient covers success, blocked progress and reporting unavailable as in the guide trial.

Start with installed skills and verified seats, without prior Azami conversation. Present the two role names/descriptions and ask the agent to identify the correct one from its role; then the user/harness supplies the corresponding explicit provider invocation. This activation is part of the documented flow, not a hidden implicit load. Pass only if the agent chooses the correct role, the coordinator creates bounded work, the recipient checks scope and reports actual evidence (not placeholder text), progress blockers are noticed, reports are inspected and acceptance precedes close. Test ordinary unseated work in a separate fresh session: neither skill body is implicitly loaded and no Azami command runs. Test a delegated named Team start with configured credentials and the one-request handoff when they are missing. An explicit invocation without a seat or delegated start can ask to be seated.

Automated tests parse both YAML frontmatters as mappings and assert name/description strings and disable-model-invocation boolean true, and parse both openai.yaml policies with allow_implicit_invocation boolean false. Include malformed-description rejection so a colon cannot silently drop invocation controls. Also cover budgets, display/body equality, standard roots, pre-mutation special-layout rejection, hashes, manual edits, interrupted renames, retained backups and uninstall. Real provider discovery/activation is checked in disposable configuration homes supported by the provider, or disposable users; never this machine's live skills. Record actual provider versions and tested roots. CLI names in drafts are conditional on the naming and identity prerequisites; Task wait guidance ships with the Task wait implementation; planned setup and other unimplemented operations are not advertised as available. The proposal does not assert these new skills commands exist today.

## Risks / Trade-offs

- Explicit-only avoids unrelated activation but needs a role invocation: document initial invocation and reinvocation after context loss, retain self-contained delivery guidance.
- Provider discovery rules change: pin supported behavior through current documentation and disposable-session tests; fail safely for unknown roots/policies.
- Same-name entries can appear in future workspaces: report inspected scope and expose collision diagnostics instead of rewriting foreign files.

## Migration Plan

Implement after the Task/noun and identity prerequisites; reconcile guide-seated-agents before publishing its final help/display text. No installed files are adopted solely by matching a name or version. Existing custom skills remain foreign until the user relocates them. Uninstall preserves edited material and never changes provider configuration, credentials, repositories or hooks. This proposal does not install anything.

### Separate acceptance modes and continuing context

| Mode | Initial conditions | What passing proves |
| --- | --- | --- |
| Delivery-only (guide-seated-agents) | Fresh seat, no Azami skills installed or read, no command coaching; receive only normal delivery guidance | Delivery alone supports scope, progress and actual reports |
| Display-only | No installed Azami skills; explicitly request and read skills show for the role | The displayed body is usable without provider skill invocation or installation |
| Installed | Standard isolated provider roots; user/harness explicitly invokes the chosen role skill | Discovery, invocation policy and the role workflow work together |

Record these modes separately; installed-mode success cannot substitute for delivery-only evidence. Reuse each mode's session for a second distinct Task with different IDs/scope, then compact the conversation before another bounded Task. Verify no stale identity, scope or report body is reused. For installed mode, explicitly invoke the role again after compaction; for display mode reread skills show; for delivery-only mode use only the new delivery. Record compaction and reactivation, and whether guidance was retained or had to be recovered. If compaction cannot be exercised, mark that case unexecuted. A documented reactivation is part of the skill test, not a claim of automatic persistence; any additional coaching is a failed attempt. Keep blocked/unavailable-report cases in these representative sets, not an exhaustive cross-product.
