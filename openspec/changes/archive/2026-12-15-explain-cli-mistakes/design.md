# Design

## Context

See proposal.md for motivation. `apps/cli/src/lib.rs` discards clap parse errors when mapping them to `Failure::InvalidArguments`. `apps/cli/src/failure.rs` already owns public classification and output, including optional cause fields, but next_commands currently has one slot. `apps/cli/src/formation.rs` maps missing local Operator credentials to the same authentication failure as remote rejection.

## Goals / Non-Goals

Preserve the failure envelope and authority boundaries while making repair discoverable. Do not change accepted values, retry operations, add compatibility aliases, probe identity on rejection, or redesign authentication. No server or communication changes are included. No performance claim or latency experiment is involved.

## Decisions

### Pairing input and unseated reads

The pairing CLI already knows the source of the Operator token. Keep the
existing remote-rejection classification when the server rejects it.
When local token format validation stops the request, distinguish an
unresolved 1Password reference using its prefix. Report that the token
was not sent. Never retain the supplied value in a diagnostic and point
both failures to pairing help.

Reuse the cancellable, echo-disabled Worker join reader for pairing's
Operator token on terminal stdin. Keep piped and redirected input
unchanged. Restore terminal state before sending the request. During a
request, cancellation reports an uncertain pairing outcome. Treat a
terminal suspend signal as cancellation so echo is restored before the
command exits. On platforms without the hidden reader, reject terminal
input while keeping redirected input available. If no input was displayed
before interruption, the user can obtain a fresh one. Any unseen input
expires on the server.

Distinguish a missing local pane context or a verified empty current-seat
set from a Worker or session verification failure. Reads with an Operator
form can direct an authorized Operator to use that form explicitly.
Member-only reads direct the caller to a seated pane. Preserve opaque
errors for unverified or unmatched bindings and never change the actor.
Treat omitted Member and explicit self on member show as own-seat reads.
Name the required Team and, for other-Member show, a non-self Member in
the Operator guidance.

### Typed safe details, not raw clap output

Retain clap error kind and safe context before mapping to the existing failure classification. Build a typed diagnostic from canonical command metadata and bounded, allowlisted shapes. Never print raw clap error text, argv values, arbitrary remote text or a reconstructed invocation. Canonical option names are safe; unknown tokens are identified using one-based argv positions excluding the executable. Missing options need no position. Use only suggestions already supplied by clap, filtered to canonical command/option names; do not implement a search, edit-distance calculation or alternative ranking. When clap has no safe suggestion, omit it and give help.

Put the nearest recognized command's help first for parser failures. For credential and binding rejection, retain available configuration or Worker help. Do not advertise member current before it is implemented. Retain prior next commands after the preferred action, in their relative order, deduplicated. This intentionally changes ordering, not public classification or the array type. The equals example uses synthetic text and describes a possible fix: quoting alone does not make a separate hyphen-leading token an option value.

### Decision: retain explicit equals syntax for hyphen-leading prose

Do not enable `allow_hyphen_values` for free-text options: clap accepts a following known option as the missing value, violating the requirement not to swallow it.

A standalone parser-only prototype using the locked clap 4.6.10 and one-value `--acceptance` / `--touching` options was executed outside the checkout. The following synthetic inputs compare the default with `allow_hyphen_values(true)` on acceptance; no Azami operations ran.

| Input | Default | Hyphen values enabled |
| --- | --- | --- |
| `--acceptance -dev` | UnknownArgument | Success: acceptance is `-dev` |
| `--acceptance --touching src` | InvalidValue | UnknownArgument after consuming `--touching` as acceptance |
| `--acceptance --touching` | InvalidValue | Success: acceptance is `--touching`, touching is absent |
| `--acceptance=-dev --touching src` | Success: both values correctly assigned | Same success |
| `--acceptance --help` | InvalidValue | Success: acceptance is `--help` |
| `--acceptance --unknown` | UnknownArgument | Success: acceptance is `--unknown` |
| `--acceptance '--long prose'` | UnknownArgument | Success: acceptance is `--long prose` |

The prototype completed successfully (14 parser cases; build/run exit 0). Enabling the flag fails the safety condition even when the omitted next option has no value. Keep the existing grammar and equals-syntax guidance for free text, including summaries and acceptance criteria. Do not add a custom argv preprocessor or option-name rejection list to make this flag appear safe. Numeric-only negative-value support cannot accept `-dev` and does not solve the prose case. This decision changes neither path/ID options nor server behavior.

