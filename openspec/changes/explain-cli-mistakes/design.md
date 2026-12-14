# Design

## Context

See proposal.md for motivation. `apps/cli/src/lib.rs` discards clap parse errors when mapping them to `Failure::InvalidArguments`. `apps/cli/src/failure.rs` already owns public classification and output, including optional cause fields, but next_commands currently has one slot. `apps/cli/src/formation.rs` maps missing local Operator credentials to the same authentication failure as remote rejection.

## Goals / Non-Goals

Preserve the failure envelope and authority boundaries while making repair discoverable. Do not change accepted values, retry operations, add compatibility aliases, probe identity on rejection, or redesign authentication. No server or communication changes are included. No performance claim or latency experiment is involved.

## Decisions

### Typed safe details, not raw clap output

Retain clap error kind and safe context before mapping to the existing failure classification. Build a typed diagnostic from canonical command metadata and bounded, allowlisted shapes. Never print raw clap error text, argv values, arbitrary remote text or a reconstructed invocation. Canonical option names are safe; unknown tokens are identified using one-based argv positions excluding the executable. Missing options need no position. Use only suggestions already supplied by clap, filtered to canonical command/option names; do not implement a search, edit-distance calculation or alternative ranking. When clap has no safe suggestion, omit it and give help.

Put the nearest recognized command's help first for parser failures. Put `azami member current` first for definitive Operator authentication/actor rejection or Member binding rejection. Retain prior next commands after the preferred action, in their relative order, deduplicated. This intentionally changes ordering, not public classification or the array type. The equals example uses synthetic text and describes a possible fix: quoting alone does not make a separate hyphen-leading token an option value.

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
  "message": "Required option --run is missing.",
  "retry_safe": false,
  "next_commands": ["azami run status --help", "azami --help"],
  "exit_code": 2,
  "diagnostic": {"reason": "missing_argument", "arguments": ["--run"]}
}
```

```json
{
  "code": "invalid_arguments",
  "message": "Unknown option at argument 3. Did you mean --run?",
  "retry_safe": false,
  "next_commands": ["azami run status --help", "azami --help"],
  "exit_code": 2,
  "diagnostic": {"reason": "unknown_argument", "input_position": 3}
}
```

```json
{
  "code": "client_member_credential_rejected",
  "message": "The Member credential was rejected. Check your current seat with azami member current.",
  "retry_safe": false,
  "next_commands": ["azami member current", "azami worker --help"],
  "exit_code": 15,
  "diagnostic": {"reason": "member_binding_rejected"}
}
```

### Preserve provenance at its owner

Distinguish absent local credentials before constructing the shared authentication failure; do not infer provenance from rendered text or make extra requests. Member rejections remain one opaque class: do not distinguish unknown Run from another Member, even in JSON.

### Ownership and ordering

1. `rename-assignment-to-task` and `organize-cli-by-noun` own naming and land first. This proposal owns repair details, not aliases or noun grouping.
2. `define-cli-failures` owns the base capability; integrate/archive it before this additive cli-failures delta.
3. `discover-member-identity` owns `azami member current`, verification and the static Operator hint. This proposal owns provenance wording and static guidance for definitive Member binding rejection. Both use one deduplicating presentation path; no IPC or network during rendering.
4. Identity's scoped exceptions assign credential provenance wording and definitive Member diagnostic guidance here. Preserve those exceptions. This change also owns preferred next-command ordering; identity contributes its static Operator hint once. The identity proposal now also puts member current first and preserves the relative order of remaining commands, with the hint deduplicated.

### Survey coverage

Historical spellings below are described in words; target examples use the new command tree. Each row represents the same case exercised in Japanese, English and JSON in version 0.0.2.

| Case | Observed category | Outcome after this change |
| --- | --- | --- |
| 1 | Status without Run | Fixed: name --run; run status help |
| 2 | Misspelled status command | Fixed for canonical run status spelling mistakes: safe candidate and help |
| 3 | Misspelled Run option | Fixed: position, --run candidate, command help |
| 4 | Inbox without Member | Fixed while explicit --as-member remains required |
| 5 | Hyphen-leading acceptance value | Fixed: option identification and equals example |
| 6 | Nonnumeric after value | Fixed: --after and expected numeric shape |
| 7 | Negative after value | Fixed: --after and accepted range |
| 8 | Report read with zero page size and nonexistent Task | Zero remains valid; original run_actor_required is not diagnosed as a size error. Identity's Operator hint improves navigation; this proposal does not make the read succeed or reveal Task existence |
| 9 | Unusable report page token | Not fixed in this change; existing diagnostic remains |
| 10 | Member status against nonexistent Run | Fixed guidance only: member current; existence remains concealed |
| 11 | Status using another Member | Same opaque guidance as case 10 |
| 12 | Run panes without local Operator credentials | Fixed provenance wording; identity supplies member current |
| 13 | Member current unavailable in 0.0.2 | Not implemented here; discover-member-identity provides the command |
| 14 | Task wait unavailable in 0.0.2 | Not implemented here; wait-for-task-reports and naming prerequisites provide it |
| 15 | Status without Member or local Operator credential | Fixed provenance wording; identity supplies member current |

Examples use `azami task reports`, `azami run status`, `azami member current`, and `azami report --task` where a report selects a Task. Guidance never pastes user IDs into these examples.

### Complete terminal examples

The Japanese blocks below are intentional localized product text. Each block is the complete stderr report for that case; existing exit codes remain unchanged. Positions exclude the executable. Candidate examples apply only when clap supplies that canonical candidate; otherwise omit the candidate sentence. No submitted values or identifiers appear. The Member example is identical for unknown Run and mismatched Member outcomes. The actor-rejection example retains its existing classification and only prioritizes the identity hint; it adds no diagnostic reason beyond the scoped categories.

#### Missing required option

English:

```text
invalid_arguments: Required option --run is missing.
retry_safe: false
next: azami run status --help
next: azami --help
```

Japanese:

```text
invalid_arguments: 必須の指定 --run がありません。
retry_safe: false
next: azami run status --help
next: azami --help
```

#### Unknown option with a clap suggestion

English:

```text
invalid_arguments: Unknown option at argument 3. Did you mean --run?
retry_safe: false
next: azami run status --help
next: azami --help
```

Japanese:

```text
invalid_arguments: 引数3の指定を認識できません。候補: --run。
retry_safe: false
next: azami run status --help
next: azami --help
```

#### Unknown command with a clap suggestion

English:

```text
invalid_arguments: Unknown command at argument 2. Did you mean status?
retry_safe: false
next: azami run --help
next: azami --help
```

Japanese:

```text
invalid_arguments: 引数2のコマンドを認識できません。候補: status。
retry_safe: false
next: azami run --help
next: azami --help
```

#### Invalid numeric value

English:

```text
invalid_arguments: Option --after requires a non-negative integer.
retry_safe: false
next: azami inbox --help
next: azami --help
```

Japanese:

```text
invalid_arguments: --after には0以上の整数を指定してください。
retry_safe: false
next: azami inbox --help
next: azami --help
```

#### Possible hyphen-leading value

English:

```text
invalid_arguments: Option --acceptance requires a value. If your value begins with a hyphen, use equals syntax, for example --acceptance='--example' (example text only).
retry_safe: false
next: azami task create --help
next: azami --help
```

Japanese:

```text
invalid_arguments: --acceptance の値が必要です。値がハイフンで始まる場合は、--acceptance='--example' のように = で渡してください（例示用の値です）。
retry_safe: false
next: azami task create --help
next: azami --help
```

#### Local Operator credential absent

English:

```text
client_authentication_failed: No local Operator credential is configured. Check your current seat with azami member current; for Operator setup, see configuration help.
retry_safe: false
next: azami member current
next: azami config explain
```

Japanese:

```text
client_authentication_failed: 手元にOperatorの資格情報が設定されていません。azami member current で自分の席を確認してください。Operatorの設定は設定ヘルプを参照してください。
retry_safe: false
next: azami member current
next: azami config explain
```

#### Operator credential rejected remotely

English:

```text
client_authentication_failed: The server rejected the Operator credential. Check your current seat with azami member current; for Operator setup, see configuration help.
retry_safe: false
next: azami member current
next: azami config explain
```

Japanese:

```text
client_authentication_failed: サーバーがOperatorの資格情報を拒否しました。azami member current で自分の席を確認してください。Operatorの設定は設定ヘルプを参照してください。
retry_safe: false
next: azami member current
next: azami config explain
```

#### Opaque Member rejection

English:

```text
client_member_credential_rejected: The Member credential was rejected. Check your current seat with azami member current.
retry_safe: false
next: azami member current
next: azami worker --help
```

Japanese:

```text
client_member_credential_rejected: Memberの資格情報が拒否されました。azami member current で自分の席を確認してください。
retry_safe: false
next: azami member current
next: azami worker --help
```

#### Definitive actor rejection

English:

```text
run_actor_required: This operation requires an authorized Run actor. Check your current seat with azami member current.
retry_safe: false
next: azami member current
next: azami config explain
```

Japanese:

```text
run_actor_required: この操作にはRunで認められた実行主体が必要です。azami member current で自分の席を確認してください。
retry_safe: false
next: azami member current
next: azami config explain
```

## Risks / Trade-offs

- Parser context can contain secrets → allowlist metadata and test sentinel values across all rendering paths, including logs.
- Shared error handling can broaden behavior accidentally → classify only definitive supported cases; retain generic fallback and existing unrelated diagnostics.
- Concurrent proposals change the same presentation path → reconcile the ownership exceptions before implementation and test hint deduplication.

## Migration Plan

Land prerequisites and reconcile identity text, then implement independently verifiable parser and authentication presentation slices through the shared typed presentation. No ledger migration or persisted configuration rewrite is needed. Reverting the additive diagnostics restores earlier guidance without changing accepted operations or public classifications.

Future candidate: classify unusable report page tokens and explain first-page recovery in a separate change.
