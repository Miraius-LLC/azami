# Tasks

## 1. Reproduce and qualify

- [ ] 1.1 Extend the isolated stock Claude Rust round trip after R61 to send no prompt to B before the durable placement moves. Use clear hook, registration, placement and body hook signals with absolute deadlines. Assert the same Member, Role and window, exact B, and one new Message body in B with zero in A. Run these assertions on the R61 baseline before the R59 product change and retain the failing result.
- [ ] 1.2 Run the stock 2.1.354 controls for each plain or qualified path and OS to be enabled. Reuse the same Rust fixture with the candidate binary as an input, verify the actual version and path, and list qualified combinations in one place. Keep clear and prompt qualification separate.
- [ ] 1.3 In separate real Claude cases, pause A after the final target check before sending and pause an incomplete A frame after its prefix is written. In each case prove that B is live before release, assert zero old input in A, B and a separate live control window, then assert one complete new Message in B. A case that cannot reproduce its ordering does not qualify the combination.
- [ ] 1.4 Cover file present, uniquely resolved but absent, unreadable, and ambiguous transcript evidence. Only positive absence can use the same-launch no-transcript state.
- [ ] 1.5 For each candidate version, OS and path, compare a normal clear from A to B with End A followed by an intervening C and clear Start B. Withhold all C lifecycle hooks, observations and End from the Worker. Demonstrate independent transition evidence or an observable continuity gap, and assert that the negative case leaves the seat and Deliveries unchanged. Leave automatic clear disabled for combinations where the two cases cannot be distinguished.

## 2. Capture and commit

- [ ] 2.1 Reuse the installed clear hook parser and local relay. Share pairing, order and deadline logic. Supply plain process, terminal, registration and transcript evidence through the existing native observer. Retain the qualified adapter's evidence path.
- [ ] 2.2 Submit a distinct, negotiated clear claim after the accepted B observation. Reuse the continuation Observe, Commit and Lookup and the existing Ledger writer for scope, conflicts and Delivery retirement. Persist the verified window against the new placement inside that commit. Add the no-transcript branch state and promotion check to the existing writer. Regenerate and check the protocol bindings.
- [ ] 2.3 Check duplicate and superseded pairs, reordered or missing hooks, an expired observation or writer, another process, changed transcripts, unsupported versions, mixed peers and a lost commit response. Check the original delivery outcomes and late Receipts for accepted or uncertain old input, and only one eligible successor. Exercise the writer regression on SQLite and PostgreSQL.
- [ ] 2.4 Deliver End A and a later Start B with an intervening observed Session or authenticated non-clear transition. Hold an intervening same-launch hook in verification and prove the old End cannot be consumed. With B's Start missing, let C reach verification first and confirm that neither Start C nor a late Start B can use End A. Assert no move, no replacement Delivery and no change to the original Delivery state in these rejected cases.
- [ ] 2.5 Retain A's historical window ID in the Server's current-generation foreground history. Match it against the committed source placement and B's current window in Observe and under the writer. Exercise a same-pane, same-launch claim with a different historical A window or a mismatched committed window. Assert the seat and its Deliveries remain unchanged.

## 3. Verify the integrated behavior

- [ ] 3.1 Run the same positive and negative Rust fixture assertions after implementation and keep the existing prompt and explicit rebind coverage. Run the standard macOS workspace check and the dev workspace check with disposable PostgreSQL. Record actual results and supported platform paths.
