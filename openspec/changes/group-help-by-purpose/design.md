# Design

## Stage 1 contract and scope

The [authoritative command table](../archive/2026-12-24-rename-run-to-team/design.md#stage-1-authoritative-command-table)
is the sole syntax/default/authority contract. This document owns presentation,
not a competing command table. It supersedes this change's previous root sketches.
The Stage 1 table inspected at df35d76 replaces self/current with member show,
inbox with task list, report with task write, reports with task read, and the
old team lifecycle verbs with create/show/close. Member add/delete/move own
membership. There is no member coordinator verb: coordinator is a target of
member show. Only the explicitly authorized hidden plurals and ls aliases exist;
removed commands have no compatibility routing or special redirects.

This task changes planning artifacts and canonical skills plus matching drafts
only. Rust and locales belong to the CLI implementation owner and are not edited.
The text below is proposed catalog copy for that owner, not shipped output.
Stage 2 names, titles, rename commands, messages and cross-Team contact stay out
of Stage 1 help, examples, completion and next commands. Member show coordinator
is a same-Team authorized read, not a cross-Team directory or a send operation.

## Help levels and the final agent section

`-h` gives the short canonical object/verb list and essential navigation.
`--help` gives descriptions, argument/default/authority guidance, two-line
options and reference locations. `azami help OBJECT` equals OBJECT --help;
OBJECT -h is short. A bare object remains a usage error, not a default read.
Both forms are local, work without credentials and preserve JSON help-text
behavior. Do not run discovery or resolve configuration just to render help.

Root object order is team, member, task, pane, skills. Human preparation is one
line, azami help setup. Skills maintenance and team abandon-input are explained
in the human topic and their object help; the latter is Operator-only recovery.
The detailed inventory follows the canonical tree, with these root omissions
explicitly checked. Help and completion display singular names and list only,
never the hidden plurals or ls aliases, even when invoked through those aliases.

The last section in both root forms is “For agents” / “エージェントの方へ”. It
identifies the next command for each role and unknown seats, and says already
loaded skills need not be reread. No footer or examples follow that section.
Object help retains relevant argument/verb guidance and the same final section.

### Short root (-h): English proposed copy

```text
azami <object> <verb>

team    Team       create, show, list, close
member  Members    show, list, add, delete, move
task    Work       create, list, write, read, wait, close, cancel
pane    Windows    list
skills  Guidance   read, show

Human setup and maintenance: azami help setup
Detailed help: azami --help
Version: -v, --version

For agents
  Coordinator: azami skills read coordinator
  Member: azami skills read member
  Seat unknown: azami member show
  Already loaded the relevant skill? You do not need to read it again.
```

### Short root (-h): Japanese proposed copy

```text
azami <物> <動詞>

team    チーム   create, show, list, close
member  メンバー show, list, add, delete, move
task    仕事     create, list, write, read, wait, close, cancel
pane    窓       list
skills  案内     read, show

人が入れる・整えるとき: azami help setup
詳しいヘルプ: azami --help
版: -v, --version

エージェントの方へ
  コーディネーター: azami skills read coordinator
  メンバー: azami skills read member
  席が分からないとき: azami member show
  対応するskillを読み込み済みなら、読み直す必要はありません。
```

### Detailed root (--help): English proposed copy

```text
azami <object> <verb>

team    Team       create, show, list, close
member  Members    show, list, add, delete, move
task    Work       create, list, write, read, wait, close, cancel
pane    Windows    list
skills  Guidance   read, show

Use azami <object> --help for verb descriptions, targets and defaults.
Human setup and maintenance: azami help setup

Task reports
  task write requires --kind progress or --kind result; the body comes from stdin.
  Questions/blockers use progress. task wait defaults to Results; add --progress.
  task read reads report bodies. task list reads your requests, allowed paths, acceptance and cancellations.
Work missing?
  Check task list → member show → team show for unread work, the seat and cancellation.
  If a check is blocked, ask the coordinator; do not seek Operator credentials.
  If delivery remains unclear, ask a human for worker status (help setup if unavailable).

Options
  -h
      Show the short help for this command.
  --help
      Show detailed help for this command.
  -v, --version
      Show the build version. Use at the root, immediately after azami.
  --lang <LANGUAGE>
      Select display language. Only immediately after azami: azami --lang ja task --help.
  --json
      Use JSON for results/diagnostics. Available at the root or after subcommands;
      help stays text. Target selectors belong only to commands that accept them.

References
  Configuration: $XDG_CONFIG_HOME/azami/config.toml (absolute XDG path), otherwise
      $HOME/.config/azami/config.toml; system: /etc/azami/config.toml. See docs/configuration.md.
  Worker logs: azami worker status shows the platform's log command;
      macOS: ~/Library/Application Support/azami/org.azami.worker; Linux: user journal.
  Environment variables: docs/configuration.md and the shared-config key registry;
      use azami config show for effective public settings and sources. Never print tokens.

For agents
  Coordinator: azami skills read coordinator
  Member: azami skills read member
  Seat unknown: azami member show
  Already loaded the relevant skill? You do not need to read it again.
```

### Detailed root (--help): Japanese proposed copy

```text
azami <物> <動詞>

team    チーム   create, show, list, close
member  メンバー show, list, add, delete, move
task    仕事     create, list, write, read, wait, close, cancel
pane    窓       list
skills  案内     read, show

動詞の説明、対象、省略時の動き: azami <物> --help
人が入れる・整えるとき: azami help setup

仕事の報告
  task write は --kind progress または --kind result が必須。本文は標準入力。
  質問・行き詰まりはprogress。task waitの既定はResultのみ。途中報告には --progress。
  task readで報告の本文、task listで自分に届いた仕事と取り消しを読む。
仕事が見当たらないとき
  task list → member show → team showで未読、席、取り消しを確認。
  確認できなければコーディネーターに相談し、Operatorの資格情報は探さない。
  配送がまだ不明なら、人にworker status（未対応ならhelp setup）の確認を頼む。

オプション
  -h
      このコマンドの短い一覧を表示する。
  --help
      このコマンドの詳しい説明を表示する。
  -v, --version
      buildの版を表示する。ルートで、azamiの直後に指定する。
  --lang <LANGUAGE>
      表示言語。azamiの直後だけで使える。例: azami --lang ja task --help。
  --json
      結果・診断をJSONにする。ルートでもサブコマンドの後でも使える。
      helpは文字のまま。対象の指定は対応するコマンドだけで使える。

参照先
  設定: 絶対パスの$XDG_CONFIG_HOME/azami/config.toml、未設定なら
      $HOME/.config/azami/config.toml。システム: /etc/azami/config.toml。docs/configuration.md参照。
  Workerのlog: azami worker statusがOSに合う参照コマンドを表示。
      macOS: ~/Library/Application Support/azami/org.azami.worker。Linux: ユーザーjournal。
  環境変数: docs/configuration.mdとshared-configのkey registry。
      有効な公開設定と出所はazami config showで確認。tokenは表示しない。

エージェントの方へ
  コーディネーター: azami skills read coordinator
  メンバー: azami skills read member
  席が分からないとき: azami member show
  対応するskillを読み込み済みなら、読み直す必要はありません。
```

## Object and option guidance

All command tokens above are intended Stage 1 forms, not aliases. -V is rejected;
-v and --version are equivalent. The version short-flag decision is a presentation
contract to coordinate with the parser owner. Do not add -v as verbosity.
Options are rendered on two logical lines: spelling/value name, then an indented
explanation including placement or command scope where useful. Requiredness,
allowed values and defaults still come from clap. Keep short versus long rendering
within clap's existing short/long help metadata and templates, not raw-argv matching
or independently maintained parser syntax. Narrow terminals may wrap descriptions.

Object help must explain these distinctions using the canonical table:
- member show without selectors lists verified own seats, including zero/multiple;
  --member selects the target, not the actor. coordinator is a symbolic target.
- task list is incoming assigned work plus cancellation notices, not authored work
  or another person's queue. Follow scoped pagination with explicit --team.
- task write/read may omit a Task only for one currently held open Task in one
  verified context; never choose the latest. Coordinators read others' reports by
  explicit Task. task wait may omit IDs from the current coordinator seat to wait
  for all readable open Tasks. task close/cancel require explicit Tasks.
- Team and Member selectors are immutable IDs in Stage 1, not future names.
  Writes require one verified seat; multiple seats in one Team require the intended
  pane, not an actor flag. --operator is explicit and never an agent fallback.
- member add fills vacant Roles, delete removes seats without erasing history,
  move preserves Member/session identity. No unfinished Task transfer is implied.
- team close and abandon-input require explicit Team targets;
  team list and pane list do not accept --team as an authority pseudo-filter.

No absent receipt proves failed delivery. End diagnosis when evidence explains
missing work; do not recommend service changes from silence. References above are
static documented locations, not inspected user paths or environment values.
Use the built platform tree for status availability. The shared-config registry
reference is openspec/changes/add-shared-config/keys.md; Worker log ownership is
in docs/worker-service.md and docs/worker-service-linux.md. Unsupported platforms
use help setup without fabricating a log path.

## Evaluation and delivery boundaries

Independent scenario authors freeze fact-based acceptable answers before seeing
candidate help. Do not reward fewer choices or confident unsupported answers.
Compare matching Stage 1 command availability, retaining justified uncertainty
and subgroup disagreements. The coordinator runs fresh-agent evaluation later;
no improvement is claimed here. Implementers verify both help lengths/languages,
canonical alias visibility, option placement, invalid removed forms, offline/JSON
behavior, skills word budgets and parser/display/install equality using temporary
HOME only. No live services are required.

## Historical context (superseded naming, retained evidence)

### Observed facts at the original planning base

Inspected checkout `6beb0aa` equals the locally recorded `origin/develop` (0/0
unique commits). Local `develop` is 80 commits behind that ref; no sync or
merge is needed for this worktree. No network fetch was performed.
`apps/cli/src/help.rs:8` builds `Cli::command()`, recursively localizes it,
and uses a custom root template; `:48` partitions visible commands using
`display_order` into Commands and Advanced. Subcommand syntax and options
come from clap. `docs/conventions/cli.md:11` makes that tree authoritative.
ADR 0009 separates setup presentation from operational command structure.
`skills read` already provides role guidance; adding another guide operation
would overlap it (`docs/architecture/agent-and-shell-integration.md:202`).

The supplied `.help-trial-input/B.txt`, `Q.txt`, `A.txt` and `results.md` are
local inputs, not independently reproduced results. The summary reports six
fresh agents, with 36 answers per condition on situations 1–12: correct choices
35/36 versus 36/36; a second candidate named 20/36 versus 15/36. For waiting
and report reading, inbox was a rival in 6/6 A responses and 0/6 B responses.
The reported model strata differ: Haiku 12/24 to 4/24 second candidates,
Sonnet 8/12 to 11/12. Neither presentation answered missing work after reboot
reliably. These figures describe the supplied summary, not new measurements.
The draft author wrote the situations; A contained 98 lines and B 25, and
situation 8 used different expected commands. Individual responses and timing
are not available here. No statistically reliable improvement is established.

### Earlier review decision and unfinished implementation

The owner rejected situation grouping and requested object grouping aligned
with ADR 0009. This is a direction decision, not a measured usability result.
The updated input checkout includes run seat --add (06c2946) and the reviewed
previous design (6152301). The subsequent owner decision approves task report,
member inbox and removal of their old root forms without compatibility aliases.

Implementation of the previous design was cancelled. WIP commit 91cc5e3
preserves its code and documentation without treating it as shippable.
Before stopping: cargo build -p azami --locked passed; CLI library tests
finished with 108 passing and 2 failures (duplicate clap help command during
topic parsing; bundled help setup rejected by the parser test). An earlier
catalog check failed after cli-example was removed and its required-key list
was subsequently updated. Snapshot fixtures are empty placeholders; executable
integration tests and the workspace check were not run. Do not take the WIP
ADR wording, rendered output or unchecked tasks as the revised contract.

