# Nodes and checks

azami treats the Nodes attached to a deployment as a shared pool of compute.
A Node is a computer running an azami Worker. From Phase 1, the Worker
reports the Node's operating system, CPU, memory, free capacity, installed
agents, and labels during its handshake with the server. Each handshake
adds a resource report to the ledger. The server also records where Members
are seated, which supports later placement and rescheduling after Node loss.

The server places heavy builds, tests, and checks on eligible Nodes with
available resources. It reserves the resources before starting work and
enforces a concurrency limit on each Node. Work waits in a queue while no
eligible Node has both capacity and a free slot. A lease records its holder
and expiry, and an expired lease is released automatically.
[ADR 0004](../adr/0004-delivery-and-state.md) defines the lease and result
contracts.

Plugins own the behavior of other workloads, such as running matches or
training a model. Through the plugin API, azami provides resource
reservations, leases, and a place to run a process. The plugin determines
what the process does and how to interpret its results.

## How checks are selected and run

The repository defines check selection in the checks section of
`azami.toml`. The policy can select a repository tool that receives
the Candidate's fixed `base..head` range or map changed paths to check
commands. The full repository check suite
is the fallback when selection is unconfigured or any changed file falls
outside the classification. An unclassified change continues through
verification with the full suite.

| Step | Decision and action |
| --- | --- |
| 1. Select checks | Pass the fixed range to the repository's selection tool, or evaluate the changed paths against its configuration. Use the full suite if the selector cannot classify the change or configuration is absent. |
| 2. Check readiness | Preflight returns the applicable blockers it can determine and the next action for each. The operation obtains its required evidence as part of execution. |
| 3. Reserve capacity | Find an eligible Node with enough available resources and a free concurrency slot. Reserve capacity before dispatch. Queue the work while none is available. |
| 4. Run and classify | Run the selected checks for the candidate. Classify the result as it arrives and retain retryability and the Node's resource snapshot for failures. |
| 5. Record evidence | Record the repository and candidate range, which checks ran, why they were selected, and the results. Keep candidate and review evidence with the work history. |

## Result and retry rules

| Failure class | Meaning | Retry behavior |
| --- | --- | --- |
| `check_failed` | A test or check ran and failed. | Keep the failure as a check result for the repository to address. |
| `timeout` | The attempt was cut off by a timeout. | Retryable on the same candidate or work item. |
| `resource` | Resource exhaustion cut off the attempt. | Retryable on the same candidate or work item when capacity is available. |

Capture the result code, failure class, retryable flag, and resource snapshot
in the ledger. Preserve raw failure reason text separately in the content
record under its redaction and retention rules.

## Merge queue

Phase 1 records candidate and review evidence.
[ADR 0008](../adr/0008-separate-formation-from-integration.md) defines the
Formation and integration boundary. In v0.0.2, a Member in the shipper
Role handles merges and pushes, and azami records the evidence. The Phase 4
merge queue starts with one Candidate per attempt and can later add batching,
speculative checks on idle Nodes, and reuse of earlier check results when
the integration base advances through changes disjoint from the checked work.

Pre-push verification and the merge queue's final verification before
integration use the same repository check-selection entry point described
above. Heavy checks may be skipped only when the repository classifies the
entire change as documentation-only, such as edits limited to Markdown under
`docs/architecture/` or `docs/experiments/decisions/`. Run the full suite if
selection is unconfigured or any changed path is unclassified.

### Review requirements

Repository policy is the sole source for which change types require
independent review.
A Candidate can proceed without a review record when repository policy
allows every change in its fixed `base..head` range to do so and the required
checks and CI pass. If any change requires review or is unclassified, the
Candidate requires independent review. Formation routes unresolved policy
exceptions to the coordinator. [Candidate acceptance](../adr/0008-separate-formation-from-integration.md#candidate-acceptance-and-roles)
defines when an eligible Candidate is accepted automatically and when the
coordinator accepts it.

### Close an already integrated Assignment

A Member can report a Candidate after it has landed through another
integration path. azami uses Git to verify that the Candidate head is an
ancestor of the current tip of the configured integration branch. This
evidence permits the coordinator to close the Assignment as already
integrated without a review record. In v0.0.2, repositories using azami
for Integration must use fast-forward merges or merge commits to preserve
the Candidate head. Candidate acceptance governs changes awaiting
integration.

Record the checked tip and Git evidence with the Integration outcome.
Formation links the closure to that outcome as described in
[ADR 0008](../adr/0008-separate-formation-from-integration.md#handoff).
If azami cannot verify ancestry, keep the Assignment open and apply the
normal review requirements.

### Review workspaces

Reviewers read the fixed `base..head` diff and the files needed to evaluate it.
Create a workspace with an empty checkout or materialize only the paths the
review needs. Resolve any additional files from the same fixed revisions.

Record the elapsed time for workspace setup, file materialization, and review
execution separately. Attribute waiting time to the stage that is delayed.
When contention delays workspace setup, keep the review waiting until
capacity is available. The review begins once its workspace is ready.

### Integration queue states

Track each Candidate from authorization through integration.

| State | What the queue reports |
| --- | --- |
| Queued | Its position in the queue and which candidates are ahead of it. |
| In progress | The current integration stage. |
| Blocked | A reason code, such as base drift or a failed final check. |

Queue status shows normal waiting, even when it lasts longer than expected.
Notify the coordinator only when a blocked candidate needs intervention.

A repository that operates its own integration queue can report when a
candidate with a fixed `base..head` range enters that queue. azami records
the candidate as queued and shows its position and predecessors when the
external queue provides that information.

### Cleanup after integration

Cleanup has its own safety criteria for removing a Candidate's worktree,
branch, and temporary storage. Patch coverage is evidence for resource
cleanup only. Recording an Integration outcome or closing an Assignment
as already integrated requires Git ancestry. Before removing any of these
resources, azami verifies all three conditions:

1. The candidate's head is an ancestor of the integration branch's tip, or
   every patch in the candidate is already present on that branch, including
   patches integrated by cherry-pick.
2. The candidate has no uncommitted or otherwise unsaved changes.
3. The resource is no longer in use.

Azami keeps any resource whose conditions are unmet or cannot be verified and
reports what it kept and why. Azami makes these decisions itself so successful
integrations leave no eligible resources behind or require manual cleanup.

## Run work on shared resources

For Phase 4 shipments, a [compatible server replacement](../../openspec/changes/define-central-server-deployment/design.md#preserve-work-and-intake-across-compatible-replacement)
maintains intake and resumes shipment coordination from the ledger. Final
checks and measurements use the normal queue order. The server uses Node
resource reports to place work on any eligible Node with available capacity
and a free slot. Leases account for capacity in use while other work continues.
The repository still selects the required checks, with the full suite as the
fallback for unclassified changes.

Measurements run under ordinary shared load. Use indicators that are less
sensitive to contention, such as retired instructions for CPU-bound work.
Record the load conditions and repeat samples to assess variation.

## Open questions

- How does a repository declare its full check entry point, and which
  selector takes precedence when the repository supplies both forms?
- Which capacity estimates and Node capabilities are required to admit a
  particular kind of check?
