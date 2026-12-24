# Unreaped processes and liveness

An exited child can retain its PID until its parent collects the exit
status. Signal 0 can succeed throughout that interval. On macOS, the
process information call can already stop reporting the birth stamp while
signal 0 still succeeds. Confirm an exited state independently and leave
reaping to the process that owns the child.

The audit used develop revision `285da01e8`.

| Signal-zero call site | What it establishes |
| --- | --- |
| [Worker Claude launch check](../../apps/worker/src/claude/qualified/mod.rs) | Originally kept a Linux zombie live if its birth stamp matched, and treated a macOS zombie with unreadable birth information as unknown. Now checks the exit state of a stamped process. The fallback accepts PID absence or a positive same-UID zombie observation. |
| [Managed Claude exit report](../../apps/azami/src/managed_claude.rs) | Originally rejected an exit report while the child still held its PID. A matching generation in the exited state now suffices. A replaced PID still proves the old generation ended. Unreadable information alone leaves the outcome unconfirmed. |
| [Development tool cache resolver](../../.config/develop-tools/resolve) | A zombie lock owner can hold the cache until timeout. Handle a positive zombie observation in the upstream distribution source so the fix survives redistribution. A live or stopped owner should continue to hold the lock. |
| [Linux Worker service acceptance recipe](worker-autostart-linux.md) | The deliberate hang must leave the process alive. The recipe now checks for a present, non-zombie state. |

No product or fixture calls `test_kill_process_group`. The Owned
Worker's process stamp tracks launcher generation, and the Managed
Worker waits on the owned child handle. Service-manager checks consult
manager state or an owned child handle. The [owned Codex cleanup fixture](../../apps/azami/tests/owned_codex_lifetime.rs)
already checks `ps` state and bounds its wait. The
[trial process runner](../../xtask/src/trial/processes.rs) already peeks
without reaping, excludes zombies from its descendant-state checks and
uses group signals to request termination.

The Worker and Managed Claude regressions use a private child, observe
its exit with `waitid` and `WNOWAIT`, verify that signal 0 still
succeeds, and check Azami's result before the test parent reaps the child.
Both regressions passed on macOS. A separate Linux check compiled the
shared process inspection and verified the same PID generation while
live and after exit, then confirmed the PID was absent after reaping.
