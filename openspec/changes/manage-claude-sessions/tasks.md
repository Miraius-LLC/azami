## 1. Parent and local proof

- [ ] 1.1 Add the opt-in Claude launcher with direct terminal ownership, child exit observation and a controlled fresh launch. Verify that manual exit leaves the same terminal available, that cwd and saved history remain, and that the parent gives and reclaims foreground terminal control.
- [ ] 1.2 Implement launch-bound registration and startup proof using the chosen Claude UUID. Test verification before the first turn without a Herdr observation, and rejection of unrelated PIDs, reused generations, copied context, non-startup reports, and late hooks after exit.
- [ ] 1.3 Prove safe current-session admission in a disposable supported Claude build. Race native submission and a seated Member command against manual clear and resume in both orderings. Cover interrupted or timed-out lifecycle evidence and returning to the old UUID. If the provider cannot fence stale admissions, leave the affected path ineligible and bring the evidence back to design review before enabling release.

## 2. Member resolution and fresh restart

- [ ] 2.1 Feed managed observations and native identities into the existing Worker and CLI binding paths. Test initial seating and a normal seated command without `HERDR_PANE_ID`, verify existing Herdr resolution still works, and reject managed requests when parent or observation continuity is lost.
- [ ] 2.2 Add the explicit coordinator fresh-restart intent and a one-time start request on the target Worker's existing authenticated connection. Test refusals for live children, unauthorized callers, other Teams, node revocation, active work and unsettled input. Prove concurrent requests and response loss cannot cause two starts, including across Worker and Server replacement.
- [ ] 2.3 Reuse the Role transfer and input admission checks at commit. Test stale coordinator, old placement or Worker evidence, concurrent Task and Delivery admission, late Receipts, parent loss and partial startup outcomes. Run the relevant storage tests on SQLite and PostgreSQL.
- [ ] 2.4 Wire the localized CLI and status outputs, document after-exit restart and observation-only recovery, and verify parser, help and `cargo xtask check-command-surface`. Regenerate and compare tracked protocol bindings if protocol sources change.

## 3. Terminal adapter and end-to-end acceptance

- [ ] 3.1 Add a Herdr manifest entry that starts the parent directly in an ordinary pane. Verify its open, resize, Ctrl-C and cleanup affect only the disposable managed pane, and that Herdr agent reports confer no seat authority.
- [ ] 3.2 In a disposable Herdr pane with isolated Server and Worker, seat an opted-in launch, exit Claude locally, fresh restart and verify a new ID and placement before its first turn. Deliver one new Task, record one new Receipt and write a seated report. Repeat the seating and Delivery path with the Herdr provider disabled and Herdr context removed, even if Herdr hosts the PTY. Check delayed old proof and unresolved Delivery remain on the old placement.
- [ ] 3.3 Document only the terminal host and provider builds exercised end to end. Require a host-specific acceptance run before adding a plain terminal or tmux support claim.
