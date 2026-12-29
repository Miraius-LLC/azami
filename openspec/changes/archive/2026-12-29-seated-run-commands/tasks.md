# Tasks

## 2. Fill vacant Roles under the original commands

- [x] 2.4 Document and exercise the four-window walkthrough with existing vacant Roles and active Tasks; verify the Run ID, existing Task IDs/assignees, Delivery state and reports remain unchanged, and each added pane can discover its seat without an Operator token. Assign a new Task to an added Member, verify inbox and report succeed from its own pane, and submit another report on a pre-existing Task from its original Member. Verify inbox/report rejection from another Node, another pane on the same Node, and an ended Run, without inbox disclosure, report writes or actor fallback.

## 3. Acceptance for filling vacant Roles

- [x] 3.1 Review the command authority matrix and proposed ADR 0011 against code and negative authorization tests; validate OpenSpec, focused client/server/storage entry points and the workspace check, reporting actual failures/skips. Track acceptance for creating Roles with initial seats separately.

Use the [Team CLI command table](../2026-12-24-rename-run-to-team/design.md#stage-1-authoritative-command-table) for the current verbs.

## 4. Prepare support for creating Roles with initial seats

- [x] 4.1 Verify Role creation honors the non-coordinator scope in ADR 0011 and confirm that the acceptance checks for filling vacant Roles are complete. Retain the acceptance goal of expanding an active Team beyond its original Roles.

## 5. Create Roles with initial seats

- [x] 5.7 Verify one real native Delivery to a Member seated in an added Role. Follow the [live acceptance procedure](../../../../docs/reviews/stage-b-seated-team-acceptance.md#one-live-native-delivery) and record the correlated prompt, Receipt, and Result.

Cross-version checks for the reader leases remain in the
[next-release verification list](../../../../docs/roadmap/v0-0-3.md#next-release-verification).
