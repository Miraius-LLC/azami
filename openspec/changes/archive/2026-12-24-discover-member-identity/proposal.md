# Proposal

## Why

A seated agent currently needs its Run and Member IDs before the Worker
can acquire its scoped credential. Without an Operator token, a mistaken
Operator invocation gives configuration guidance rather than a usable
Member path.

## What Changes

- Add `azami member current` to list all verified current seats for the locally selected
  pane without arguments or an Operator token, excluding ended Runs; return
  Run, Member, Role, and an explicit Member status command for each seat.
- Preserve the existing Worker/OS-user trust boundary: selecting another real
  pane on the authenticated Node can discover its seats; discovery does not
  authenticate the calling process or isolate agents sharing that OS user.
- Report an empty verified result with a next action and never select one
  of several seats implicitly.
- Add one capability-gated Worker read for binding-scoped seat discovery;
  reuse local observation and existing Member credential verification.
- Put the static next command `azami member current` first for definitive
  Operator authentication/actor rejections, even without a Member form;
  preserve the original diagnostic except for the scoped wording owned by
  `explain-cli-mistakes`, and make no additional communication.
- Deliver optional Member selectors as a required second stage in v0.0.3: fill missing selectors
  only from one verified seat and stop on zero or multiple seats.

## Capabilities

### New Capabilities

- `member-identity`: Verified discovery of the caller's active Member
  seats and contextual guidance from rejected Operator invocations.

### Modified Capabilities

None. This adds a discovery contract alongside the pending Formation CLI
and Worker connection contracts, without replacing their authentication,
authorization, or recovery requirements.

## Impact

The executable composes CLI, Worker verification, and shared client calls;
server/application/storage boundaries own current-seat lookup. The wire
addition requires generated bindings and compatibility coverage, but no
new credential store, provider protocol, or Ledger Event is proposed.
Related work: `expose-formation-cli` tasks 1.2.2 and 2.2,
`connect-workers-to-server` tasks 2.1.3 and 2.2.3,
`add-server-client` task 2.7, and the existing Task cancellation contract.
`rename-assignment-to-task` lands first and owns the Task terminology and
command rename.
Pane-readiness presentation remains in the separate pane-list follow-up.

`organize-cli-by-noun` owns the overall noun/verb layout and Advanced help
group for setup commands, including server and worker; this change adds
only `member current` and its identity behavior. There is no formation
command prefix or rename of the domain/formation package.

## Closure

Verified seat discovery is available through `member show`. The former `member current` command and Operator fallback were retired by the canonical CLI and enrolled-seat authority.
