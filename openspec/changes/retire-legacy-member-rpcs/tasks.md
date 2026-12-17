## 1. RPC retirement

- [x] 1.1 Verify both deployed CLI revisions use shared Formation entry for the affected Member operations.
- [x] 1.2 Remove the retired RPC paths and capability advertisement. Regenerate the protocol bindings.
- [x] 1.3 Verify shared-entry behavior, Operator calls, and refusal of the retired paths.
- [x] 1.4 Check Connect `unimplemented` in the production router and preserve admission failures during startup and drain.
- [x] 1.5 Run the five seated operations with both deployed CLI builds against the integrated Server.
