cli-about = コーディングエージェントのフォーメーションを調整します。
worker-member-guidance = { $role } ロールの指示に従ってください。

cli-command-server = 中央サーバーを起動します。
cli-command-worker = ノードの Worker を起動します（予定）。
cli-command-mcp = 標準入出力で MCP エンドポイントを提供します（予定）。
cli-command-migrate = サーバーのデータベース設定を使い、未適用の台帳マイグレーションを実行します。
cli-command-help = コマンドのヘルプを表示します。
cli-option-lang = 表示言語を指定します。このオプションは azami の直後に置いてください。
cli-option-config = この TOML ファイルからサーバー設定を読み込みます。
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
