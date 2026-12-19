# Inspect endpoints after a Ledger cutover

Use this read-only inspection on every machine and login account that
runs a Worker, native agent, or managed service for the deployment.
Inspect the service's user session as well as interactive shells and any
separately configured provider homes. Repeat the checks from the loaded
service environment where it differs from a shell. A machine's role
does not determine which paths are in use.

For global TOML, also include dedicated foreground Servers, containers,
and explicit migration invocations. Compare the selected layers and
effective destinations before and after conversion in each invocation's
actual account, environment, and working directory, including the
container's mounted files.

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
| Native prompts | Enumerate active and resumable Claude Code and Codex conversations for each configured provider home. Use the provider's transcript or history for that conversation and classify only the literal marker prefix and version. Distinguish archived transcripts from live or resumable sessions, including sessions with hooks loaded before their settings changed. | Counts of v1, v2, v3 and unsupported marker occurrences by active/resumable or archived source. The scan cannot establish a Delivery outcome. Close or reconcile eligible old sessions with the original setup before retirement. |
| Receipt spool | Resolve the Worker data directory from its own environment. For the standard Linux and macOS data layout use the absolute `XDG_DATA_HOME` or `$HOME/.local/share` and inspect `azami/hook-receipts` beneath it. Check each protected origin and Node directory, including parked old scopes. Count `.receipt` and `.late-receipt` files separately. Check for other retained or unreadable evidence. Do not open the queue with a Worker just to count it because normal queue loading can move files. | Record counts and whether any original Delivery remains unresolved. Both suffixes are in current use. Locks and empty directories are not pending Receipts. Reinspect with intake paused and the old writer stopped before accepting a zero count. |
| Hook settings | Inspect the effective Claude Code `settings.json` under `CLAUDE_CONFIG_DIR` or `$HOME/.claude`, and Codex `hooks.json` under each effective `CODEX_HOME` or `$HOME/.codex`. Check the applicable provider prompt hook entries, managed ownership marker and executable identity. Compare with the [installer's ownership rules](../../apps/cli/src/hook_settings.rs). Include provider-specific routes and live processes with cached settings. | Count current, verified old and unverified entries per provider. A command that merely contains the name Azami does not establish ownership. An unknown entry remains untouched. |
| Service definitions | On macOS inspect the user LaunchAgent at `$HOME/Library/LaunchAgents/org.azami.worker.plist` and the job in the owning GUI domain. On Linux inspect the definition under `XDG_CONFIG_HOME/systemd/user` or `$HOME/.config/systemd/user` and the loaded user unit, including overrides and enablement. Compare against the service state's `ownership.json` privately. | Report owned or unverified, compatible or legacy, loaded and active state, and whether automatic restart remains enabled. A missing file alone does not establish an unloaded job. Manager access failure is `unverified`. |
| Managed host and child | Use the installed build's `azami worker status --json` privately. Check managed state (including `recovery_pending` and `receipt_intake_fault`) and selected versus running build locally. Correlate a manager's main process and the live delivery child using the platform process view. Check for separately launched foreground Workers in the same account. Inspect service state for pending activation and the receipt endpoint in the service's runtime directory. | Report whether the old host or child is alive, whether activation is pending, and whether negotiated support is established for the intended build pair. A leftover socket, lock or pinned image is insufficient to establish a live process. Missing managed status is `unverified` until process and manager checks resolve it. |
| Global TOML | Inspect `/etc/azami/config.toml` and the effective user file from [the configuration guide](../configuration.md#user-settings). Read the root version and only the presence of the relevant sections. Use the [global TOML migration procedure](../configuration.md#migrate-unversioned-global-toml) to compare the selected layers and effective settings of CLI, Worker start, Server start, and explicit migration privately. | Report only `same`, `changed`, or `unverified` per invocation. |

On Linux, limit the query to the four properties below.

```sh
systemctl --user show \
  --property=LoadState,ActiveState,UnitFileState,MainPID \
  azami-worker.service 2>/dev/null
```

On macOS, run this in the owning GUI login. It reads the manager output
privately, discards its diagnostics and prints only a state category and
whether a PID was present.
Keep raw manager output out of shared terminals and agent logs.

```sh
bun -e '
try {
  const job = Bun.spawnSync(
    ["/bin/launchctl", "print", Bun.argv[1]],
    { stdin: "ignore", stdout: "pipe", stderr: "ignore" },
  );
  if (job.exitCode !== 0) throw new Error();
  const output = job.stdout.toString();
  const state = /^\tstate = ([a-z][a-z ]*)$/m.exec(output)?.[1];
  if (!state) throw new Error();
  const hasPid = /^\tpid = [1-9][0-9]*$/m.test(output);
  console.log(state === "running" ? "running" : "loaded");
  console.log(hasPid ? "pid present" : "pid absent");
} catch {
  console.log("unverified");
  process.exitCode = 1;
}' -- "gui/$(id -u)/org.azami.worker" 2>/dev/null
```

Use the Linux PID only for local process correlation and report status
categories. Treat a nonzero inspection exit or inaccessible login
session or user bus as unverified, then repeat from the actual service
account. Check for non-service Workers on both operating systems.

To scan a known, privately selected transcript with Bun, pass its path
through a shell variable and print counts only. This is a conservative
prefix scan. A hit can come from quoted text, so only use it to select
sessions for local inspection. Invalid input or scan failure must remain
unverified.

```sh
bun -e '
try {
  const transcript = Bun.file(Bun.argv[1]);
  if (transcript.size > 64 * 1024 * 1024) throw new Error();
  const counts = { v1: 0, v2: 0, v3: 0, other: 0 };
  const content = new TextDecoder("utf-8", { fatal: true })
    .decode(await transcript.arrayBuffer());
  for (const [, version] of content.matchAll(/\[azami-delivery:([^\s\]]*)/g)) {
    if (version === "v1" || version === "v2" || version === "v3") counts[version]++;
    else counts.other++;
  }
  console.log(JSON.stringify(counts));
} catch {
  console.log("unverified");
  process.exitCode = 1;
}' -- "$transcript" 2>/dev/null
```

Use a bounded local reader or the provider's history view for larger
transcripts. Never request a new agent turn just to inspect history.

## Decide whether the endpoint can change

Keep old scoped evidence and the matching executable available if a
Receipt or operation is unresolved. If the original Server was already
stopped, follow the approved recovery or rollback procedure with the
original Ledger. A fresh Ledger cannot settle the old Command ID.

Once the owning operator has completed the separately approved drain
and upgrade, inspect again. For a retired launcher definition confirm it
cannot respawn its process. For an owned, supported single-process
registration use the existing restart procedure. For a supported
managed registration verify live replacement. Check that installed
hooks and the host/child match the supported paths and the Worker
reconnects and handles a current Delivery and Receipt. A remaining archived transcript or an unknown
hook is evidence to classify, not a reason to delete it. Report findings
only. Retire a path only on the scope and schedule established by the
[endpoint retirement design](../../openspec/changes/retire-legacy-endpoint-paths/design.md).