### Minimal additive JSON

Add only the optional object `diagnostic`, with these fields:

| Field | JSON type | Inclusion and purpose |
| --- | --- | --- |
| `reason` | string enum | Required whenever diagnostic exists; distinguishes `missing_argument`, `unknown_argument`, `unknown_command`, `invalid_value`, `missing_local_credential`, `remote_credential_rejected`, `member_binding_rejected` without parsing localized prose. |
| `arguments` | nonempty array of strings | Present only for known offending or missing canonical argument names (such as `--run` or `--after`); no values, duplicates or guessed identities. Omit for credential/binding failures and unknown tokens. |
| `input_position` | positive integer | Present only for an unknown option/command whose argv position is known; one-based, excluding the executable. Identifies the rejected token without echoing it. Omit otherwise. |

`arguments` and `input_position` are mutually exclusive. Do not serialize nulls, empty arrays, or an empty diagnostic object. Omit diagnostic entirely for failures outside these supported categories or when safe classification is unavailable. For several missing options, list all known names in clap's order; for unknown input, diagnose the first rejected token. For a hyphen-leading value ambiguity, retain clap's failure category and identify the known value-taking option when clap reports a missing value; otherwise identify the unknown token position. The possible equals-syntax repair belongs in message.

No new expected-shape, suggestion, help, recovery or copied-message fields: explain those in existing `message` and put commands in existing `next_commands`. Existing optional cause/recovery fields keep their meanings and omission rules. Existing fields/types, code, exit and retry safety remain unchanged; message text and next-command ordering improve as specified. JSON message remains English regardless of terminal language.

Complete JSON examples (all other existing optional fields are absent for these cases):

```json
{
  "code": "invalid_arguments",
  "message": "Required arguments are missing: --run.",
  "retry_safe": false,
  "next_commands": ["azami status --help", "azami --help"],
  "exit_code": 2,
  "diagnostic": {"reason": "missing_argument", "arguments": ["--run"]}
}
```

```json
{
  "code": "invalid_arguments",
  "message": "Unknown argument at position 2. Did you mean --run?",
  "retry_safe": false,
  "next_commands": ["azami status --help", "azami --help"],
  "exit_code": 2,
  "diagnostic": {"reason": "unknown_argument", "input_position": 2}
}
```

Member rejection adds only `{"reason":"member_binding_rejected"}` to the
existing envelope and retains the existing Worker help. Local credential absence
uses `missing_local_credential`; server rejection uses `remote_credential_rejected`.
Neither contains argument names or positions.

### Preserve provenance at its owner

Distinguish absent local credentials before constructing the shared authentication failure; do not infer provenance from rendered text or make extra requests. Member rejections remain one opaque class: do not distinguish unknown Run from another Member, even in JSON.

### Ownership and ordering

Implement before the naming and identity prerequisites, as requested for this
candidate. Parser names and help come from clap metadata in `diagnostics.rs`;
localized prose uses placeholders, so renaming commands does not duplicate names.
The existing typed failure path owns credential provenance. The implemented
`define-cli-failures` base remains the contract; archive that base before this delta.
Identity discovery remains separate: this version never suggests `member current`.
When it ships, integrate its preferred static hint once through shared presentation,
without extra communication or actor-switch retries.

### Survey coverage

The survey is mapped to the currently available command tree. Each row represents the same case exercised in Japanese, English and JSON in version 0.0.2.

| Case | Observed category | Outcome after this change |
| --- | --- | --- |
| 1 | Status without Run | Fixed: name --run; status help |
| 2 | Misspelled status command | Fixed for status spelling mistakes: safe candidate and help |
| 3 | Misspelled Run option | Fixed: position, --run candidate, command help |
| 4 | Inbox without Member | Fixed while explicit --as-member remains required |
| 5 | Hyphen-leading acceptance value | Fixed: option identification and equals example |
| 6 | Nonnumeric after value | Fixed: --after and expected numeric shape |
| 7 | Negative after value | Fixed: --after and accepted range |
| 8 | Report read with zero page size and nonexistent Task | Zero remains valid; original run_actor_required is not diagnosed as a size error. Existing actor guidance remains; this proposal does not make the read succeed or reveal Assignment existence |
| 9 | Unusable report page token | Not fixed in this change; existing diagnostic remains |
| 10 | Member status against nonexistent Run | Opaque binding reason and existing Worker help; existence remains concealed |
| 11 | Status using another Member | Same opaque guidance as case 10 |
| 12 | Run panes without local Operator credentials | Fixed provenance wording; Operator terminal and configuration help |
| 13 | Member current unavailable in 0.0.2 | Not implemented here; discover-member-identity provides the command |
| 14 | Task wait unavailable in 0.0.2 | Not implemented here; wait-for-task-reports and naming prerequisites provide it |
| 15 | Status without Member or local Operator credential | Fixed provenance wording; Operator terminal and configuration help |

