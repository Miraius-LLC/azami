# Inspect endpoints after a Ledger cutover

Use this read-only inspection on every machine and login account that
runs a Worker, native agent, or managed service for the deployment.
Inspect the service's user session as well as interactive shells and any
separately configured provider homes. Repeat the checks from the loaded
service environment where it differs from a shell. A machine's role
does not determine which paths are in use.

For global TOML, include foreground Servers and containers when comparing
the effective settings before and after conversion. Use the real service
account, environment, working directory, and mounts. Server startup
also performs Ledger migrations.

Resolve outstanding commands and Receipts before stopping the original
deployment, following the [upgrade
procedure](upgrade-v0-0-3.md#2-resolve-old-operations-before-changing-the-cli).
After cutover, use the following checks before deploying endpoint
retirements. A read-only result is evidence for that machine and scope.
It does not authorize service changes or cleanup.

## Inspect local state

Record only categories or counts. Use `absent`, `current`,
`legacy present`, or `unverified`. For pending evidence, record the
count by class and whether it was reconciled using the original
deployment. Inspect raw state privately with tracing disabled. Keep
transcript text, IDs, tokens, digests, command arguments, environment
values, expanded paths and raw diagnostics out of reports. Skip
unreadable or unsafe input and record `unverified`.

| Area | What to inspect locally | Evidence to retain |
| --- | --- | --- |
| Native prompts | Enumerate active and resumable Claude Code, Codex, and Antigravity conversations for each configured provider home. Antigravity keeps its conversations under `$HOME/.gemini/antigravity-cli/brain`. Use the provider's transcript or history for that conversation and classify only the literal marker prefix and version. Distinguish archived transcripts from live or resumable sessions, including sessions with hooks loaded before their settings changed. | Counts of v1, v2, v3 and unsupported marker occurrences by active/resumable or archived source. The scan cannot establish a Delivery outcome. Close or reconcile eligible old sessions with the original setup before retirement. |
| Receipt spool | Resolve the Worker data directory from its own environment. For the standard Linux and macOS data layout use the absolute `XDG_DATA_HOME` or `$HOME/.local/share` and inspect `azami/hook-receipts` beneath it. Check each protected origin and Node directory, including parked old scopes. Count `.receipt` and `.late-receipt` files separately. Check for other retained or unreadable evidence. Do not open the queue with a Worker just to count it because normal queue loading can move files. | Record counts and whether any original Delivery remains unresolved. Both suffixes are in current use. Locks and empty directories are not pending Receipts. Reinspect with intake paused and the old writer stopped before accepting a zero count. |
| Hook settings | Inspect the effective Claude Code `settings.json` under `CLAUDE_CONFIG_DIR` or `$HOME/.claude`, Codex `hooks.json` under each effective `CODEX_HOME` or `$HOME/.codex`, and Antigravity `config/hooks.json` and `antigravity-cli/settings.json` under `$HOME/.gemini`. Check the applicable provider prompt hook entries, managed ownership marker and executable identity. Compare with the [installer's ownership rules](../../apps/cli/src/hook_settings.rs). Include provider-specific routes and live processes with cached settings. | Count current, verified old and unverified entries per provider. A command that merely contains the name Azami does not establish ownership. An unknown entry remains untouched. |
| Service definitions | On macOS inspect the user LaunchAgent at `$HOME/Library/LaunchAgents/org.azami.worker.plist` and the job in the owning GUI domain. On Linux inspect the definition under `XDG_CONFIG_HOME/systemd/user` or `$HOME/.config/systemd/user` and the loaded user unit, including overrides and enablement. Compare against the service state's `ownership.json` privately. | Report owned or unverified, compatible or legacy, loaded and active state, and whether automatic restart remains enabled. A missing file alone does not establish an unloaded job. Manager access failure is `unverified`. |
| Managed host and child | Use the installed build's `azami node show --json` privately. Check managed state (including `recovery_pending` and `receipt_intake_fault`) and selected versus running build locally. Correlate a manager's main process and the live delivery child using the platform process view. Check for separately launched foreground Workers in the same account. Inspect service state for pending activation and the receipt endpoint in the service's runtime directory. | Report whether the old host or child is alive, whether activation is pending, and whether negotiated support is established for the intended build pair. A leftover socket, lock or pinned image is insufficient to establish a live process. Missing managed status is `unverified` until process and manager checks resolve it. |
| Global TOML | Inspect `/etc/azami/config.toml` and the effective user file from [the configuration guide](../configuration.md#user-settings). Read the root version and only the presence of the relevant sections. Use the [global TOML migration procedure](../configuration.md#migrate-unversioned-global-toml) to compare the selected layers and effective settings of the CLI, Worker start, and Server start privately. | Report only `same`, `changed`, or `unverified` per invocation. |

On Linux, limit the query to the four properties below.

```sh
systemctl --user show \
  --property=LoadState,ActiveState,UnitFileState,MainPID \
  azami-worker.service 2>/dev/null
```

On Windows, use the [sign-in Worker status check](../getting-started.md#start-the-worker-at-sign-in-on-windows)
from the owning interactive logon. The Linux and macOS service and
Receipt paths above apply only on those platforms.

On macOS, inspect `launchctl print` privately from the owning GUI login.
Look for the top-level `state` and `pid` of `gui/<UID>/org.azami.worker`.
Report only `running` or `loaded` and whether a PID was present. An
inaccessible job or missing state is `unverified`. Keep raw output and
diagnostics out of shared terminals and agent logs.

Use the Linux PID only for local process correlation and report status
categories. Treat a nonzero inspection exit or inaccessible login
session or user bus as unverified, then repeat from the actual service
account. Check for non-service Workers on both operating systems.

For a transcript, inspect only the literal `[azami-delivery:` prefix and
count the version token up to the closing bracket or whitespace. Report
counts for v1, v2, v3, and other versions. Quoted text can contain a hit,
so use the counts only to select sessions for local inspection. An
unreadable transcript is `unverified`. Use the provider's history view
for large transcripts. Never request a new agent turn just to inspect
history.

## Decide whether the endpoint can change

Keep old scoped evidence and the matching executable available if a
Receipt or operation is unresolved. If the original Server was already
stopped, follow the approved recovery or rollback procedure with the
original Ledger. A fresh Ledger cannot settle the old Command ID.

Once the owning operator has completed the separately approved drain
and upgrade, inspect again. For a retired launcher definition confirm it
cannot respawn its process. Follow the [upgrade procedure](upgrade-v0-0-3.md)
for the installed build. Check that the installed hooks and Worker match
the supported paths, and verify a current Delivery and Receipt. Record
archived transcripts and unknown hooks as inspection findings. Retire a path only on the scope and schedule established by the
[endpoint retirement design](../../openspec/changes/archive/2026-12-25-retire-legacy-endpoint-paths/design.md).
