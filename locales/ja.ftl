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
