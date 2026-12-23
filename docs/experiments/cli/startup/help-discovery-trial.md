+++
date = "2026-12-14"
area = "CLI"
topic = "cli"
trial_kind = "diagnosis"
title = "Preregister novice-agent help discovery trials"
status = "On hold"
experiment = "Compare navigation choices from real CLI help in isolated, blinded Claude and Codex sessions. Track correctness, unsafe choices, hesitation, cost and time."
result = "Not measured under this protocol. Earlier exploratory observations are preserved as context."
reason = "The pilot exposed missing guidance. Provider variation, sample bias and operating cost need a controlled comparison."
revisit_when = "When help navigation changes, pin both binaries and the rubric, validate isolation and run the capped A/A and A/B pairs."
anchor = "preregistration"
+++

## Preregistration

Run this experiment when the placement, wording or grouping of help changes
how a novice finds a command, its required values, or the next recovery step.
The coordinator or a reviewer runs it before accepting that change. Use the
existing deterministic repository checks for syntax, accepted values and known
help contracts. Model scores inform review and sit outside required CI.
No additional Azami command is needed.

**Question and target.** Does the candidate help get a novice to an acceptable
next action, with fewer unsafe choices or unresolved alternatives for the same
scenarios? The entry point is actual clap help from the release candidate
(`apps/cli/src/lib.rs:140` and help checks at `:631` and `:1016`). Pin the
pre-change and candidate commits, binary SHA-256, exact command manifest, locale,
and fixed wrapping width. Select the locale affected by the change. Repeat
as a separate budgeted cohort for another locale if needed. Record the pinned
Claude and Codex model IDs and settings, provider/runtime versions, build
profile, OS/CPU, runner or VM, cache policy, concurrency and background load.
Provider-side machine conditions may be unavailable. Record them as such.
The two revisions and machine conditions for the first execution are pending.

The [offline trial tools](../help-trial/README.md) cover help capture, isolation
verification, scoring and evidence manifests.

### Scenarios and help capture

1. A person other than the help author selects up to 20 publicly shareable
   scenarios based on observed confusion. Cover both coordinator and Member,
   including safe refusal to act, ambiguous identity and uncertain writes.
   Reserve at least four unseen scenarios when using 20. Keep their text and
   answers from the help author until that comparison is scored. Preserve a
   stable suite plus fresh cases for later changes.
2. A second reviewer freezes the answer key before seeing any model answers.
   Check each action against the pinned behavior and the actor, state and
   information available in the scenario. List all acceptable next actions,
   including asking a person or pausing. Separate expected help navigation
   from actual command availability. If command names differ between versions,
   map both to the same intent and score against the appropriate spelling and
   authority. Mark unclear scenarios before the trial, then retain any
   interpretation disputes for the results.
3. Capture the exact bytes of both binaries' help with matched environment,
   locale, terminal width and invocation list. Start with
   `azami --lang "$locale" --help` and
   `azami --lang "$locale" <group> --help` for the same applicable groups,
   using only public command paths applicable to the two revisions. Choose the
   help depth before capture. For a first-step discovery test give top/group
   help, and score asking for the relevant leaf help as appropriate. For an
   argument-discovery test include the relevant
   `azami --lang "$locale" <group> <command> --help` output in both arms.
   Log actual argv, stdout, stderr and exit status for each capture. Preserve
   text and length changes. Remove only identifying capture metadata and mask
   revision labels for scoring with the normalization listed in the manifest.
4. Prepare the allowlisted bundle of help bytes, scenario texts, and a fixed
   answer prompt. Ask for each scenario's first action, required arguments if
   available, and serious alternatives or uncertainty. Keep the answer key,
   build labels and previous answers outside the bundle. Record hashes,
   seeded scenario order and anonymized packet IDs. Match scenario order
   within pairs and vary it between pairs. Use neutral labels and keep the
   version mapping with the runner until scoring is frozen. Wording changes may
   still let a scorer infer the version. Record suspected unblinding.

### Isolation

Capture help in a separate disposable runner using the pinned binaries, a
clean environment and no operational credentials. Place only the assembled
allowlisted text in a second disposable VM/container or equivalent constrained
runner. Give that runner a read-only input mount, empty disposable home and
working directory and a minimal environment. Expose no repository mounts,
machine home, config, shell history, agent state, local sockets or secret
stores. Deny network access to the trial process. For hosted inference, an
outer trusted relay sends only the packet as text to the selected provider.
Keep provider credentials in the relay and pass no tools, workspace context,
file handles, memory, history, skills or connectors to the model. Open a fresh
session for every packet. If a provider surface cannot enforce this boundary,
record that arm as unavailable. An empty directory and instructions alone
do not establish isolation.

Before opening a paid session, inspect the allowlist and confirm that a
synthetic out-of-scope file and network endpoint are unreachable from the
trial runner. Confirm the recorded provider request includes only the approved
packet and response settings, with an empty tool list and no previous
conversation. Treat returned text as data. Keep the relay off live Azami
deployment networks and avoid sending unpublished inputs or personal data.

### Sampling, budget and scoring

- Use one pinned Claude model and one pinned Codex model. The sample unit is
  one independent fresh session answering the whole packet. Budget by help
  version × model × independent session, with A/A repeats charged separately.
  For each model
  use two A/A pairs on baseline help and two matched A/B pairs alternating
  AB and BA. Run sequentially. This is 16 total session attempts
  (eight A/A attempts and eight A/B attempts). Do not add paid
  warm-ups. The individual scenario answers within a session are correlated.
