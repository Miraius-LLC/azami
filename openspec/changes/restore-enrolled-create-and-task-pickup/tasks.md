## 1. Reproduce before implementation

- [x] 1.1 Reproduce the refused enrolled create with the original selector shape and a disposable Server. Use the enrolled-create fixture, gate the first Worker observation, and confirm creation through the same enrolled source after the observation arrives. Capture the exact refusal and demonstrate the regression before changing product code.
- [x] 1.2 Use the existing Codex peer fixture to force the order of one input, pickup evidence, and queue reply or reply loss. Reproduce the unknown Task outcome even when matching evidence is available. Exercise a different Delivery or conversation as negative evidence.

## 2. Fix and verify

- [x] 2.1 Apply the smallest Team creation change at the reproduced refusal boundary. Verify that mismatched, occupied, and unverified sources still cannot create, and that recovered Command IDs do not duplicate creation.
- [x] 2.2 Attach proven pickup to the original admission through the existing Receipt path. Verify no second input and no inferred Receipt for queue acceptance or mismatched evidence.
- [x] 2.3 Run the focused regressions before and after the product edits. Synchronize through explicit signals under absolute deadlines.
- [ ] 2.4 Run `mise run check` once after both fixes and report its actual outcome.
