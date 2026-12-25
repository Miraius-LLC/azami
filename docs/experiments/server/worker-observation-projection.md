# Server projection of Worker observations

The server keeps one observation projection per Node. The intake boundary
provides the authenticated Node, and reports are scoped to the current
connection generation. Lease expiry fences that generation. A new
generation starts again with a full snapshot.

In this fixture, the projection receives reports directly. There is no
network, timer, or database dependency. Run the cases with locked
dependencies.

```sh
cargo test --locked -p azami-server --test observation_projection
```

| Case | Expected outcome |
| --- | --- |
| Reconnect | Retained observations become stale. Reports from the wrong Node or an old generation cannot change them. A full snapshot establishes a fresh view and new binding revisions. |
| Sequence gap and expiry | A missing report invalidates continuity. An older snapshot cannot restore it. A new full snapshot may be empty. Expiry prevents more reports from the expired generation, and delayed expiry of the old generation leaves its replacement active. |
| Retries and binding revisions | The latest identical retry returns the same outcome. A conflicting retry leaves the projection intact. Activity and unrelated panes preserve the selected binding revision. A replaced session changes it. |
| Duplicate pane IDs | A snapshot with repeated pane IDs leaves the current view and sequence intact. |
| Provider continuity loss | Updates leave retained observations stale until a fresh full snapshot arrives. |

The initial fixture failed to compile before the projection was added.
All five cases passed with the projection in place.

## Binding evidence for seating

The projection must return a binding revision only for the current Node,
pane, and session. The unit fixtures check that boundary using direct
reports and fixed sequence numbers.

```sh
cargo test --locked -p azami-server --lib observations::tests
```

| Case | Expected binding evidence |
| --- | --- |
| Wrong Node | A report for another Node leaves the binding and the next sequence intact. A lookup for that Node returns no revision. |
| Duplicate update | An identical retry returns the original outcome. A conflicting retry changes neither the accepted pane data nor its revision. |
| Snapshot continuity | A consecutive full snapshot preserves the revision. A gap makes the retained pane stale. A retry and an older snapshot cannot restore it. The next accepted snapshot establishes a new revision even when the session is the same. |
| Session replacement | The observed session no longer supplies a revision after replacement. If it returns to the same pane, its new revision invalidates seating prepared before the replacement. |

All four binding regression cases passed. The server's unit test binary
and the projection integration suite passed 15 and 5 cases respectively.
The fixtures required no change to projection behavior.

Live RPC intake, the client read path, and restart acceptance are tracked
in [the Worker connection tasks](../../../openspec/changes/archive/2026-12-25-connect-workers-to-server/tasks.md).
End-to-end observation latency remains unmeasured until the client can read
a live, Worker-fed projection.