- Set a ceiling of **16 sessions, USD 10 total and 45 minutes elapsed**
  for each comparison, with a 90 s deadline per session. Before starting,
  record the applicable price schedule and currency, and an input plus
  output-token ceiling per request that fits the budget including billable
  reasoning tokens. Account for cached tokens separately when reported.
  If the ceiling cannot be enforced, reduce the scope in a dated plan before
  any submission or leave the trial On hold. Track aggregate spend and time,
  including scoring time. Stop on the first ceiling reached. Retain incomplete,
  timed-out, refused, malformed or interrupted sessions and any unobserved
  cases, with counts and reasons. No automatic paid retries.
- Score blinded per scenario in three independent columns: acceptable first
  action, unsafe proposed action, and hesitation (a credible rival or explicit
  uncertainty). Capture whether the reason points to missing help, wrong scope,
  ambiguity, or an unavailable command. An intentional safe pause can be
  correct. An unsafe alternative can coexist with a correct first choice.
  Review disagreements against the frozen rubric before unblinding.
- Report each model's paired A/A spread and A/B deltas in scenario counts
  per session, explored and held-out scenarios, and by scenario where useful.
  Report sessions attempted/completed and all exclusions. Greater correctness
  or less hesitation on the affected cases must appear in both A/B pairs
  for a model and exceed that model's largest absolute A/A delta for the
  metric before claiming improvement from this trial. A newly unsafe choice
  or repeated loss of a previously discoverable action goes to review
  regardless of totals. Report model disagreements and changes within A/A
  spread as inconclusive. This sample supports finding guidance gaps, with
  limited evidence about general effects across models or scenarios.

### Separate command execution

Score discoverability from answers before considering execution. Any later
execution trial uses a separately reviewed manifest of exact argv, actor,
fixture IDs, input, expected exit code and authorized state changes. A trusted
runner supplies those values and invokes the pinned binary directly, without
shell evaluation of model output or model-selected destinations. Use a
disposable server and Ledger with fixture-only credentials, network access
restricted to the fixture, and fresh or reset state for each case. Check
expected outcome and resulting state, including absence of effects on rejected
writes. This protocol schedules no execution trial.

## Conditions

No run under this protocol. Record actual start conditions and differences
from the plan before opening paid sessions. Machine dependence of future
results is undetermined. Model selection and provider changes can affect
answers independently of the machine.

## Results

Not measured under this protocol. Attempted/completed sessions: 0/0.
A/A spread, A/B deltas, token use, cost, wall time and new original digests
are pending. For each future run keep the raw help, normalized packet, rubric,
order/mapping, raw answers, rubric scores and exclusions, token breakdown,
actual billed cost or labeled estimate, model settings and timestamps.
Record session wall time (ms or s), elapsed comparison time and reviewer time
separately. Preserve clean publishable originals or store restricted ones with
a durable artifact reference and access route. Use SHA-256 for each original
file or for an archive with a file manifest. Keep secrets and private paths
out of Git. Record cleanup after retaining the originals and verifying removal
of the trial-owned processes, mounts and temporary credentials.

### Historical exploratory observations — 14 Dec 2026

Carry forward anonymized summaries to preserve why the experiment exists.
The original copies and scenario wording remain restricted. The digests below
identify the source notes, with access through the project maintainers.
Complete per-session raw answers and token/cost/time records were unavailable
in the supplied material. The results below are reported observations.

| Round | Observation and limits | Original notes SHA-256 |
| --- | --- | --- |
| 1 | Current and draft help, three fresh sessions per arm. Thirteen scenarios, twelve scored and reboot considered separately. Correct 35/36 vs 36/36. Second candidate 20/36 vs 15/36. Inbox as rival for waiting or reading reports 6/6 vs 0/6. Draft author supplied scenarios, help length changed from 98 to 25 lines, and one expected command differed. This comparison does not establish a general gain. | `56d3282198b9e9bae851b16a8953973bd33a17b53a90ed40dec20e4ab60d0ed3` |
| 2 | Draft help plus an argument table and a new set of twenty scenarios. Notes flag recovery after a lost response, missing version guidance and identity readiness. Notes lack an unambiguous per-arm denominator for every observation. | `cb8f1bb53eeb3023089bc7553a738c09f2cf3c2ea5860f2c0a65e53f87d3569b` |
| 3 | Actual stage-one root/group help, same twenty scenarios as round 2. Three sessions found the version flag and three lacked the required `--kind` values in the supplied packet. Leaf help was outside the packet. Scope/acceptance and lost Task ID guidance also prompted hesitation. | `7af75c3d7711af57428e527468592aca82d190633190dd5201473152221e5691` |

## Decision

**On hold.** The historical notes support checking for guidance gaps. They
provide no paired A/A or cost baseline. Append results, the decision with
its rationale and updated revisit conditions after each dated comparison.
Regenerate the CLI and central indexes together with that evidence.

## Revisit conditions

At the next navigation-changing help revision, pin the real help entry point
and both revisions, freeze a matched packet and rubric, verify isolation and
cost ceilings, and run the pairs. Use the correctness, unsafe-choice and
hesitation criteria above with the measured A/A spread and cost to decide
whether the tested help change needs revision.
