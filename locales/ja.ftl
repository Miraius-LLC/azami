cli-about = コーディングエージェントのフォーメーションを調整します。
worker-member-guidance = { $role } ロールの指示に従ってください。

cli-command-config = 共有設定を確認します。
cli-command-explain = 有効な公開設定とその出どころを表示します。
cli-command-server = 中央サーバーを起動します。
cli-command-worker = 登録済みの Worker を起動します。
cli-command-join = 標準入力から単回ペアリング資格情報を読み取り、この Worker を登録します。
cli-command-pairing = Operator として単回ペアリング資格情報を発行します。
cli-command-revoke = Operator として Worker の登録を失効させます。
cli-command-mcp = 標準入出力で MCP エンドポイントを提供します（予定）。
cli-command-migrate = サーバーのデータベース設定を使い、未適用の台帳マイグレーションを実行します。
cli-command-help = コマンドのヘルプを表示します。
cli-option-lang = 表示言語を指定します。このオプションは azami の直後に置いてください。
cli-option-config = この TOML ファイルからサーバー設定を読み込みます。
cli-option-worker-config = この TOML ファイルから Worker のデプロイ設定を読み込みます。
cli-option-listen = 設定済みの API 待ち受けアドレスを上書きします。
cli-option-bind-address = 設定済みのポートを維持したまま API のバインドアドレスを上書きします。
cli-option-check-ready = ループバックの準備状態を確認して終了します。
cli-option-help = ヘルプを表示します。
cli-option-version = バージョンを表示します。
cli-option-subcommand = ヘルプを表示するコマンド。
cli-command-assign = 範囲と受け入れ条件を指定して Member に作業を割り当てます。
cli-command-report = Assignment の進捗または結果を記録します。
cli-command-inbox = 届いた Assignment の通知を1ページ読み取ります。
cli-option-as-member = ローカルの Worker が検証する Member を指定します。
cli-option-member = Assignment を受け取る Member を指定します。
cli-option-summary = 作業内容を指定します。
cli-option-touching = 編集を許可するリポジトリ相対パスです。複数回指定できます。
cli-option-acceptance = 受け入れ条件を指定します。複数回指定できます。
cli-option-assignment = Assignment を ID で指定します。
cli-option-kind = 進捗または結果を選びます。本文は標準入力から読み取ります。
cli-option-after = 前のページが返したシーケンスの次から読み取ります。
cli-error-report-input = 空でない UTF-8 の報告本文を標準入力に渡してください。
cli-assigned = Assignment { $id } を記録しました（command { $command }）。
cli-reported = Report { $id } を記録しました（command { $command }）。
cli-inbox-more = 続きは --after={ $after } を指定してください。
cli-command-status = Run の現在の状態を表示します。
cli-command-run = Run を操作します。
cli-command-start = Run を初期配席とともに開始します。
cli-command-seat = Run に配席計画をまとめて適用します。
cli-command-end = 終了条件を満たした Run を終了します。
cli-option-formation = この TOML ファイルから Formation 定義を読み込みます。
cli-option-seats = 現在のペインの一意なラベルを完全一致で指定し、ロールにメンバーを配席します。追加する席ごとに指定します。
cli-option-vacate = ロールに配席されているメンバーの席を外します。外す席ごとに指定します。
cli-option-run = ID で Run を指定します。
cli-option-command-id = 呼び出し元が選んだコマンド ID を使います。終了結果を回収する際は元の ID を使ってください。
cli-heading-usage = 使い方
cli-heading-commands = コマンド
cli-heading-arguments = 引数
cli-heading-options = オプション
cli-example =
    使用例:
      azami --lang en server --help
      azami --lang ja server migrate --help

picker-new-run = { $formation }を開始
picker-active-run = { $formation } · { $time }
picker-unassigned = 未割り当て
picker-controls = ↑ ↓ ペインを選ぶ   ← → Role を選ぶ   Enter 確定   Esc 破棄

