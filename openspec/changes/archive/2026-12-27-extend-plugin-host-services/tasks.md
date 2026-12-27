## 1. Public contract and activation

- [x] 1.1 Add typed Worker service contracts in `azami-plugin` alongside the published hook traits.
- [x] 1.2 Wire enabled provider activation in the Worker. Map resolved `azami-config` values into the declared non-secret settings view and test that credentials and raw layers stay outside the provider.
- [x] 1.3 Verify the workspace dependency edges and compile a hook-only implementation against the expanded crate. Run the release compatibility gate against the previous tag.

## 2. Provider behavior

- [x] 2.1 Implement native Herdr snapshot and ordered update handling in the provider. With a fake host, test a gap, disconnect, and resnapshot before the Worker marks observations current.
- [x] 2.3 Map provider outcomes in the Worker. Test declared native route order, Herdr eligibility under server deployment policy, visible deferral and coordinator notification when no route can hand off, and reconciliation after a possible submission.

## 3. Integration and measurement

- [x] 3.1 Verify the boundaries with AgentDefinition, shared configuration, localized messages, and the shared client. Document the observation and delivery integration cases for the dependent changes.
- [x] 3.3 During implementation, measure snapshot-to-current and bounded submission latency with a fixed fixture. Keep provider timings distinct from Worker-to-server timings and document the conditions, sample counts, and results in `docs/experiments`.
