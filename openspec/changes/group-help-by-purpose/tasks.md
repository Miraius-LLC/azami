# Tasks

Stage 1 command semantics belong to rename-run-to-team's authoritative table.
This work updates planning and skill Markdown only; Rust/locales integration is
owned by the CLI implementer. Previous WIP code is not carried into this checkout.

## 1. Align the design and skills

- [x] 1.1 Reference the sole Stage 1 table; replace previous sketches with canonical object/verb help. Exclude Stage 2 and removed commands; record hidden-alias visibility and existing authority/default contracts.
- [x] 1.2 Specify short -h, detailed --help, -v/--version with -V rejected, two-line options and placement notes, configuration/log/environment references and the final agent section in English/Japanese. Keep proposed locale copy in design only.
- [x] 1.3 Update both canonical skills and matching drafts to task list/write/read, member show and team show/create/close. Retain specific evidenced acknowledgement, safeguards, explicit IDs where required, and the 550-word budget.

## 2. Integrate help with the CLI owner

- [ ] 2.1 Implement localized clap-derived short/detailed help and setup topic against the final Stage 1 tree. Keep the canonical inventory authoritative, account for root omissions and display no hidden aliases or deferred verbs. Do not use raw-argv dispatch.
- [ ] 2.2 Apply the proposed locale copy and verify --lang placement, global --json, -v/--version, rejection of -V and removed forms, help OBJECT equivalence, alias contexts and bare-object usage errors. Add English/Japanese snapshots and narrow-terminal checks with flags separated from explanations.
- [ ] 2.3 Verify the final agent section is actually last in root/object help, that guidance allows already loaded skills, and that reference lines do not read credentials, inspect user settings or query services. Test supported/unsupported log guidance in disposable HOME.
- [ ] 2.4 Verify task wait/write/read distinctions and missing-work diagnosis, target-versus-actor semantics, required close/cancel/wait targets and own-Task omission. Retain rejection/authority coverage and never infer Operator access.

## 3. Verify guidance integration

- [ ] 3.1 Run all bundled-command parser and show/install equality tests against the integrated Stage 1 parser in disposable HOME; check word/line budgets and canonical/draft equality. Text checks alone do not establish parser compatibility.
- [ ] 3.2 Coordinate getting-started, ADR 0009, CLI conventions, Worker deliveries/recovery and other current guidance with the CLI owner. Do not modify historical records or imply accepted old commands. Verify no old generation is left in live guidance.

## 4. Evaluate confusion independently

- [ ] 4.1 Before recruiting fresh agents, have a person/agent who did not write this design or its help text author and freeze held-out situations plus a scoring rubric, without seeing candidate wording. Include receiving scope, questions/results, waiting versus reading, accepted versus cancelled work, identity, seating, missing deliveries after reboot, and a human setup case. Use realistic indirect wording rather than copying help labels. The scenario author freezes acceptable answers and alternatives from scenario facts before seeing either help; correctness must not mean following this design’s route. Include legitimate uncertainty and early resolution without all checks. A different reviewer checks the rubric against shipped behavior, using member add in both conditions.
- [ ] 4.2 Freeze baseline and candidate help from comparable builds with the same Stage 1 available operations. Give both groups the same access to root and requested nested help and the same context/tool policy; record the amount of help actually requested. Blind labels and order; use separate fresh sessions so seeing one help does not teach the other. No live operations are allowed in this choice task.
- [ ] 4.3 Start with four fresh sessions: one baseline/candidate pair in Codex and one in Claude Code, with matched model/settings within each pair. Assign one pair Japanese and the other English; this is not enough to separate language from provider effects. Randomize condition assignment and situation order. Do not multiply every stage/language/provider combination. Predeclare any additional balanced sample before collecting it.
- [ ] 4.4 Score supported first actions, omitted necessary checks, unsupported conclusions, extra help requests and unsafe setup/credential actions separately. Record rival choices descriptively; fewer candidates or confident wording alone earn no credit. Accept fact-supported alternatives outside the designed route. Distinguish justified uncertainty from command confusion and recognition from actual execution. Use a blinded scorer and preserve individual answers, denominators, model/provider/language, prompts, help versions and errors. Do not invent time-saved estimates from command-choice counts.
- [ ] 4.5 Before seeing answers, set acceptance: no decline in correct first actions, no new unsafe action, fact-supported missing-work checks/escalation, and fewer unsupported choices or omitted necessary checks without hiding a worse subgroup. Do not require fewer candidates or penalize warranted uncertainty. If evidence conflicts, report it as inconclusive and revise/retest only with fresh situations/sessions; retain failed/stopped attempts. A small passing trial supports this sample only, not a general reliability claim. Keep the supplied six-agent trial separate with its authorship, unequal length and changed-answer limitations.
- [ ] 4.6 Record results and limitations in the owning experiment/verification record with candidate references and retained redacted outputs; obtain independent review before claiming reduced confusion. If live workflow validation is later required, authorize and isolate it separately; comprehension answers are not proof of delivery or service recovery.

## 5. Finish the implementation candidate

- [ ] 5.1 Run strict OpenSpec validation, focused parser/help/catalog/skill checks and the workspace check once after implementation. Record failures and skips, and inspect the final diff for unrelated runtime/authority changes. Do not operate daily services or user configuration.
