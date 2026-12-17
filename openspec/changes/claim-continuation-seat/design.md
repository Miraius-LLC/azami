# Design

## Context

The [isolated Claude trials](../../../docs/research/claude-seat-lineage.md)
showed that A and its background fork B could both receive native input.
A warm `bg-spare` child did not retain the source transcript in argv.
The self-rebind trial (`bd8c70c1`) also found that a Bash descendant
started in A could stay alive with A's marker after a session change.

## Goals / Non-Goals

Qualify one managed continuation on the same Node without an Operator
credential or an extra human step. Preserve the same Member and Role and
keep the delivery fences. Automatic adoption of arbitrary forks,
cross-Node moves and Codex are outside scope.

## Decisions

### B claims an exact nomination

A current managed provider may nominate one successor when it performs
an explicit continuation of the seated A. The provider registers a
single-use grant on its authenticated Worker path. It pins A's Team,
Member, placement Event and launch generation, and the exact B target,
launch generation and session. Tie B to the launch that the provider
observed or started, including a verified spare claim if one was used.
A second nomination for that placement cannot silently replace the
first. Keep the grant short-lived and within the live Worker generation.
It is scoped to this transfer and conveys no Member credential.

B makes the request. A provider-installed SessionStart hook with source
`fork` or `resume` can request the nominated transfer when B becomes
ready. An explicit `azami member rebind` from B's Bash can use the same
claim path. Neither path chooses a Team, Member or target from arbitrary
caller text. Early hook evidence can be associated with the live
nomination until registration and the peer check agree. It cannot
authorize a write before they agree.

Verify the local caller's kernel peer and lineage under the exact B
generation, B's distinct UUID marker and PID registration, the registered
socket's kernel peer, the shared OS user and enrolled Node, and copied
transcript ancestry from A. The hook source helps corroborate the
transition. A background B can be under `bg-pty-host` or a claimed spare,
even when it is outside A's launcher tree. Verify ancestry under B, not
under A. Treat UID and PID as process evidence and transcript, argv,
hook source and marker as corroboration inside the same-user trust
boundary. This does not isolate malicious same-user code or identify
the person using either session.

An ordinary Bash invocation or SessionStart in B can demonstrate a live
B, but cannot say which of two valid forks was designated by A. Reject a
claim with no nomination or conflicting nomination evidence, regardless
of which fork claims first or was last active. Reject a same-UUID resume
in this qualification, since the old and new endpoints can share the
same native ID. A full in-place replacement under the same UUID needs
separate evidence and is outside this first path.

### What the reported incident establishes

The reported background fork and later use of B fit the endpoint path
we need to qualify, including a B outside A's original launcher. The
reported stock launch did not supply an authenticated seat nomination.
There is no verified record that its hook or an ordinary Bash invocation
was a request to move this seat. The first version therefore cannot
automatically or retroactively recover that existing incident. It could
prevent the same failure for a future managed background continuation:
the provider that launches B nominates it as part of the existing
continuation action, and B's hook claims automatically. A stock
unmanaged case still needs existing authorized recovery. Do not guess
at historical intent from later activity or from the last available
transcript.

### Commit and fence the old seat

Use a capability-negotiated claim through shared Prepare/Execute and
a narrow writer authority distinct from Member and Operator. Recheck
the same Node, active enrollment, Team and old placement Event under
the shared writer. The existing
[`check_rebind`](../../../apps/server/src/workers/registry.rs#L836)
requires A to be absent or changed. Keep that rule on existing paths.
The claim path can instead prove the exact live nomination and B's
full native-ready binding through the final observation guard. It may
commit while A is alive. If B changes before the final observed check,
reject. If an unseen change occurs, commit only the pinned B; neither
credentials nor native admission may follow the newer session.

Consume the grant with the placement write. Use the changed placement
Event and recorded command range as durable evidence of consumption.
In that same transaction
retire A's old binding and reservations, and fence old Member Prepare,
Execute, and input admission by its placement Event. A previously
accepted write can win the writer before transfer. An old credential
cannot write after it. Keep the guard through commit or rollback after
a disconnect. A new Worker generation cannot reuse an old grant.
After Worker replacement, retain durable outcomes, reject unproven
grants, and require fresh current evidence and authorization for any new
attempt. Reconcile uncertain completion by original Command ID and the
exact committed intent from verified B. An absent result never grants
permission to write again.

### Move only proven-unsent work

Use the [shared rebind writer](../../../packages/storage/src/ledger/rebind.rs#L211)
and preserve the Task lineage check. Link one successor only for a head
with definitive non-submission for the exact admission and safe
ancestors. Unsettled admission, unknown outcomes, started Tasks and
their late Receipts remain with the original attempt. The Member keeps
the Task and history. This path does not replay work or authorize
reports from A. An admission that wins the same writer fence first
remains authoritative for its original attempt.

Allow the new claim authority to use the existing Owner notice-handoff
routine; do not give it Owner authority or expand ordinary Coordinator
rebind. Move only the current pending notice with a retained body,
unelapsed deadline and no admission. Retire its predecessor and update
the existing pointer in the placement transaction. Preserve its slot,
deadline and retry budget and schedule. New input uses B's native
socket after the ordinary binding and admission checks. Accept genuine
late Receipts for A only against the original Delivery, admission,
session and correlation.

## Risks / Trade-offs

The grant is the unproven provider dependency. Qualify it with a
disposable managed background launch and the actual Worker and Ledger.
Do not enable a plain fork hook or caller marker as an automatic grant.
