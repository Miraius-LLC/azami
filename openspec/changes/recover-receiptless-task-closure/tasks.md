## 1. Recovery and diagnostics

- [x] 1.1 Document and verify reasoned abandonment followed by coordinator closure of a Task with a Result and no Receipt.
- [x] 1.2 Emit stage-specific diagnostics for foreground and managed hook receipt intake and verify the failure classifications.
- [x] 1.3 Update Unreleased and run strict OpenSpec validation and the workspace check.

## 2. Coordinator closure

- [x] 2.1 Close and abandon expired input atomically, guide early retries, and verify the Result and lease checks on both databases.

- [ ] Record a live agent Task with a Result and no Receipt, then verify the coordinator can inspect the evidence, give a reason for abandonment, and close that Task.