Examples use the available commands; member current and Task naming remain separate changes. Guidance never pastes user IDs into these examples.

### Current output and verification

The [CLI conventions](../../../docs/conventions/cli.md#repairing-invocation-and-credential-mistakes)
own complete current English, Japanese and JSON examples. Parser-only tests in
`apps/cli/src/diagnostics/tests.rs` exercise the actual available command tree,
including hyphen-leading text, numeric bounds, spelling candidates, JSON omission,
localization and sentinel redaction. Credential-store fixtures exercise local
absence, and disposable client tests exercise remote authentication rejection.

The shared client retains explicit remote rejection provenance rather than treating
every `AuthenticationFailed` as remote: that older variant also represents local
credential validation. Both variants preserve the same public code, exit, retry
safety and recovery classification. The Member rejection remains opaque.

### Member verification stages

Local observation distinguishes absent pane context, missing observation and a
changed binding. The Worker RPCs can also report unavailable observations for an
authorized seat, a changed observation for a matching preparation, or expiry of
a retained proof for the same seat. The client accepts fixed reason strings
paired with their existing Connect statuses. Unknown reasons, pruned proofs and
unknown or foreign seats use the existing opaque response. Terminal guidance
uses the selected language and JSON guidance uses English. Both put the
stage-specific command before the existing Worker help. The diagnostic object
contains only the reason, with no supplied values.

## Risks / Trade-offs

- Parser context can contain secrets → allowlist metadata and test sentinel values across all rendering paths, including logs.
- Shared error handling can broaden behavior accidentally → classify only definitive supported cases; retain generic fallback and existing unrelated diagnostics.
- Concurrent proposals change the same presentation path → reconcile the ownership exceptions before implementation and test hint deduplication.

## Migration Plan

Implement parser and authentication presentation through the shared typed presentation using the currently available commands. Integrate naming and identity separately when those commands ship. No ledger migration or persisted configuration rewrite is needed. Reverting the additive diagnostics restores earlier guidance without changing accepted operations or public classifications.

Future candidate: classify unusable report page tokens and explain first-page recovery in a separate change.

## Implementation verification

Executed on macOS for this candidate:

- Focused CLI/client tests: 112 passed, 1 existing ignored test. Added executable
  regression: passed for English/Japanese terminal output, JSON redaction and local
  credential absence for Run start, pane listing and status.
- Final `mise run check`: exit 0; formatting, Clippy, dependency boundaries,
  specification validation, 590 nextest tests passed, 31 skipped, and documentation
  tests passed. Skipped tests were not executed. Separate PostgreSQL-specific verification and
  a Linux run were not performed.
- Strict OpenSpec validation: 38 items passed. `git diff --check`: passed.

Intermediate runs caught old generic-error assertions, an absent trait import,
missing JSON test dependency, candidate-selection coverage, the enlarged error
variant, and executable expectations for position-sensitive JSON and the remote
error variant. These were corrected before the final passing workspace check.
The parse detail is boxed; suggestions preserve clap's candidate order rather than
selecting one candidate. Tests use parser-only or disposable fixtures; no running
service, Worker, Herdr, user configuration or live Run was changed.

The historical prototype above was not repeated as a separate experiment; its
required grammar cases are covered by the implementation regression tests.

### Typed repair examples

Only free-text summary, acceptance and cancellation-reason arguments receive the
hyphen-leading equals example. The message explicitly asks callers to replace
its placeholder with their actual text. IDs, paths, IP addresses and enumerated
values never receive that prose example. Enum repairs list public clap values;
other typed values point to the command help. Numeric hints verify fixed zero,
one and type-maximum bounds against the configured value parser, without retrying
the submitted invocation; restricted ranges that cannot be established fall back
to help. Optional-value scanning respects minimum/maximum arity, equals-only
syntax and subcommand precedence, so a missing optional value does not move the
reported unknown-token position.