cli-option-json = コマンドの結果と診断を JSON で出力します。
cli-error-invalid-arguments = コマンドライン引数が無効です。
cli-error-invalid-migrate-arguments = migrate と --check-ready は同時に指定できません。
cli-error-server-failed = サーバーコマンドが失敗しました。ログを確認し、次のコマンドにも同じサーバー設定を使ってください。
cli-error-readiness-check-failed = 準備状態の確認に失敗しました。サーバーのログを確認してから再試行してください。
cli-error-readiness-starting = サーバーは起動中です。ログに Server listening が表示されてから、同じ設定で再試行してください。
cli-error-worker-not-implemented = Node Worker は未実装です。ADR 0007 (docs/adr/0007-phase-1-scope-and-central-server.md) を参照してください。
cli-error-worker-credential-store = Worker の資格ファイルと保存先を所有者だけがアクセスできる状態にするか、Worker を再登録してください。
cli-error-mcp-not-implemented = 標準入出力を使う MCP エンドポイントは未実装です。ADR 0002 (docs/adr/0002-layout-and-boundaries.md) を参照してください。
cli-error-output-failed = 結果を書き込めませんでした。再試行する前に、出力先とコマンドの実行結果を確認してください。
cli-error-check-failed = 検査は完了しましたが、不合格でした。
cli-error-timeout = 作業がタイムアウトしました。
cli-error-resource-exhausted = リソース不足のため、作業が中断されました。
cli-error-invalid-configuration = クライアント設定が無効です。
cli-error-client-deadline-exceeded = サーバー呼び出しが期限を超えました。
cli-error-client-unavailable = サーバーは一時的に利用できません。
cli-error-client-outcome-unknown = サーバーが操作を適用した可能性があります。記録された結果を確認してください。
cli-error-client-endpoint-rejected = サーバーの接続先が拒否されました。
cli-error-client-tls-failed = サーバーとの TLS 接続を検証できませんでした。
cli-error-client-authentication-failed = サーバーが Client または Worker の資格情報を拒否しました。
cli-error-client-worker-pairing-invalid = 新しい Worker のペアリング入力を使ってください。
cli-error-client-worker-pairing-expired = Worker のペアリング入力の期限が切れました。Operator に再発行を依頼してください。
cli-error-client-worker-pairing-revoked = Worker のペアリング入力は失効しています。Operator に再発行を依頼してください。
cli-error-client-worker-pairing-scope-mismatch = Worker 用に発行されたペアリング入力を使ってください。
cli-error-client-protocol-incompatible = サーバーとクライアントが互換性のあるプロトコルを選べませんでした。
cli-error-client-server-error-unknown = サーバーが未認識のエラーを返しました。
cli-error-client-member-credential-rejected = サーバーが Member token を拒否しました。Worker でセッションの結び付きを検証し、復旧してください。

cli-run-status = Run { $run }（{ $formation }）は { $ended ->
    [true] 終了済み
   *[false] 実行中
    }です。配席済みロール { $seats } 件、未完了の割り当て { $assignments } 件、台帳の連番 { $sequence }。
cli-run-started = Run { $run } を開始しました（コマンド { $command }）。
cli-run-seated = Run { $run } の配席を更新しました（コマンド { $command }）。
cli-error-formation-file = Formation の TOML ファイルを読み込めませんでした。
cli-error-invalid-seating-selection = 配席には現在のペインの一意なラベルを、席を外すには配席済みのロールを指定してください。
cli-error-run-write-outcome-unknown = サーバーがコマンド { $command } を記録した可能性があります。新たな書き込みの前に、案内された status コマンドで Run を確認してください。
cli-run-ended = Run { $run } を終了しました（コマンド ID: { $command }）。
cli-error-run-end-outcome-unknown = サーバーが Run を終了した可能性があります。結果を確認するには、元のコマンド ID で同じコマンドをもう一度実行してください。
cli-error-run-not-found = Run が見つかりません。Run ID とサーバーの接続先を確認してください。
cli-error-run-actor-required = この Run の操作を許可された資格情報を使用してください。
cli-error-run-ended = この Run はすでに終了しています。
cli-error-run-has-open-assignments = Run を終了する前に、未完了の Assignment に対処してください。
cli-error-ledger-command-conflict = このコマンド ID は別の操作で使用されています。新しい ID を選ぶ前に、元の操作を確認してください。
cli-error-ledger-event-kind-unavailable = サーバーはこの種類の Event をまだ記録できません。
cli-error-seating-plan-stale = 配席案を更新し、確認してから再送してください。
cli-error-seat-binding-changed = ペインの紐付けが変わりました。配席案を更新して確認してください。
cli-error-seat-identity-pending = エージェントのセッションがまだ報告されていません。対象のエージェントが起動していなければ、そのペインで起動してください。そこで一度やり取りを終えてから、配席を更新してください。
cli-error-target-session-ineligible = 有効なセッションがある対象を選び、配席案を確認してください。
cli-error-role-occupant-changed = Role の担当者が変わりました。配席案を更新して確認してください。
cli-error-seating-plan-conflict = 配席の変更が互いに競合しています。配席案を修正して確認してください。
cli-error-member-has-open-assignments = 席を空ける前に、Member の未完了の Assignment に対処してください。
cli-error-handover-set-changed = 引き継ぐ Assignment が変わりました。配席案を更新して確認してください。
cli-error-coordinator-role-required = 配席案では Coordinator Role に担当者を置いてください。
