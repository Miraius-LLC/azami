# Herdr picker and seated pane labels

**Date:** 2026-12-14.

**Follow-up:** Revisit the picker and labels after using Stage 1.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

## Observed behavior and source evidence

- **Host support.** Local `herdr --version` returned **0.9.5**. Root `--help` omits plugins, but `herdr plugin --help` lists install/link, actions, logs and panes. `herdr --skill` documents pane and agent commands, including remote selection, which requires an already configured machine and compatible running host. The host runs manifest commands for actions, startup and events, and provides invocation context and the local socket. A manifest pane can open a terminal popup for the picker's own UI. The popup has no seat or pane ID and only one can be open per Herdr session. The local pane-open help omits popup, but the tagged parser accepts it and the host also takes placement from the manifest. Local plugin files provide examples: Reviewr declares split/actions/events, Clauth declares a popup/action, and Auto Title declares startup commands and contains manual-name tracking. File presence does not establish activation. See [plugin docs](https://herdr.dev/tui/docs/plugins/), [v0.9.5 placement parser](https://github.com/herdrdev/herdr/blob/v0.9.5/src/cli/plugin.rs#L869) and [host dispatch](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/plugins/mod.rs#L491).
- **Azami integration.** The picker proposal covers Run start and seating edits with a draft and confirmation (`openspec/changes/add-herdr-formation-picker/design.md:69,105`). The server already implements the authorized picker read (`apps/server/src/run_commands.rs:312`), and the proposal records fixture coverage. The manifest launch and live popup wiring remain open (`openspec/changes/add-herdr-formation-picker/tasks.md:10`). The bundled Rust plugin registers an Azami startup hook (`plugins/herdr/src/lib.rs:16`). It is separate from a plugin launched by Herdr. Readable Team names and Task titles are Stage 2 design inputs in the sibling rename proposal (`openspec/changes/rename-run-to-team/design.md:99,102` in the rename-team worktree).
- **Seat identity.** Herdr's rename handler looks up the existing pane and only sets or clears its terminal's manual label. Azami's provider reads pane ID, label and agent session independently (`plugins/herdr/src/observation.rs:346`, `apps/worker/src/host.rs:254`). The server preserves the binding revision for the same pane/session in a current projection (`apps/server/src/observations.rs:296`). The Worker-verified seat tuple is Node, pane ID and session ID, and Member authorization compares that tuple against the current seat (`domain/formation/src/run/seating.rs:23`, `packages/application/src/authorization.rs:78`). A label-only change therefore leaves the seat bound while those IDs survive. See [v0.9.5 rename handler](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/panes.rs#L1486).
- **Labels and manual names.** Local help confirms `herdr pane rename PANE_ID LABEL` and `--clear`. The tagged API takes a string and trims whitespace, clearing an empty label. There is no explicit length cap, character allowlist or expected-current-label field in this path. The border truncates to pane width minus four display columns. The stricter agent-name syntax in `--skill` applies to `agent rename`. Shell arguments containing `|` need quoting. The API exposes the stored label separately from the effective title, which can take precedence on the border. Display-only metadata can leave the stored name intact while still hiding it visually. See [rename schema](https://github.com/herdrdev/herdr/blob/v0.9.5/src/api/schema/panes.rs#L319), [pane response](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/creation.rs#L353), [border precedence](https://github.com/herdrdev/herdr/blob/v0.9.5/src/terminal/state.rs#L2391) and [clipping](https://github.com/herdrdev/herdr/blob/v0.9.5/src/ui/panes.rs#L25).

## Implications and open questions

- **Who can rename.** The Worker already sees the local socket and verifies the Node/pane/session, so a Worker-side update could follow committed seats even when placement came from the CLI or another machine. It would need authorized access to the desired labels and updates. A Herdr plugin can open the picker and rename local panes. A picker action alone only sees seating done through that action. A startup process could reconcile other changes, but it would need authenticated Azami state, reconnect handling and coverage on each target host.
- **Manual ownership and size.** Skipping existing labels on first sight and stopping when a label differs from the last confirmed automatic value would protect common manual edits. Auto Title provides a local precedent. A read followed by rename still races with manual edits or a pane occupant change, since rename offers no conditional write. Two automatic namers could also conflict. An apparent timeout leaves the result uncertain, so the observed label matters before trying again. A short single-line display with control characters removed and the Task suffix clipped by display width would avoid ambiguity and leave the Team/Member prefix visible. Multiple open Tasks have no obvious single title to display.
- **When it matters and current alternatives.** Pane selection costs recur on starts and reseating. Label maintenance recurs on seat changes, and more often if it follows Task changes. Busy popups, stale observations, narrow panes and existing custom names add friction when they occur. Their actual frequency is unmeasured. A documented workflow can already pair `azami pane list`, the historical Run creation, seating and status commands and a manual Herdr rename of a verified pane. That keeps working without plugin installation and leaves pane selection, name maintenance and Task-title refresh to the operator. A plugin could remove those repeated steps once wired, but host capabilities and data availability would still vary by version.

Local checks used version/help/skill/bundled schema and file inspection. No live popup, rename, character-limit experiment or end-to-end test was run.

## Auto Title and Azami pane labels

Checked Herdr 0.9.5 and the installed Auto Title manifest (0.26.1).
The installed executable's build metadata and its source checkout both
identify `32bd1b8c571b97e73287eb3c341823cfc6a826df`. This was a read-only
inspection of the installed files, CLI help and public sources. The
observations below refer to the code and its defaults. The active
configuration, runtime timing and live rename behavior were untested.

### What Auto Title changes

- Auto Title reads a snapshot immediately at startup and polls every
  500 ms by default. It derives contextual names from available agent
  session names and information such as the terminal, foreground
  process, working directory and Git branch. It writes tab names and,
  by default, each eligible pane's stored label through `pane.rename`.
  Workspace topic metadata is a separate output. It skips writes when
  the chosen name is empty or already present. [Poll and naming](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/internal/app/app.go#L191), [write check](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/internal/labels/labels.go#L187), [configuration](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/README.md#configuration).
- A first pass in normal mode can overwrite a pre-existing label that
  the plugin has never protected. After the first complete pass, a
  changed or newly seen nonempty label is normally claimed when it
  differs from the plugin's own names. The plugin compares labels
  regardless of whether a person, a CLI or an API client set them.
  A matching desired, previously written or pending name can be
  treated as the plugin's own. Claims persist by ID and label through
  restarts if the state file is writable. Clearing the label releases
  the claim. A changed label while the plugin is stopped can lose
  its old claim on restart. Session-only mode preserves pre-existing
  external labels on the first pass, while still managing eligible
  session names. [Claim rules](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/internal/labels/claims.go#L257), [restart behavior](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/docs/architecture/manual-rename-protection.md#locks-outlive-the-process-guarded-by-the-label), [session-only mode](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/README.md#session-only-mode).

### Available controls

The installed `herdr pane rename --help` offers a pane ID, a label and
`--clear`. Both CLI and API writes set the same manual-label field.
The API has no owner, lock or expected-label argument. The snapshot and
write are separate, so an in-flight Auto Title rename can still overwrite
a rename made after the snapshot. `herdr pane report-metadata --help`
offers source-scoped display metadata with a title, clear and TTL. The
effective title can appear ahead of the stored label on the border.
Azami observes the stored label for picker rows
(`plugins/herdr/src/observation.rs:326,362`). An overlay can preserve
that label, but cannot provide a stable picker label or prevent renames.
[Rename handler](https://github.com/herdrdev/herdr/blob/v0.9.5/src/app/api/panes.rs#L1436),
[border display](https://github.com/herdrdev/herdr/blob/v0.9.5/src/terminal/state.rs#L2289),
[Socket API](https://herdr.dev/tui/docs/socket-api/).

Auto Title supports `HERDR_AUTO_TITLE_PANES=false` to stop pane renames
while retaining tab names and workspace topics. Its foreign-process
setting matches a foreground process name, so it cannot distinguish a
seated Azami Member from an unseated pane running the same agent.
Local plugin help also exposes `disable` and `uninstall`. Installed
and enabled state applies across Herdr sessions for the user. Auto Title
starts as a long-running command from a startup hook. Disable or
uninstall changes registration, so verify that the running instance
has stopped before relying on removal. [Pane switch](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/internal/app/app.go#L136),
[process matching](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/internal/labels/owners.go#L20),
[startup manifest](https://github.com/kryptamine/herdr-auto-title/blob/32bd1b8c571b97e73287eb3c341823cfc6a826df/herdr-plugin.toml#L21),
[Herdr plugin lifecycle](https://herdr.dev/tui/docs/plugins/).

### Recommendation

Use Azami as the only automated writer of stored pane labels on hosts
that opt into Azami naming. Keep Auto Title for tabs and workspace topics
with its pane switch off. This gives up contextual names for unseated
panes on those hosts and keeps the rest of Auto Title. Use verified seat
identity when choosing a pane and leave existing user labels alone.
For a display-only experiment, try an Azami picker or a metadata overlay
before changing the stored label. Leaving both pane writers on and
relying on Auto Title's claims accepts startup and read/write races.
If tab naming also needs exclusive ownership or the split is unwanted,
disable Auto Title and confirm it has stopped before removing it. That
gives up its tab, pane and workspace context. No new Azami command is
needed for this choice.

## Central popup, internal tabs and shortcuts

### Observed in Herdr and clauth

- The installed clauth manifest (0.18.2) declares a `tui` entrypoint
  with `placement = "popup"` and the `clauth` executable. Its
  `clauth.open` action calls `open-pane.sh tui`. The helper calls
  `herdr plugin pane open --plugin clauth --entrypoint tui` through
  the host-provided binary path. Its popup branches inherit placement
  from the manifest and can pass sizing options. Herdr owns the
  centered frame, terminal input and close lifecycle. Only one popup
  can be active in a session. It has no pane ID of its own, and the
  underlying tiled pane remains available in
  `HERDR_PLUGIN_CONTEXT_JSON`. [Clauth manifest](https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/herdr-plugin/herdr-plugin.toml#L8-L22),
  [launch helper](https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/herdr-plugin/open-pane.sh#L25-L55),
  [Herdr popup contract](https://herdr.dev/tui/docs/plugins/#panes).
- Clauth draws its own TUI inside that terminal with Ratatui. The
  event loop reads Crossterm key events, the application holds the
  selected view, and its own renderer draws the tab bar and content.
  The app handles Tab and Shift+Tab in its view-switching keymap.
  [Event loop](https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/src/tui/mod.rs#L34-L82),
  [view state](https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/src/tui/app.rs#L2541-L2575),
  [key handling](https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/src/tui/app.rs#L8787-L8805),
  [tab renderer](https://github.com/uwuclxdy/clauth/blob/ef6bbfd24174c64126fe380ad5a5b51e0253b9a1/src/tui/render/tabs.rs#L44).
- In the inspected Herdr configuration, `prefix+a` invokes
  `clauth.open` and `prefix+f` opens the picker of an earlier coordination
  tool. Herdr binds an action via
  `[[keys.command]]` with a key, `type = "plugin_action"` and the
  qualified action ID in `command`. The installed help also lists
  `herdr plugin action invoke <ACTION_ID>`, which works as a launch
  path without assigning a key once the action is installed.
  [Herdr keybindings](https://herdr.dev/tui/docs/plugins/#keybindings).

### Implications for Azami

- One popup process could render three internal tabs. **Picker** starts
  a Formation and seats Members using the existing draft and confirmation
  flow. **Teams** shows active Teams, their Members and current state
  from Azami's authorized view. **Settings** shows plugin preferences.
  A visible tab bar and Tab/Shift+Tab navigation would follow the clauth
  example. While editing a field or confirming a change, the TUI needs
  to make clear where those keys go and keep the seating draft when
  switching views. This follows the popup boundary in the
  [picker design](../../openspec/changes/archive/2026-12-21-add-herdr-formation-picker/design.md).
- Keep the existing `prefix+f` and `prefix+a` assignments. Expose
  one qualified Azami open action so users can invoke it without a
  binding or bind an unused chord in their Herdr configuration.
  Reuse `prefix+f` only if the operator deliberately transfers it
  from the earlier tool. If another popup or Herdr modal is active, explain
  that it needs to be closed first so the open can be retried.

This follow-up inspected manifests, source, key assignments and CLI
help. Live popup focus, sizing, tab navigation and key collisions were
untested.
