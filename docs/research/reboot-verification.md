# Unattended recovery after reboot or deployment

Use a read-only deployment verifier to aggregate existing Azami checks.
Azami needs no separate reboot marker, command, or Ledger record. If the
verifier needs positive evidence that the Worker is still connected, the
smallest addition is to populate the existing `worker status --json`
`server_connection` field. The deployment process can supply the existing
verification trigger when it knows what changed.

## What the current output proves

| Check | Evidence and limit |
| --- | --- |
| Server readiness | `azami server check-ready --json` probes the configured loopback listener on the Server host. A ready response shows that the local Server can serve. It does not identify a build or verify a remote Worker's path to the Server. See [the readiness probe](../../apps/server/src/lib.rs#L394) and [the JSON result](../../apps/azami/src/main.rs#L674). |
| Worker and provider | `azami worker status --json` reports the managed service, PID, startup policy, provider availability, and, when available, the managed child's admission state, `delivery_ready`, recovery state and Receipt intake faults. Login-required startup cannot satisfy a boot-before-login requirement. The top-level readiness and connection are currently `unknown`. An open admission state shows the last confirmed open, with no independent bound on connection freshness. Missing managed status is inconclusive. See [service status](../../apps/azami/src/worker_service.rs#L1068) and [managed status](../../apps/azami/src/managed_worker.rs#L330). |
| Expected Team and seats | Use `azami team show --team TEAM_ID --operator --json` for the expected Team. Check the expected Member and pane bindings and current observations. The observation output distinguishes availability and includes age when known. A read from the expected seated pane also exercises that Member's authority. A stored seat or a successful Operator read alone does not establish fresh Worker connectivity, hook forwarding or an agent's progress. See [Member overview JSON](../../apps/cli/src/run_member_status.rs#L42). |

The verifier owns proof that the machine rebooted, using its existing boot
identity check. After that, read only the configured scope and poll within
its existing timeout. A required check with missing or stale evidence
cannot pass. If end-to-end hook forwarding is required, verify a Receipt
in a disposable Team as a separate acceptance check.

## When a deployment needs verification

Classify the applied changes at the deployment boundary. Verify changes
that affect boot, service registration, the Ledger, or the deployed runtime
and its acceptance path. Documentation-only changes yield an empty affected
list. Unclassified runtime impact requires verification. Reuse the existing
delivery and acknowledgement for this trigger. No separate trigger is
needed when the deploy runner already calls the verifier with that context.

Use the successfully applied revision from the deployment receipt as the
expected revision. A clean source commit identifies a source deployment.
For a container, use the recorded image digest and revision label. Compare
with the deployed component's current startup identity where available.
`azami --version` identifies the executable invoked, and `running_build`
describes the managed process whose startup record matches its PID and start
time. Neither identifies a replacement child on its own. A dirty or unknown
build cannot prove that the expected revision is running. The components may
have different expected builds. Compatibility and activation remain owned by
[the Worker update flow](../../openspec/changes/converge-local-installations/design.md).
See [build identity](../../docs/development.md#identify-a-development-build),
[startup evidence](../../apps/azami/src/build_identity.rs#L8), and
[container evidence](../operations/server.md#deploy-a-container).

## Minimal addition and verifier result

Populate `server_connection` with `connected`, `disconnected`, or `unknown`
from the current managed child's authenticated connection and timely lease
renewal. Invalidate positive evidence on disconnect, child or generation
change, or expiry. Retain `unknown` when the current child cannot be verified.
Reuse the existing status exchange and heartbeat. Keep update blockers,
delivery admission and Receipt intake in their existing fields. The relevant
part of a successful status reply would be
`{"result":{"server_connection":"connected"}}`.

The external verifier can return the existing versioned pass/fail shape.
It exits 0 for pass and 1 for fail, including a required check that stays
unknown at the deadline. It uses the deployment receipt for correlation.
Any existing policy for reviewed, expiring exceptions stays with the verifier.
If a separate trigger is required by the integration, its existing envelope
can carry `{"version":1,"repo":"azami","deployId":"0123456789abcdef0123456789abcdef01234567","affected":["unit","deploy"]}`.

```json
{
  "version": 1,
  "result": "fail",
  "items": [
    {
      "id": "worker-connection",
      "check": "Worker connection",
      "result": "fail",
      "reasonCode": "worker_connection_unverified",
      "nextStep": "Run azami worker status --json and inspect the reported connection state."
    }
  ]
}
```
