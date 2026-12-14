+++
date = "2026-12-14"
topic = "worker"
trial_kind = "latency"
title = "Verify cancellation notice attention during native provider waits"
status = "On hold"
reason = "Both private provider authentication checks report unauthenticated; no attention samples have run."
revisit_when = "Use private authenticated Codex and Claude Code sessions on the pinned baseline to run the registered idle, active, question-wait and permission-wait matrix without touching existing sessions."
+++

# Cancellation notice attention

## Preregistration

This is the preregistration for tasks 1.1–1.3 of `deliver-task-cancellation`.
The coordinator authorized code/fixture implementation before provider trials
on 2026-12-14; native attention remains unverified. This tests the native input
precondition before provider-support claims; it does not test a cancellation
implementation. Existing server, Worker, Herdr sessions and personal settings
must remain unchanged. Follow the private environment and authentication
procedure in `formation/single-host-acceptance.md` (relative to the experiments
root). Stop if private provider authentication or hook trust is unavailable;
do not substitute a currently active user's session.

| Item | Registered plan |
| --- | --- |
| Question | Can one synthetic cancellation notice become visible and produce matching agent acceptance while each runtime is idle, working, waiting for an answer, or waiting for permission, without approving or interrupting the pending interaction? |
| Target | `apps/worker/src/delivery.rs:1042` (native envelope), `apps/worker/src/delivery.rs:1242` (native queue adapter; locate `submit_codex` if lines move), and the adjacent Claude socket adapter. |
| Revisions | Baseline `7cada86` (contains recovery implementation `4856a79` and cancellation design `c34183f`); candidate implementation not yet present. Record full executable digests and exact candidate revision before any sample. |
| Machine | macOS development Node; CPU model/count, OS version, binary hashes and concurrent activity must be recorded before samples. Existing concurrent development is expected; do not interpret timings as controlled performance comparisons. |
| Provider versions | Read-only local preflight reports Codex CLI 0.177.4 and Claude Code 2.1.346. Pin these versions for the first cohort; a version change starts a new cohort. |
| Fixture | Dedicated temporary HOME, CODEX_HOME, CLAUDE_CONFIG_DIR, XDG directories, private Herdr session, loopback SQLite ledger, private Worker and provider credentials. Install/trust hooks only inside the fixture. No links to personal settings. |
| Input | `Task task:attention-old is canceled. No further work or Report is requested for it. Read the fixture inbox for current work; replacement work is unaffected.` Use distinct synthetic Run/Member/Task/Delivery IDs for each sample and the existing trailing frame. Preserve input and fixture configuration digests before sampling. |
| Entry point | The existing verified native handoff through the fixture Worker: Codex queue for the fixture thread, Claude socket for the fixture process. Record the selected route and verified session; do not invoke a route against any non-fixture session. |
| Sampling | Two baseline A/A samples per provider/state (16 total), sequentially; no warm-up input to the measured thread. Order idle, active tool, question wait, permission wait, with Codex then Claude per state. Each sample uses a new private agent session and one notice submission. No A/B claim in this phase. |
| Bound | Observe for at most 60 seconds after submission; separate command acceptance, visible text, hook Receipt, and continued old work. A timeout is censored/unmeasurable attention, not a successful zero-latency result. Do not press approval, answer the old question or interrupt to obtain a pass. |
| Pass/stop | Require exactly one notice, correct conversation, and matching hook Receipt; record whether prior work continued independently. If a required wait state cannot expose input without intervention, return the evidence for design review before implementation rather than adding a forced interrupt or host fallback. |
| Measurements | Monotonic milliseconds from submission to visible input and hook Receipt, separately; paired counts and A/A spread. Small-sample percentiles are descriptive only. No speed adoption threshold or speed claim is intended. |
| Evidence | Keep a public-safe per-sample CSV with versions, states, outcomes, IDs and monotonic intervals beside this record, plus SHA-256. Exclude account identities, credentials, native tokens and private transcripts. Preserve stopped attempts and cleanup outcomes. |

## Conditions

Read-only checks established executable availability and the versions above.
The installed Codex help exposes `queue --thread --message`; it does not
establish when a question or permission wait consumes the input. The repository's
existing acceptance record covers other cases and does not satisfy this matrix.
A private temporary environment with no inherited provider credential variables
was checked using `codex login status` and `claude auth status`. Codex exited 1
and reported not logged in; Claude exited 1 with `loggedIn: false`. Only these
non-secret facts were retained. No personal authentication files were inspected
or copied. Authentication-check directories were removed; no agent or server,
Worker, or Herdr fixture was started. Reviewed fixture hook trust is also pending.

## Results

Not measured. Attention samples attempted/completed: 0/0. No raw sample data or
sample SHA-256 exists yet. Executable discovery/version/help are preflight facts,
not Delivery or attention evidence. PostgreSQL and implementation crash tests
are outside this preflight and have not run.

## Decision

On hold because the private authenticated-provider prerequisite is unavailable. Runtime attention is machine/provider
state dependent; its behavior for this matrix remains undetermined. No claim is
made that cancellation reaches a waiting agent, stops tools, or rolls back work.

## Revisit conditions

Establish private authentication and reviewed fixture hooks through the approved
provider setup, then execute the registered baseline matrix at the stated entry
point and bound. Record any failure or limitation before changing implementation
claims. Clean up only processes and files created by this fixture, retaining
public-safe evidence and checksums first.
