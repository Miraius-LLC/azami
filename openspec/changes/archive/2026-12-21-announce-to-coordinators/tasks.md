# Tasks

## 1. Durable announcement writes

- [x] 1.1 Pin the same-owner audience under the existing writer fence, record the recipients atomically, and preserve same-ID reconciliation and terminal refusal semantics.
- [x] 1.2 Record Operator attribution with the existing Event actor fields and preserve private recipient reads and notice admission.

## 2. Command entry and verification

- [x] 2.1 Expose the announcement destination through Formation Prepare and Execute for a seated coordinator and an Operator.
- [x] 2.2 Verify SQLite, PostgreSQL, native notices and request counts, and record the experiment evidence.
- [x] 2.3 Run OpenSpec strict, formatting, Clippy and the PostgreSQL workspace check.

## 3. Shared conversation notices

- [x] 3.1 Keep all recipient Messages while registering at most one notice per binding. Verify capacity fallback, a distinct pane, Command ID lookup, and receipt text.
