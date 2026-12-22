# Tasks

## 1. Reproduce and qualify

- [ ] 1.1 Extend the isolated stock Claude Rust round trip after R61 to send no prompt to B before the durable placement moves. Use clear hook, registration, placement and body hook signals with absolute deadlines. Assert the same Member, Role and window, exact B, and one new Message body in B with zero in A. Run these assertions on the R61 baseline before the R59 product change and retain the failing result.
- [ ] 1.2 Run the stock 2.1.354 controls for plain and qualified paths on each platform proposed for enablement. With synthetic local data, verify the matched hook pair, the same launch and independent foreground, the cases with and without transcripts before a prompt in B, and stale A frames rejected by Claude across the switch. Keep clear and prompt qualification separate.

## 2. Capture and commit

- [ ] 2.1 Reuse the installed clear hook parser and local relay. Share pairing, order and deadline logic. Supply plain process, terminal, registration and transcript evidence through the existing native observer. Retain the qualified adapter's evidence path.
- [ ] 2.2 Submit a distinct, negotiated clear claim after the accepted B observation. Reuse the continuation Observe, Commit and Lookup and the existing Ledger writer for scope, conflicts and Delivery retirement. Persist the verified window against the new placement inside that commit. Add the no-transcript branch state and promotion check to the existing writer. Regenerate and check the protocol bindings.
- [ ] 2.3 Check duplicate and superseded pairs, reordered or missing hooks, an expired observation or writer, another process or window, changed transcripts, unsupported versions, mixed peers and a lost commit response. Check the original delivery outcomes and late Receipts for accepted or uncertain old input, and only one eligible successor. Exercise the writer regression on SQLite and PostgreSQL.

## 3. Verify the integrated behavior

- [ ] 3.1 Run the same positive and negative Rust fixture assertions after implementation and keep the existing prompt and explicit rebind coverage. Run the standard macOS workspace check and the dev workspace check with disposable PostgreSQL. Record actual results and supported platform paths.
