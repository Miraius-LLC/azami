+++
date = "2027-01-01"
topic = "worker"
trial_kind = "diagnosis"
title = "Count full process listings behind seated commands on macOS"
status = "Declined"
reason = "Seated Claude Code commands caused no full process list. Antigravity commands make three, but the later two belong to replacement checks."
revisit_when = "Reopen when a safe API can list PIDs alone or by terminal, or when unmanaged Codex or Antigravity windows become common on macOS. Count lists per command first."
+++

# Full process listings behind seated commands on macOS

## Preregistration

An [earlier record](macos-pid-enumeration.md#calls-per-command) estimated that
listing every process costs a seated command about 30 ms on macOS, from two
Worker lookups and a 15 ms median per list. It did not observe the lists.
Find how many full lists `member show`, `task list` and `message write` cause at
`09326dc79`, which caller makes them, and what share of the command they take.
`1a28f2097` has the same code on this path.

1. Count local lookups by placing a forwarding socket between the released
   CLI and the running Worker. Run each command five times from a Claude Code
   window. `message write` names a recipient that does not exist, so the Server
   refuses it and records nothing.
2. Measure the CPU time of the delivery child over alternating blocks: idle,
   then 20 `member show` calls, three pairs, under one minute. Twenty calls
   with two full lists each would add about 600 ms. Sample the child's stacks
   during a separate block and search for the process-table refresh.
3. Time one full list with an optimized probe using the locked sysinfo 0.40.5
   and the product's refresh options: one first call and 30 warm calls.

Decline a change if the everyday commands make no full list, or if the two
lists protect separate decisions and no approved safe API can select one
terminal. Keep both lookups when the second detects a replaced conversation.
Stop a block when a command fails for an unexpected reason.

## Conditions

Measured on 2027-01-01 from 23:08 JST on an Apple M1 Max with 10 logical
CPUs, macOS 27.3 and Rust 1.101.0. The host had about 1,490 processes and
unrelated work running. The one-minute load was 11 to 27, so command wall
times describe a busy host. No load was injected. Series 1 and 2 used the
released `09326dc79` CLI and its running Worker.

The plan changed during the run:

- Two attempts at series 1 recorded no lookup. The private runtime directory
  first lacked the endpoint file and then a held receipt lock, so the CLI
  took its native path. Adding both gave the counted run.
- The running host had no Codex window or Antigravity foreground client.
  Three existing tests in `apps/azami/tests/member_current.rs` covered other
  agents at `1a28f2097`. A temporary overlay logged each call to
  `process_ids` and its caller. The overlay was removed.

## Results

| Seated command from Claude Code in Herdr | n | Local lookups | Median (range) ms |
| --- | ---: | ---: | --- |
| `member show` | 5 | 2 | 333 (228–610) |
| `task list` | 5 | 2 | 220 (167–260) |
| `message write`, refused recipient | 5 | 1 | 176 (131–246) |

The refusal arrives before the second lookup. An accepted write also rechecks
the window, by code reading. It was not sent during this trial.

One full list took 16.28 ms first, then 16.90 / 18.87 / 20.57 ms at warm
p50 / p95 / max (n = 30, minimum 15.57 ms).

| Full lists per command | Claude Code | Antigravity | Unmanaged Codex |
| --- | ---: | ---: | ---: |
| Count | 0 | 3 | 2, by code reading |
| Caller | None | CLI, `antigravity.rs:399` | Worker, `foreground.rs:183` |
| Estimated time at the warm median | 0 ms | 51 ms | 34 ms |

Three observations support zero for Claude Code:

- Across 48 `member show` calls in two sampling blocks, 266 stack samples
  fell inside the Worker's selection and none included a process list.
- The delivery child used 280, 220 and 240 ms of CPU for 20 calls each,
  including background work. The idle blocks used 130, 200 and 40 ms over
  6.0, 8.6 and 4.5 seconds, against 8.6, 4.5 and 4.2 seconds with commands.
  Two lists for each call would have added about 600 ms.
- The Claude test made no list for `task list`. The overlay did not separate
  `member show` from setup retries of `member add`, so its zero rests on the
  two observations above.

Antigravity `member show` and `task list` made exactly three lists in each
of four invocations, all from the CLI. They identify the caller, bind it, and
bind it again after the Server answers. `message write` uses the same entry
point and was not run for this agent.

The Codex test also recorded no list for `task list`. Its substitute
window did not reach the unmanaged foreground proof, so that result does not
describe a real unmanaged window. The count of two comes from one proof in
each lookup. A Codex window launched by Azami returns before this proof.

## Decision

Decline a change. Everyday Claude Code commands have no full list to remove.
The earlier 30 ms estimate multiplied two lookups by the single-list time and
does not apply to them.

Keep the repeated checks for the other agents. In each case, the later check
refuses the command if the conversation, process or connection changed after
the first one. Reusing the first answer would remove that protection.

Making each list cheaper would preserve the checks. No locked dependency
offers it safely: `proc_pidinfo` 0.1.4 reads one known PID, and sysinfo 0.40.5
reads details for every process. The same-terminal selection measured in the
earlier record would serve the Codex proof. Antigravity searches for a daemon
without a terminal, so it needs a list of all PIDs without their details.

The list time depends on the machine and its process count. The number of
lists depends on the agent and entry point.

## Evidence

The [measurements](seated-command-process-enumeration.tsv) have SHA-256
`d46085e8163822e5b7311698fc09ba090a863c32eea0d1192f0800bd36dc2fe3`.
For `delivery_cpu`, `count` is the number of successful commands. For
`full_list`, it is the number of PIDs. The stack samples, caller logs,
overlay and probe contain local paths and are retained by the maintainers.
Their checksum list has SHA-256
`5e9b4096638041913e9a6874213c2408dd36ac3c7e8235c79c9146e1649ca170`.
