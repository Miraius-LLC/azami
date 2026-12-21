cli-about = コーディングエージェントのフォーメーションを調整します。
worker-member-guidance = { $role } ロールの指示に従ってください。
worker-task-delivery =
    Task { $task }{ $scope }
    報告（標準入力）: { $command }
    作業範囲と受け入れ条件: { $task_list } --json
    途中の報告は result を progress に替え、進められる作業は同じターンで続けてください。
    すべての受け入れ条件を満たしたら Result を送ってください。
    合図や返事がないと進められないとき、または Result を送ったときは、ターンを終えてください。合図、返事、次の Task は sleep や見回りをせず、届くのを待ってください。

cli-command-config = 共有設定を確認します。
cli-command-explain = 有効な公開設定とその出どころを表示します。
    対象はローカルの CLI 設定とリポジトリポリシーです。Worker や Member のプロバイダーソケットを調べるには、AZAMI_WORKER_PROVIDER_SOCKET と Worker のデプロイ設定ファイルを確認してください。ソケットの探索順は設定ガイドを参照してください。
    ユーザーまたはシステムの設定で client.unary_deadline_ms を指定すると、unary 呼び出しの期限を変更できます。既定は再送可能な呼び出しが 30 秒、それ以外が 10 秒です。
cli-command-server = 中央サーバーを起動します。
cli-command-worker = 登録済みの Worker を起動します。
cli-command-join =
    コード承認: 承認コードに対応する HTTPS サーバーには、端末で azami worker join SERVER --code を実行し、登録を承認できる Operator に承認を依頼してください。JSON モードは使用できません。既存の登録を置き換えるには --replace が必要です。

    従来のペアリング: 一度だけ使える登録用の文字列（ペアリング入力）を標準入力で渡します。端末での入力は表示せず、パイプやファイルでは最初の行を読みます。JSON モードでは入力案内を表示しません。既存の登録の置き換えは端末で確認するか、--replace を付けてください。
cli-command-pairing = Operator として Worker のペアリング入力を発行します。標準入力から Client トークンを読み、端末の標準出力に Node ID とペアリング入力を見出し付きで表示し、標準エラー出力に次の join コマンドを示します。
cli-command-revoke = Operator として Worker の登録を失効させます。
cli-command-trust-export = サーバーの CA 証明書と HTTPS オリジン（方式、ホスト名、ポート）を書き出します。
cli-option-trust-export-origin = Worker と Operator が使う HTTPS オリジン（例: https://server.example.com:7420）。ホスト名と既定以外のポートまで指定し、パスは付けないでください。
cli-command-trust-import = 信頼できる書き出しファイルから CA 証明書とサーバーの HTTPS オリジン（方式、ホスト名、ポート）を取り込みます。
cli-option-trust-import-file = サーバー管理者から受け取った信頼情報のファイル。
cli-command-recover = 保存済みの Worker 資格情報を確認し、サーバーのアドレスを復元します。
cli-option-recover-origin = Worker の資格情報を保存した元のサーバーのアドレス。方式、ホスト名、既定以外のポートまで指定し、パスは付けないでください。
cli-command-migrate = サーバーのデータベース設定を使い、未適用の台帳マイグレーションを実行します。
cli-command-server-admin = このサーバーを専用のローカルソケットから管理します。
cli-command-server-admin-approve = 確認した端末からの登録内容を確認し、承認します。
cli-command-server-admin-client-status = 登録済みのクライアントの現在の状態を読み取ります。
cli-command-server-admin-revoke-client = このサーバーに登録されたクライアントの資格情報を失効させます。
cli-command-server-admin-revoke-worker = このサーバーに登録された Worker の Node を失効させます。
cli-command-server-admin-cancel = 承認待ちまたは承認済みの登録の試行を取り消します。
cli-command-server-admin-reset = バックアップから復旧中のサーバーで、登録情報を初期化します。
cli-command-install = ローカルのエージェント連携をインストールします。
cli-command-uninstall = ローカルのエージェント連携をアンインストールします。
cli-command-uninstall-hooks = Claude Code と Codex から Azami の受領フックを削除します。
cli-command-hooks = ローカルのエージェント受領フックを管理します。
cli-command-help = コマンドのヘルプを表示します。
cli-option-lang = 表示言語を指定します。このオプションは azami の直後に置いてください。
cli-option-config = この TOML ファイルからサーバー設定を読み込みます。
cli-option-worker-config = この TOML ファイルから Worker のデプロイ設定を読み込みます。
cli-option-listen = 設定済みの API 待ち受けアドレスを上書きします。
cli-option-bind-address = 設定済みのポートを維持したまま API のバインドアドレスを上書きします。
cli-option-help = ヘルプを表示します。
cli-option-version = バージョンを表示します。
cli-option-subcommand = ヘルプを表示するコマンド。
cli-command-task = Member に作業を割り当て、Report を読み、Task を閉じます。取り消しもできます。
cli-command-report = Task の進捗または結果を記録します。
cli-command-close = 結果を受理して Task を閉じます。
cli-command-cancel = Task を取り消し、通知を登録します。ツールの停止や即時の確認を保証しません。
cli-command-reports = Task の報告を 1 ページ読み取ります。
cli-option-page-token = 前のページが返したトークンで続きを読み取ります。
cli-option-page-size = 1ページの報告の最大件数。0 はサーバーの既定値です。
cli-option-team-page-size = 1ページの件数（1〜100、既定値50）。
cli-task-reports-empty = 報告は記録されていません。
cli-task-report-kind-progress = 進捗
cli-task-report-kind-result = 結果
cli-task-report-kind-unknown = 不明な種類
cli-task-report-no-body = 報告本文を取得できません。
cli-task-reports-more = 続きは --page-token={ $token } を指定してください。
cli-option-close-command-id = コマンド ID を指定します。例は --command-id close-review-1 です。{ -cli-command-id-recovery }
cli-task-closed = Task { $id } を閉じました（command { $command }）。
cli-option-cancel-command-id = コマンド ID を指定します。{ -cli-command-id-recovery }
cli-option-cancel-reason = Task を取り消す理由を記録します。
cli-task-cancellation = Task { $id } は取り消されました。理由は「{ $reason }」です。
cli-task-canceled = Task { $id } を取り消しました（command { $command }）。
cli-error-ledger-contains-secret = 台帳へ書き込む前に入力から認証情報を取り除いてください。
cli-error-task-already-closed = この Task はすでに閉じられています。
cli-error-task-not-found = 選択した Team にこの Task が見つかりません。
cli-error-task-id-prefix-required = Task ID には task: の前置きが必要です。例は task:example です。
cli-error-task-result-required = coordinator がこの Task を閉じるには、担当 Member が結果を記録する必要があります。
cli-option-as-member = ローカルの Worker が検証する Member を指定します。
cli-option-member = 対象の Member を選びます。実行する席の指定ではありません。
cli-option-summary = 依頼を受け取る Member が行う作業を説明します。
cli-option-touching = 編集を許可するリポジトリ相対パスです。複数回指定できます。
cli-option-acceptance = 結果を受け入れるための条件を示します。条件ごとに --acceptance を指定します。
cli-option-task = Task を ID で指定します。
cli-option-task-reference = 完全な Task ID または16進8桁で Task を指定します。
cli-option-kind = 進捗または結果を選びます。本文は標準入力から読み取ります。
cli-option-task-wait-after = 通常の待機と --progress のどちらでも next_cursor から続けます。Task を省いた待機では、受け取り済みの Result も飛ばします。
cli-option-task-wait-timeout = 待機全体の期限を秒で指定します。取り消された Task に Report がなければ、期限切れになることがあります。
cli-option-task-wait-progress = 未確認の Progress があれば、その時点で返ります。Task の完了は別に確認してください。
cli-option-task-read-history = Report の履歴を台帳の記録順に読みます。
cli-option-worker-join-code = 承認コードを使って Worker を登録します。
cli-option-after = 前のページが返したシーケンスの次から読み取ります。
cli-option-task-list-after = 同じ席の前のページが返したカーソルで続きを読む。
cli-option-task-list-all = 終了済み・取り消し済みの Task と、取り消しや配送の履歴を表示します。
cli-error-hook-install-failed = Claude Code または Codex のフック設定を安全に更新できませんでした。
cli-error-hook-install-partial = Claude Code のフックは設定済みです。Codex のフックはインストールできませんでした。
cli-error-hook-uninstall-failed = Azami の受領フックを安全に削除できませんでした。
cli-error-hook-uninstall-partial = Claude Code の受領フックは削除されました。Codex の受領フックは削除できませんでした。
cli-error-hook-json = { $provider } が正しい JSON ではありません（{ $line } 行、{ $column } 列）。設定を直してから hooks コマンドを再実行してください。
cli-error-hook-structure = { $provider } のフック設定が無効か曖昧です。再試行する前にフックの項目を確認してください。
cli-error-hook-permission = { $provider } にアクセスする権限がありません。設定ファイルとディレクトリの権限を確認してください。
cli-error-hook-read = { $provider } を読み込めませんでした。読み取り可能な通常ファイルであることを確認してください。
cli-error-hook-write = { $provider } に書き込めませんでした。再試行する前に設定ディレクトリを確認してください。
cli-error-hook-locked = 別のプロセスが { $provider } のロックを保持しています。編集が終わってから再試行してください。
cli-error-hook-changed = 編集中に { $provider } が変わりました。再試行する前に現在の設定を確認してください。
cli-error-hook-settings-conflict = フックの設定が変更されたか、別の処理が更新中です。更新が終わってからやり直してください。
cli-error-hook-settings-conflict-partial = Claude Code の設定は更新済みです。
cli-warning-unverified-legacy-receipt-hook = { $path } にある、出所を確認できない旧形式の受領フックを保持しました。Azami のフックであれば、元の Azami の実行ファイルでこのコマンドを実行するか、設定を確認してから手動で削除してください。
cli-error-report-input = 標準入力の報告本文が空か、空白だけです。空でない UTF-8 の本文を渡してください。
cli-error-report-input-unreadable = 標準入力から報告本文を読み取れませんでした。入力元のファイルやパイプを読み取れるか確認し、報告を送り直してください。
cli-error-report-input-encoding = 標準入力の報告本文が正しい UTF-8 ではありません。UTF-8 に変換して報告を送り直してください。
cli-assigned = Task { $id } を記録しました（command { $command }）。
cli-task-create-queued = Worker のキューに配送を登録しました。Receipt は Team の状態で確認してください。
cli-task-create-deferred = Task はまだ届いていません。{ cli-delivery-reason }。
cli-task-create-worker-ended = 配送は未確認です。予約した Worker の接続が終了しました。
cli-task-create-deferral-unconfirmed = 配送は未確認です。{ cli-delivery-reason }。Server は延期の記録を確認できませんでした。
cli-task-create-reoffer-unconfirmed = 配送は未確認です。Server は記録済み Task の再提示予約を確認できませんでした。
cli-task-create-not-confirmed = この応答では配送を確認できません。Team の状態で最新の記録を確認してください。
cli-task-create-retry-guidance = 再試行の前に、既存の Task を確認してください。同じ Command ID と入力はこの Task を指し、条件を満たす配送は再提示されることがあります。
cli-reported = Report { $id } を記録しました（command { $command }）。
cli-inbox-more = 続きは { $command } で読めます。
cli-task-list-open = 未完了
cli-task-list-result = 結果提出済み
cli-task-list-closed = 終了済み
cli-task-list-canceled = 取り消し済み
cli-task-list-empty = 未完了の Task はありません。
cli-task-list-continuation-empty = この続きに、未完了の Task はありません。最初から見るには --after を外してください。
cli-task-list-history = 終了済み・取り消し済みの Task も表示するには --all を付けてください。
cli-inbox-allowed-paths = 作業可能なパス:
cli-inbox-acceptance = 受け入れ条件:
cli-command-status = Team の現在の状態を表示します。
cli-command-abandon-input = 結果が不明な Delivery の入力を記録します。入力の予約期限と猶予期間の満了後に実行できます。
cli-option-delivery = Delivery の ID または 8 桁の短い参照を指定します。
cli-option-reason = 入力の結果が不明なままである理由を記録します。
cli-option-abandon-input-command-id = コマンド ID を指定します。
cli-delivery-input-abandoned = Delivery { $id } の入力結果を不明として記録しました（command { $command }）。
cli-next-delivery-input-retry-in = あと約 { $seconds } 秒待って、同じコマンドを再実行してください。
cli-receipt-stage = { $stage ->
    [sent] 送信
    [received] 受領
    [turn_started] ターン開始
   *[other] 不明な段階
    }
cli-receipt-source = { $source ->
    [server] Server
    [worker] Worker
    [agent_hook] エージェントフック
   *[other] 不明な記録元
    }
cli-delivery-receipt = Delivery { $delivery } の Receipt { $event } は { cli-receipt-stage }（{ cli-receipt-source }）です。
cli-status-late-receipt = Delivery { $delivery } の Receipt { $event } は Team 終了後に記録されました。{ cli-receipt-stage }（{ cli-receipt-source }）。
cli-delivery-reason = { $reason ->
    [input_outcome_unknown] 入力結果が不明です
    [invalid_identity] 元の配送を識別する情報が正しくありません
    [unsupported_runtime] このエージェントには直接入力できません
    [native_route_unavailable] エージェントに一時的に直接入力できません
    [checking_native_route] 入力を送る前にエージェントが受け取れるか確認しています
    [task_or_destination_changed] Task または届け先の状態が変わり、自動復旧できません
    [non_submission_unproven] 未入力を証明できていません
    [awaiting_handoff] 引き渡しの証拠を待っています
    [receipt_recorded] 一致する引き渡しの証拠を記録しました
    [recovery_unavailable] 必要な Worker または Ledger reader の対応がありません
    [handoff_outcome_unknown] 引き渡し結果が不明です
    [worker_unavailable] Worker を利用できません
    [worker_offline] 届け先の Worker が接続していません
    [worker_maintenance] Worker はメンテナンスのため配送受付を一時停止しています
    [worker_incompatible] 接続中の Worker が配送に対応していません
    [native_executable_missing] Worker の PATH で Codex 実行ファイルを見つけられません
    [native_agent_unsupported] 届け先のエージェントは直接入力に対応していません
    [codex_thread_missing] Worker の Codex の保存先に窓のセッションが見つかりません
    [native_socket_missing] 届け先の会話に入力用のソケットがありません
    [binding_changed] 席に割り当てたエージェントの会話が変わりました
    [awaiting_first_turn] 席あり・会話の開始待ち
    [no_eligible_native_route] 届け先の会話に安全に入力できません
    [observation_unavailable] ペインの観測を取得できません
    [payload_too_large] 組み立てたメッセージが Codex キューの上限を超えています
    [worker_at_capacity] Worker の配送キューが満杯です
    [operator_reported_unknown_outcome] Operator が入力結果を不明として記録しました
    [coordinator_reported_unknown_outcome] コーディネーターが不明な入力結果を記録しました
    [unspecified] 入力結果を不明として記録しました
   *[other] 理由は不明です
    }
cli-delivery-route = { $route ->
    [session_queue] セッションキュー
    [session_socket] セッションソケット
   *[other] 不明な経路
    }
cli-delivery-non-submission-reason = { $reason ->
    [deadline_expired] 入力期限が切れました
    [session_mismatch] セッションが一致しませんでした
    [rejected_before_input] エージェントに入力を送る前に処理が失敗しました
    [unavailable] 経路を利用できませんでした
   *[other] 理由は不明です
    }
cli-delivery-pending = Task { $assignment } の Delivery { $delivery } は、{ cli-delivery-reason }。
cli-delivery-pending-guidance =
    対象が Claude Code のペインなら、保留中に元のメッセージ1件だけを承認してください。メッセージが見当たらなければ、承認ダイアログの期限（既定は5分）が切れた可能性があります。
    この Delivery の Receipt を確認してください。応答がないことだけを根拠に再送しないでください。
    結果が未解決なら、入力の予約期限と猶予期間の満了後に Team のコーディネーターが azami team abandon-input で理由を記録できます。
    手動で作業を始める前に、対象のペインですでに作業が始まっていないか確認してください。作業がまだ必要なら、Assignee は azami task list で同じ Task を読み、手動で進めて azami task write で報告できます。
cli-delivery-deferred = Task { $assignment } の Delivery { $delivery } は延期されました。{ cli-delivery-reason }。
cli-delivery-check-native-route = { $command } で届け先のペインと、そこで開いているエージェントの会話を確認してください。入力を送れなかった理由は Worker のログで確認できます。
cli-delivery-check-observation = { $command } で Worker の観測状況と対象ペインを確認してください。観測がないか古い場合は、Worker と Herdr の接続を確認してください。
cli-delivery-payload-size-guidance = 担当 Member は azami task list で元の Task を読めます。次回の配送では本文を短くしてください。
cli-delivery-payload-size-task-list = Task の一覧の使い方は { $command } で確認できます。
cli-delivery-abandoned = Task { $assignment } の Delivery { $delivery } の入力は放棄されました。{ cli-delivery-reason }。記録理由は「{ $detail }」です。
cli-delivery-non-submission = { cli-delivery-route } 経由の入力は送信されませんでした。{ cli-delivery-non-submission-reason }。
cli-command-start = Team を初期配席とともに開始します。
cli-command-seat = Team に配席計画をまとめて適用します。
cli-command-end = 終了条件を満たした Team を終了します。
cli-option-formation = この TOML ファイルから Formation 定義を読み込みます。
cli-option-seats = 現在のペインの一意なラベルを完全一致で指定し、Role に Member を配席します。追加する席ごとに指定します。
cli-option-vacate = Role に配席されている Member の席を外します。外す席ごとに指定します。
cli-option-reseat = 現在の Member とセッションを別の Role に移します。Role を交換するには、同じ計画で移動を繰り返し指定します。
cli-option-run = Team を不変の ID で選びます。
-cli-command-id-recovery = 結果が不明な場合は、まず記録済みの状態を確認してください。再試行できる場合は、同じ ID と入力で実行してください。
cli-option-command-id = コマンド ID を指定します。例は --command-id review-1 です。{ -cli-command-id-recovery }
cli-option-task-create-command-id = { cli-option-command-id } --team を省くと照合だけを行い、Task は作成しません。
cli-heading-usage = 使い方
cli-heading-commands = コマンド
cli-heading-arguments = 引数
cli-heading-options = オプション
cli-example =
    初めて使うとき（必要な設定と引数は各 help で確認できます）:
      azami server start --help
      azami worker pairing --help
      azami worker join --help
      azami worker start --help
      azami pane list --help
      azami team create --help
      azami task create --help
    Herdr と hooks の準備は docs/getting-started.md を参照してください。
cli-example-task-create =
    使用例:
      azami task create --team team-id --member member-2 \
        --summary "パッチをレビューする" --acceptance "変更した全ファイルを確認する" \
        --acceptance "指摘事項を報告する" --command-id assign-review-1
cli-example-status = 例: azami team show --team team-id

picker-new-run = { $formation }を開始
picker-active-run = { $formation } · { $time }
picker-unassigned = 未割り当て
picker-controls = ↑ ↓ ペインを選ぶ   ← → Role を選ぶ   Enter 確定   Esc 破棄

cli-option-json = コマンドの結果と診断を JSON で出力します。
cli-error-invalid-arguments = コマンドライン引数が無効です。
cli-error-invalid-task-list-cursor = この席の Task 一覧のカーソルを --team と一緒に指定するか、最初から読み直してください。
cli-error-invalid-task-report-page-token = この Task の続きは読めません。ページトークンが無効です。下のコマンドで最初のページを読んでください。
cli-error-invalid-task-command-id = Task のコマンド ID には空白以外の文字が必要です。改行などの制御文字は使えません。
cli-error-server-failed = サーバーコマンドが失敗しました。ログを確認し、次のコマンドにも同じサーバー設定を使ってください。
-cli-server-repeat-environment = 元の作業ディレクトリとサーバー環境で実行してください。AZAMI_DATABASE_URL を設定していた場合は元の値が必要です。
-cli-server-check-ready-location = Operator に、対象サーバーが動いている場所（コンテナならその中）で、サーバーと同じ実効設定・ヘルスポートを使って azami server check-ready を実行してもらってください。
-cli-ledger-deployment-source = --config または AZAMI_CONFIG で選んだサーバーの配置設定ファイルの database_url と、サーバー環境で上書きする AZAMI_DATABASE_URL を確認してください。
cli-error-ledger-connect-invalid-configuration = 台帳 URL が無効です。 { -cli-ledger-deployment-source }
cli-error-ledger-connect-network-unreachable = 台帳に接続できません。ネットワークと database_url のホスト・ポートを確認し、同じサーバー設定で再試行してください。 { -cli-ledger-deployment-source } { -cli-server-repeat-environment }
cli-error-ledger-connect-name-resolution = 台帳のホスト名を解決できません。DNS と database_url のホストを確認してください。 { -cli-ledger-deployment-source }
cli-error-ledger-connect-tls-failed = 台帳の TLS 接続に失敗しました。証明書チェーン、ホスト名、database_url の sslmode と sslrootcert を確認してください。 { -cli-ledger-deployment-source }
cli-error-ledger-connect-authentication-rejected = PostgreSQL が台帳の認証を拒否しました。database_url のユーザー名とパスワード、およびデータベースの認証規則を確認してください。 { -cli-ledger-deployment-source }
cli-error-ledger-connect-database-missing = PostgreSQL の台帳データベースがありません。database_url のデータベース名を確認し、必要なら作成してください。 { -cli-ledger-deployment-source }
cli-error-ledger-connect-timeout = 台帳への接続が時間切れになりました。台帳が利用可能か確認し、同じサーバー設定で再試行してください。 { -cli-ledger-deployment-source } { -cli-server-repeat-environment }
cli-error-ledger-connect-busy = 台帳が使用中またはロックされています。競合する操作の終了を待ち、同じサーバー設定で再試行してください。 { -cli-ledger-deployment-source } { -cli-server-repeat-environment }
cli-error-ledger-connect-file-inaccessible = SQLite の台帳ファイルを開けません。database_url のファイルパスと、ファイルおよび親ディレクトリの権限を確認してください。 { -cli-ledger-deployment-source }
cli-error-ledger-connect-permission-denied = 台帳へのアクセスが拒否されました。データベースのロール権限、または SQLite ファイルの権限を確認してください。 { -cli-ledger-deployment-source }
cli-error-ledger-connect-unknown = 台帳への接続に失敗しました。再試行の前に database_url とデータベースサービスを確認してください。 { -cli-ledger-deployment-source }
cli-error-ledger-migration-required = 台帳に明示的なマイグレーションが必要です。台帳のバックアップを取り、同じサーバー設定でマイグレーションを実行してください。 { -cli-server-repeat-environment }
cli-error-ledger-migration-timeout = 起動時の制限時間内に台帳のマイグレーションを終えられませんでした。データベースの稼働を確認し、台帳をロックしている操作があれば終了を待って、同じサーバー設定で元のコマンドを再実行してください。 { -cli-server-repeat-environment }
cli-error-ledger-migration-budget-insufficient = 台帳のマイグレーション計画の所要時間の上限が、起動の残り時間を超えました。同じサーバー設定で起動をやり直してください。 { -cli-server-repeat-environment }
cli-error-ledger-generation-incompatible = この Azami の台帳は、このサーバーで開ける版より新しいものです。台帳のマイグレーション履歴に対応するサーバーを使ってください。
cli-error-ledger-metadata-invalid = 台帳の互換性メタデータが無効です。台帳の復旧手順に従い、メタデータを確認してからサーバーを再起動してください。
cli-error-ledger-history-invalid = この Azami の台帳のマイグレーション履歴は、このサーバーのビルドと一致しません。データベースの設定を確認し、履歴に合うビルドを使ってください。履歴が壊れている場合は、検証済みのバックアップから復元してください。
cli-error-ledger-unrecognized = 選択したデータベースを Azami の台帳として確認できませんでした。接続設定を確認し、新しい台帳を作る場合は空の保存先を指定してください。
cli-error-ledger-migration-policy-missing = このリリースには互換性ポリシーが未定義のマイグレーションがあります。すべてのマイグレーションにポリシーを定義したリリースを使ってください。
cli-error-ledger-schema-incomplete = 台帳のスキーマが不完全です。検証済みの完全な台帳バックアップを復元してから起動またはマイグレーションをやり直してください。
cli-error-ledger-migration-failed = 台帳のマイグレーションに失敗しました。データベースの稼働を確認し、台帳の復旧手順に従ってから起動またはマイグレーションをやり直してください。
cli-error-ledger-reader-registration-timeout = 台帳の reader 登録が { $stage } の段階で { $budget_seconds } 秒の上限に達しました。SQLite が使用中の場合は、実行中のトランザクションが終了してから同じ設定で再試行してください。
cli-error-readiness-check-failed = 準備状態の確認に失敗しました。サーバーのログを確認してから再試行してください。
cli-error-ledger-reader-lease-expired = 台帳 reader の lease が切れました。 { -cli-server-check-ready-location }
cli-error-ledger-reader-renewal-failed = 台帳 reader の lease を更新できませんでした。 { -cli-server-check-ready-location }
cli-error-readiness-ledger-reader-lease-expired = サーバーの台帳 reader の lease が切れています。
cli-error-readiness-ledger-probe-timeout = 台帳の準備状態を確認するクエリが時間切れになりました。
cli-error-readiness-ledger-probe-failed = 台帳の準備状態を確認するクエリが失敗しました。
cli-error-readiness-draining = サーバーは終了処理中です。
cli-error-readiness-listener-unreachable = 準備状態の確認先に接続できませんでした。対象サーバーの環境とヘルスポートを確認してください。
cli-service-readiness-ready = サーバーは準備完了です。
cli-service-connection-log-evidence = Worker のログで worker_connection_lost と worker_reconnected を確認し、同じプロセスと障害の時刻に対応付けてください。
cli-error-readiness-starting = サーバーは起動中です。ログに Server listening が表示されてから、同じ設定で再試行してください。
cli-error-worker-credential-store = Worker の資格情報の保存先にアクセスできませんでした。Worker の実行ユーザーの HOME または XDG_DATA_HOME を確認し、資格ファイルと保存先を所有者だけがアクセスできる状態にしてください。
cli-error-worker-enrollment-missing = 起動に使える保存済みの Worker 登録がありません。設定されたサーバーと、このアカウントの HOME または XDG_DATA_HOME を確認してください。HTTPS のコード登録は azami worker join SERVER --code を実行し、登録を承認できる Operator に承認を依頼してください。従来方式では一度だけ使える登録用の文字列（ペアリング入力）を受け取り、azami worker join SERVER を実行してください。
cli-error-worker-saved-credential-rejected = サーバーがこの Worker の保存済み資格情報を拒否しました。サーバーを切り替えた場合などは、Worker の起動時に使うサーバーのアドレスと設定を確認してください。資格情報が失効していれば、Operator に azami worker pairing SERVER で新しいペアリング入力を発行してもらってください。azami worker join --help で手順を確認し、その入力で azami worker join SERVER を実行してください。
cli-error-worker-credential-store-windows = Worker の資格情報の保存先にアクセスできませんでした。登録に使った Windows アカウントで Worker を実行し、Windows 資格情報マネージャーと LOCALAPPDATA 配下の保護されたディレクトリへのアクセスを確認してください。
cli-error-worker-enrollment-missing-windows = 起動に使える保存済みの Worker 登録がありません。この Windows アカウントで azami worker join SERVER --code を実行し、登録を承認できる Operator に承認を依頼してください。
cli-error-worker-saved-credential-rejected-windows = サーバーがこの Worker の保存済み資格情報を拒否しました。起動時の接続先が登録に使ったサーバーか確認してください。資格情報が失効していれば、azami worker join SERVER --code で新しい登録の承認を依頼してください。
cli-error-worker-credential-save-failed = サーバーは Node { $node_id } を登録しましたが、この端末で新しい Worker の資格情報を保存できませんでした。ペアリング入力は使用済みです。この端末の資格情報の保存先を直し、Operator に標準入力でトークンを渡してその Node を取り消してもらってから、新しいペアリング入力を発行してください。
cli-error-worker-enrollment-origin-save-failed = サーバーは Node { $node_id } を登録し、Worker の資格情報も保存しましたが、この端末でサーバーのアドレスを保存できませんでした。Worker の設定ディレクトリを直し、案内された復旧コマンドを同じサーバーに対して実行してください。
cli-error-worker-origin-save-failed = Worker の資格は保存されていますが、サーバーのアドレスを保存できませんでした。Worker の設定ディレクトリを直し、同じサーバーを指定して azami worker recover を実行してください。
cli-error-worker-receipt-socket-path-too-long = Worker の受領ソケットのパスが Unix ソケットの上限を超えています。パスは { $path } です。XDG_RUNTIME_DIR を短くするか、設定を解除して既定の保存先を使ってください。
cli-error-service-receipt-socket-path-too-long = Worker サービスの保存済み受領ソケットのパスが Unix ソケットの上限を超えています。パスは { $path } です。このシェルの XDG_RUNTIME_DIR を変更しても、保存済み設定はそのままです。azami worker uninstall を実行し、短い XDG_RUNTIME_DIR を指定して azami worker install を実行してください。
cli-error-output-failed = 結果を書き込めませんでした。再試行する前に、出力先とコマンドの実行結果を確認してください。
cli-error-recorded-output = 結果を書き込めませんでした。次のコマンドで記録を確認してください。
cli-error-invalid-team-directory-cursor = このチーム一覧のページトークンは、現在の選択や絞り込み条件では無効です。同じ team list コマンドから --page-token を外して最初のページを取得してください。
cli-error-report-body-too-large = Report が上限の 64 KiB を超えています。本文を短くしてから、同じ Command ID で送信してください。
cli-error-report-body-size = Report は { $bytes } バイトです。上限は 64 KiB です。本文を短くしてから、同じ Command ID で送信してください。
cli-error-ledger-invalid-command = 台帳が無効な Command を拒否しました。再送信する前にコマンドの引数と入力を確認してください。
cli-error-ledger-invalid-event = 台帳が無効な Event を拒否しました。再試行する前にチームの状態を確認し、管理者に伝えてください。
cli-error-check-failed = 検査は完了しましたが、不合格でした。
cli-error-timeout = 作業がタイムアウトしました。
cli-error-resource-exhausted = リソース不足のため、作業が中断されました。
cli-error-invalid-configuration = クライアント設定が無効です。
cli-error-missing-formation-server-origin = server_url に Formation サーバーの接続先を設定してください。
cli-error-member-preparation-timeout = 結び付きが確認できる前に、Member の席の確認が期限を超えました。ローカルの Herdr セッションと Worker の接続を確認し、azami member show を実行してください。
cli-member-no-pane = この端末には Member の席を確認するための窓情報がなく、観察に進む前に確認が止まりました。すでに席がある場合は、着席済みのエージェントの窓に移ってから実行してください。既存の Team に参加する場合は、コーディネーターに配席を頼んでください。
cli-read-unseated-operator = この端末には、この読み取りに使える確認済みの Member の席がありません。着席しているエージェントの窓で実行するか、Operator の資格情報を設定した端末で --operator を指定してください。
cli-read-unseated-operator-team = この端末には、この読み取りに使える確認済みの Member の席がありません。着席しているエージェントの窓で実行するか、Operator の資格情報を設定した端末で --operator と Team を明示してください。
cli-read-unseated-operator-member = この端末には、この読み取りに使える確認済みの Member の席がありません。着席しているエージェントの窓で実行するか、Operator の資格情報を設定した端末で --operator、Team、self 以外の Member を明示してください。
cli-member-observation-unavailable = 窓とエージェントのセッションの最新の観察がないため、Member の着席確認は観察段階で止まりました。この機械の管理下の Worker は azami worker status で、手動で起動した Worker はその出力で確認してください。観測が戻ったら同じコマンドを再実行してください。
cli-member-observation-missing = 選択した Herdr の観察で、この窓を確認できませんでした。azami worker status を実行し、表示された Herdr の socket と、この窓があるセッションの socket を比べてください。
cli-member-binding-changed = 確認中に観察された結び付きが変わったため、Member の席の確認が止まりました。その窓でエージェントと一度やり取りしてから、azami member show で席を確認してください。
cli-member-caller-session-mismatch = この Claude Code の会話が、Herdr が窓で観測した会話と異なるため、席を選べません。正しい窓にいる場合は、Herdr の観測が更新されるのを待ち、同じ窓で azami member show を実行してください。窓が違う場合は、人に正しい窓から会話を再開してもらってください。
cli-member-preparation-expired = 確認済みの準備が期限切れになり、Member 資格情報の交換が止まりました。もう一度コマンドを実行する前に、azami member show で席を確認してください。
cli-member-prepare-rpc-timeout = Member 資格情報の準備の応答を期限内に確認できませんでした。管理下の Worker は azami worker status で、手動で起動した Worker はその出力で確認してください。その後、azami member show を実行してください。
cli-member-exchange-rpc-timeout = Member 資格情報の交換の応答を期限内に確認できませんでした。管理下の Worker は azami worker status で、手動で起動した Worker はその出力で確認してください。その後、azami member show を実行してください。
cli-error-client-deadline-exceeded = サーバー呼び出しが期限を超えました。
cli-error-client-unavailable = サーバーは一時的に利用できません。
cli-error-client-ledger-reader-unavailable = サーバーが台帳を読めることを確かめられず、処理を始める前に要求を断りました。サーバーの準備ができてから同じ要求をやり直してください。 { -cli-server-check-ready-location }
cli-error-client-ledger-reader-deadline-exceeded = サーバーは期限までに台帳を読めることを確かめられず、処理を始める前に要求を断りました。サーバーの準備ができてから同じ要求をやり直してください。 { -cli-server-check-ready-location }
cli-error-client-outcome-unknown = サーバーが操作を適用した可能性があります。記録された結果を確認してください。
cli-error-retry-same-command = サーバーが書き込みを記録した可能性があります。確認用コマンドで記録を確認できます。再試行用コマンドは、同じサーバー、実行者、Command ID、入力で実行してください。二重には記録されません。
cli-error-retry-same-command-stdin = サーバーが書き込みを記録した可能性があります。確認用コマンドで Task の履歴を確認できます。再試行用コマンドには標準入力で元の本文を渡し、同じサーバー、実行者、Command ID で実行してください。二重には記録されません。
cli-error-report-retry-stdin = 現在その席にいる会話から、同じ Command ID と Report 本文で再試行してください。本文は標準入力で渡します。
cli-error-client-endpoint-rejected = サーバーの接続先が拒否されました。
cli-error-client-tls-failed = サーバーとの TLS 接続を検証できませんでした。
cli-error-trust-origin-invalid = HTTPS の正確な接続先を指定してください。既定以外のポートも含めてください。
cli-error-trust-export-failed = CA 証明書を含む PEM ファイルを tls_ca に設定し、信頼情報を再度書き出してください。
cli-error-trust-import-invalid = サーバー管理者から受け取った信頼情報のファイルを確認してください。
cli-error-trust-save-failed = ローカルの Worker 設定へのアクセスを確認し、信頼情報を再度取り込んでください。
cli-error-trust-load-failed = 保存した CA を読み込めません。対象の接続先について、確認済みの信頼情報を取り込んでください。
cli-error-local-protected-state-unsupported = この操作には保護されたローカル状態が必要です。Linux または macOS で実行してください。
cli-service-worker-trust-imported = Worker の CA を取り込みました。
cli-error-client-authentication-failed = Client または Worker の資格情報を利用できませんでした。
cli-error-client-worker-pairing-invalid = 新しい Worker のペアリング入力を使ってください。
cli-error-client-worker-pairing-expired = Worker のペアリング入力の期限が切れました。Operator に再発行を依頼してください。
cli-error-client-worker-pairing-revoked = Worker のペアリング入力は失効しています。Operator に再発行を依頼してください。
cli-error-client-worker-pairing-scope-mismatch = Worker 用に発行されたペアリング入力を使ってください。
cli-error-client-protocol-incompatible = サーバーとクライアントが互換性のあるプロトコルを選べませんでした。両方のバージョンを確認し、元の導入経路で更新してください。Homebrew の formula を更新するか、配布アーカイブを入れ替えるか、互換性のあるソースのタグから再ビルドしてください。
cli-error-client-role-addition-unsupported = 接続先の Azami サーバーは Role の追加（formation.role-addition）に対応していません。着席リクエストは送信されませんでした。Operator に Role の追加に対応した版へサーバーを更新してもらい、更新後に元のコマンドを実行してください。次のコマンドで手元の CLI のバージョンを確認できます。
cli-error-client-server-error-unknown = サーバーが未認識のエラーを返しました。
cli-error-client-member-credential-rejected = Member の席を確認できませんでした。Worker の接続とセッションの結び付きを確認し、azami member show で再確認してください。

cli-run-status = Team { $run }（{ $formation }）は { $ended ->
    [true] 終了済み
   *[false] 実行中
    }です。配席済みの Role は { $seats } 件、未完了の Task は { $assignments } 件、台帳の連番は { $sequence } です。
cli-run-started = Team { $run } を開始しました（コマンド { $command }）。
cli-run-seated = Team { $run } の配席を更新しました（コマンド { $command }）。
cli-error-formation-file = Formation の TOML ファイルを読み込めませんでした。
cli-error-invalid-seating-selection = 配席には現在のペインの一意なラベルを、席を外すには配席済みの Role を指定してください。
cli-error-invalid-initial-seating-selection = 初回の配席では、各席に現在の一意なペインラベルを指定してください。着席済みの窓では azami pane list でラベルを確認できます。席がない場合は、Operator に azami pane list --operator での確認を頼んでください。
cli-error-run-write-outcome-unknown = サーバーがコマンド { $command } を記録した可能性があります。新たな書き込みの前に、案内された team show コマンドで Team を確認してください。
cli-error-task-create-reconcile = サーバーがコマンド { $command } を記録した可能性があります。元の入力と Command ID で --team を省くと照合だけを行い、Task は作成しません。
cli-error-task-create-reconcile-unscoped = { cli-error-task-create-reconcile } 同じ宛先・件名の Task が複数あるときは、azami --json task list --all の command_id で照合してください。next_after があれば、該当する Team を --team で指定し、カーソルを --after に渡して次のページを確認してください。
cli-run-ended = Team { $run } を終了しました（コマンド ID: { $command }）。
cli-error-run-end-outcome-unknown = サーバーが Team を終了した可能性があります。新たな書き込みの前に、案内された team show コマンドで Team を確認してください。
cli-error-run-not-found = Team が見つかりません。Team ID とサーバーの接続先を確認してください。
cli-error-run-actor-required = この Team の操作を許可された資格情報を使用してください。
cli-error-run-ended = この Team はすでに終了しています。
cli-error-run-has-open-tasks = Team を終了する前に、未完了の Task に対処してください。
cli-error-delivery-input-unresolved = Delivery の入力結果が未確定です。Team の状態で対応する Receipt を確認し、入力結果が確定してからやり直してください。入力の予約期限と猶予期間が終わっても不明なら、Team のコーディネーターが azami team abandon-input で結果を記録できます。
cli-error-delivery-input-lease-active = Delivery の入力の予約期限と猶予期間が終わってから、同じコマンドを再実行してください。
cli-error-delivery-input-already-admitted = この Delivery には入力許可がすでに発行されています。
cli-error-delivery-invalid-transition = Delivery の現在の状態では、この操作を実行できません。
cli-error-ledger-command-conflict = このコマンド ID は別の操作で使用されています。新しい ID を選ぶ前に、元の操作を確認してください。
cli-error-source-formation-mismatch = --formation に元の Team の Formation ファイルを指定してください。後続の Team には同じ Formation ID が必要です。
cli-error-ledger-event-kind-unavailable = サーバーはこの種類の Event をまだ記録できません。 { -cli-server-check-ready-location }
cli-error-seating-plan-stale = 配席案を更新し、確認してから再送してください。
cli-error-seat-binding-changed = ペインの紐付けが変わりました。配席案を更新して確認してください。
cli-error-seat-identity-pending = エージェントのセッションを待っています。窓には入力を送らないでください。人にその窓で初回のやり取りをしてもらってから、配席を更新してください。
cli-error-selected-seat-identity-pending = { $seats }（Role @ 窓）のセッションを待っています。窓には入力を送らないでください。人に各窓で初回のやり取りをしてもらってから、同じコマンドを再実行してください。
cli-error-target-session-ineligible = 有効なセッションがある対象を選び、配席案を確認してください。
cli-error-role-occupant-changed = Role に配席された Member が変わりました。配席案を更新して確認してください。
cli-error-seating-plan-conflict = 配席の変更が互いに競合しています。配席案を修正して確認してください。
cli-error-member-has-open-tasks = 席を空ける前に、Member の未完了の Task に対処してください。
cli-error-handover-set-changed = 引き継ぐ Task が変わりました。配席案を更新して確認してください。
cli-error-coordinator-role-required = 配席案では Coordinator Role に担当者を置いてください。

cli-error-service-manager-unavailable = ログイン用のサービス管理機能を利用できません。サービス管理機能が利用できる、ログインした本人のセッションで実行してください。

cli-error-service-worker-path-empty = この端末の PATH には利用できる絶対パスがありません。Worker に使わせたい PATH の端末で azami worker install を実行してください。
cli-error-service-configuration-invalid = サービスの設定が正しくありません。実行ファイル、設定、実行時ファイルの絶対パスを確認してください。

cli-error-service-definition-conflict = サービスのファイルまたは登録内容が所有記録と一致しません。変更する前に確認してください。旧起動コマンドで登録した場合は、旧版で azami worker uninstall、新版で azami worker install を実行してください。この確認を避けるために登録ファイルを編集しないでください。
cli-error-service-directory-writable = 他のユーザーが { $path } に書き込めます。このディレクトリに chmod go-w を使い、グループとその他の書き込み権限を外してから再実行してください。
cli-error-service-directory-not-private = Worker の状態ディレクトリ { $path } には所有者専用の権限が必要です。このディレクトリを 0700 に変更してから再実行してください。
cli-error-service-configuration-ancestor-unsafe = 設定ディレクトリの上位にある { $path } を信頼できません。Worker のユニットが登録済みなら、既存のパスを管理者に確認してもらってください。ユニットが未登録なら、自分が所有する信頼できるディレクトリを絶対パスで XDG_CONFIG_HOME に指定してください。

cli-error-service-start-failed = サービスが起動しませんでした。再実行する前に状態と保存されたログを確認してください。

cli-error-service-stop-timeout = Worker が 30 秒以内に停止しませんでした。代わりの起動も強制終了も行っていません。

cli-error-service-operation-failed = サービスの操作に失敗しました。再実行する前に状態と残ったファイルを確認してください。
cli-error-service-activation-busy = Worker が安全に切り替えられる状態になりませんでした。準備ができてから azami worker install を再実行してください。
cli-error-service-activation-target-changed = 切り替え中に Worker の実行ファイルが変わりました。再実行する前に worker status を確認してください。
cli-error-service-activation-uncertain = Worker の切り替えを確認できませんでした。次の操作を行う前に worker status を確認してください。
cli-error-service-activation-replacement-waiting = 以前の配送プロセスは終了しました。新しいプロセスがサーバーの準備を確認するまで配送受付を一時停止しています。
cli-error-service-activation-replacement-unsupported = サーバーが Worker の安全な入れ替えに対応していません。azami worker status で状態を確認してください。

cli-error-service-foreground-worker = 手動で起動した Worker が動いています。その端末で Ctrl+C を押して停止してから、登録または再起動してください。

cli-error-service-provider-unavailable = 選んだ Herdr socket が利用できないか、Herdr として応答しませんでした。その場所で Herdr を起動してから登録してください。
cli-error-service-provider-pane-unverified = 既定の Herdr socket で現在の窓を確認できなかったため、Worker の登録前に停止しました。この窓がある Herdr セッションの socket を確認し、そのパスを AZAMI_WORKER_PROVIDER_SOCKET に指定して azami worker install を実行してください。

cli-command-worker-install = ログイン時の Worker 起動を登録するか、保存済みの PATH を更新します。

cli-command-worker-status = 登録したサービス、プロセス、ログを確認します。

cli-command-worker-restart = 登録したサービスを正常に停止して起動し直します。 Worker の表示名を変えたときも、このコマンドで再起動します。

cli-command-worker-uninstall = 登録したサービスを削除します。登録情報とログは残します。

cli-service-plan = ログイン時に起動する Worker の設定:

cli-service-verified = Herdr の応答を確認しました。この socket を保存します。

cli-service-selected = 選択中の版

cli-service-running = 配送中の Worker の版

cli-service-supervisor-build = 親の常駐プロセスの版（サービスを再起動するまで継続）

cli-service-status = Worker の状態

cli-service-login = ログイン後に起動します。異常終了後の自動再起動はしません。

cli-service-absent = ログイン用サービスは未登録です。登録情報とログは残しています。

cli-service-unknown = 不明

cli-service-provider-wait = 設定した端末アダプターが保存済みの socket で応答しません。アダプターの設定を確認するか、任意の連携を無効にしてください。socket が移動した場合は、azami worker uninstall を実行してから、AZAMI_WORKER_PROVIDER_SOCKET に新しい socket を指定して azami worker install を実行してください。登録情報と受領記録は保持されます。

cli-service-connection-unknown = このコマンドでは server への接続状態は確認できません。Worker のログを確認してください。プロセスの稼働だけでは接続済みとは判断できません。

cli-service-next = 次の操作

cli-service-logs = ログ

cli-service-executable = 実行ファイル

cli-service-config = 設定

cli-service-workdir = 作業ディレクトリ

cli-service-default = 既定の設定元

cli-service-installed = 登録済み

cli-service-enabled = ログイン時に起動
cli-repair-missing = 必須の引数がありません: { $arguments }。
cli-repair-command = 引数{ $position }のコマンドを認識できません。
cli-repair-option = 引数{ $position }の指定を認識できません。
cli-repair-value = 引数に有効な値が必要です: { $arguments }。
cli-repair-integer = { $option } には{ $minimum }以上{ $maximum }以下の整数を指定してください。
cli-repair-equals = 値がハイフンで始まる場合は、{ $option }='--example' のように = で渡してください（例の文字は実際の本文に置き換えてください）。別の引数を引用符で囲むだけでは渡せません。
cli-repair-candidate = 候補: { $candidate }。
cli-repair-local-credential = Azami がこの端末で設定済みの Operator 資格情報を見つけられませんでした。Member の席から Operator 資格情報は得られません。準備したコマンドを渡し、設定済みの端末での実行を Operator に一度だけ頼んでください。Team 作成なら名前・Formation ファイル・初期配席を含めます。資格情報を探す、聞く、表示する、移すことはしないでください。
cli-repair-remote-credential = サーバーが指定された資格情報を拒否しました。Operatorに、設定済みの端末で登録と権限を確認するよう依頼してください。
cli-worker-pairing-operator-rejected = サーバーが標準入力で渡された Operator トークンを拒否しました。このサーバー用の Operator トークンか確認し、標準入力で渡してください。
cli-worker-pairing-operator-reference = 標準入力で渡された Operator トークンはサーバーに送信されませんでした。1Password の参照が解決されないまま渡されています。参照を解決し、トークンの値を標準入力で渡してください。
cli-worker-pairing-operator-invalid = 標準入力で渡された Operator トークンの形式が不正なため、送信されませんでした。トークンを確認し、標準入力で渡してください。
cli-repair-missing-command = 必須のコマンドまたは引数がありません。コマンドのヘルプを確認してください。

cli-repair-allowed-values = 指定できる値: { $values }。

cli-worker-connected = Worker が接続し、稼働しています。
cli-worker-waiting = Worker はまだ接続できていません。自動で再試行します。
cli-worker-interrupted = Worker の接続が途切れました。安定した接続を待っています。
cli-worker-restored = Worker の接続が復旧しました。稼働中です。
cli-worker-stopping = Worker を停止しています…
cli-worker-keep-open = この端末を開いたままにしてください。停止するには Ctrl+C を押してください。
cli-pane-seating-stale = 観測が古いため、今そのペインに配席できるか確認できません。Worker の接続と対象のペインを確認してから、一覧を更新してください。
cli-pane-seating-unknown = この観測では、配席できるかどうかとその理由を判断できません。対象のペインを確認してから、一覧を更新してください。
cli-pairing-node = Node ID
cli-pairing-input = ペアリング入力
cli-pairing-next = Worker の端末で実行してください: { $command }
    入力を求められたら、ペアリング入力だけを貼り付けてください。
cli-join-prompt = ペアリング入力を貼り付けて Enter を押してください（入力は表示されません）:
cli-pairing-operator-prompt = Operator トークンを貼り付けて Enter を押してください（入力は表示されません）:
cli-operator-token-input-cancelled = Operator トークンの入力を取り消しました。要求は送信されていません。
cli-operator-token-input-failed = Operator トークンを非表示で読み取れなかったか、端末設定を復元できませんでした。要求は送信されていません。端末設定を確認して非表示入力を使うか、アクセスを制限したトークンファイルを標準入力にリダイレクトしてください。
cli-error-worker-pairing-interrupted = サーバーからの応答を確認する前にペアリングが中断されました。{ -worker-pairing-recovery }
cli-error-worker-pairing-outcome-unknown = サーバーから Worker のペアリング結果を確認できませんでした。{ -worker-pairing-recovery }
-worker-pairing-recovery = サーバーはペアリング入力を発行済みの可能性があります。入力が画面に表示されなかった場合は、azami worker pairing をもう一度実行して新しい入力を取得してください。受け取っていないペアリング入力はサーバー側で期限切れになります。

cli-error-worker-input-cancelled = Worker のペアリング入力を取り消しました。登録は試みていません。
cli-error-worker-input-failed = Worker の非表示入力、または端末設定の復元に失敗しました。端末を確認してからやり直してください。登録は試みていません。

cli-error-worker-enrollment-interrupted = Worker の登録待ちを中断しました。{ -worker-enrollment-recovery }
cli-error-worker-enrollment-outcome-unknown = サーバーから Worker の登録結果を確認できませんでした。{ -worker-enrollment-recovery }
-worker-enrollment-recovery = サーバーでは登録が完了した可能性があります。新しい資格情報は保存していません。ペアリング入力は使い回さないでください。以前の資格情報があれば azami worker recover SERVER で確認できます。この操作で確認できるのは保存済みの資格情報だけです。登録をやり直す場合は、Operator にペアリング出力の Node ID を azami worker revoke SERVER NODE で取り消してから、新しいペアリング入力を発行するよう依頼してください。
cli-error-worker-revocation-interrupted = Worker の登録取り消しの応答待ちを中断しました。{ -worker-revocation-recovery }
cli-error-worker-revocation-outcome-unknown = サーバーから Worker の登録取り消しの結果を確認できませんでした。{ -worker-revocation-recovery }
-worker-revocation-recovery = サーバーでは取り消しが完了した可能性があります。元のサーバーと Node ID を確認し、同じサーバーと Node ID を指定して azami worker revoke をもう一度実行してください。同じ Node を取り消し直しても安全です。

cli-heading-advanced = 詳細設定
cli-command-pane = 観測されたペインを確認します。
cli-command-list = 配席を決める前に、観測済みのペインを一覧表示します。
cli-command-server-start = 中央サーバーを起動します。
cli-command-worker-start = 登録済みの Node Worker を起動します。 [worker].display_name を設定すると、閲覧権限のある席の表示にこの Node の名前が出ます。
cli-worker-display-name-invalid = Worker の表示名を読み込めませんでした。使用中の Worker 設定の [worker].display_name を確認してください。
cli-command-check-ready = ループバックの readiness を確認して終了します。
cli-command-install-hooks = Claude Code と Codex に Delivery の Receipt を記録するフックをインストールします。

cli-command-create = Member に範囲を決めた Task を割り当てます。

cli-command-member = Team の Member を確認し、配席を管理します。
cli-command-current = 現在のローカルペインの有効な席を調べます。
cli-member-current-empty = 有効な席がありません。Operator またはコーディネーターにエージェントの配席を依頼してください。配席されたら、そのエージェントの窓で席を確認してください。Operator の資格情報は Operator が管理します。
cli-member-current-one = 有効な席が1つあります。後続の操作では席を再検証します。
cli-member-current-many = 複数の席があります。対象の Team は --team で選び、目的の窓から実行してください。
cli-error-service-recovery-required = ファイルを { $path } に残しました。安全な削除または復元を完了できませんでした。残したファイルと元の場所を確認してからやり直してください。

cli-service-retained = 退避して残したファイル

cli-service-linger = ログイン前の起動を希望する場合（アカウント全体の linger を変更するため、自分で実行）

cli-service-linux-login = ユーザーのサービス管理機能とともに起動します。既存の linger 設定によりログイン前にも起動できます。異常終了後は自動再起動しません。
cli-error-task-wait-timeout = 制限時間までに条件に合う報告を確認できませんでした。
cli-task-wait-timeout-empty = 期限に達しました。最後の確認では、報告を読める未完了の Task がありませんでした。
cli-task-wait-position-unsaved = 報告の位置を保存できませんでした。表示された --after のカーソルで続けてください。自動で続きから読むには、HOME の外にある安全な絶対パスを XDG_STATE_HOME に指定してください。
cli-task-wait-timeout-open = 最後の確認では未完了の Task がありました。期限までに該当する報告は届きませんでした。
cli-task-wait-timeout-unchecked = 未完了の Task を確認する前に待機の期限に達しました。
cli-task-wait-coordinator = Task の指定を省けるのは現在のコーディネーターです。この席から待つには、報告を読める Task を指定してください。
cli-task-wait-invalid-cursor = 続きの印が選んだ待機方法、Team、Member または報告の種類と一致しません。元の待機で使うか、--after を外してやり直してください。
cli-task-wait-unsupported = この Server は Task を指定しない待機に対応していません。Task を指定して待つか、管理者に Server の更新を頼んでください。
cli-task-wait-review-and-close = 結果を確認し、閉じてよければ実行してください。
cli-task-wait-read-on = Task を開いたまま続きを読む場合は、次を実行してください。
cli-error-task-wait-interrupted = Task の報告待機を中断しました。
cli-task-wait-progress = 進捗（完了ではありません）
cli-task-wait-remove-rejected = 失敗した Task を外し、次のコマンドで残りを待ってください。
cli-task-wait-last-rejected = 指定した唯一の Task を読み取れませんでした。読み取れる Task を選んでから待ってください。
cli-task-wait-result = 結果
cli-command-skills = エージェント用のスキルを管理します。
cli-command-skills-install = 両方の役割の skill を導入・更新します。
cli-command-skills-status = skill の所有状態と版を確認します。
cli-command-skills-uninstall = 変更されていない所有 skill を削除します。
cli-command-skills-show = 同梱の役割別ガイドをオフラインで読みます。
cli-option-agent = codex または claude を選びます。両方の役割を含みます。

cli-skills-agent-required = 対応するエージェントが見つかりません。--agent codex または --agent claude を指定してください。
cli-skills-home = HOME に既存の絶対ディレクトリを指定してください。
cli-skills-layout = 対応していない skills の配置です: { $path }。独立した標準フォルダーか azami skills show を使ってください。配置は変更していません。
cli-skills-codex-home = CODEX_HOME が既存のディレクトリを指していません。使う Codex のディレクトリを指定するか、既定の場所を使うなら変数を解除してください。その後、azami skills status で確認してください。
cli-skills-codex-disabled = Codex の設定で { $skill } が無効です。導入する場合は { $path } を確認してください。本文は azami skills show で読めます。
cli-skills-codex-disabled-status = Codex の設定 { $path } で無効です。Codex に導入する場合は該当する設定を確認してください。
cli-skills-codex-disabled-skipped = Codex の { $skill } は { $path } で無効に設定されているため、導入を飛ばします。
cli-skills-codex-config-ignored = { $path } の不正な Codex スキル設定を読み飛ばしました。skills.config の項目を確認してください。
cli-skills-linked = skills の親がシンボリックリンクです: { $path }。リンク先は変更していません。独立した標準フォルダーか azami skills show を使ってください。
cli-skills-recovery = 中断した操作または変更されたファイルを保持しました: { $path }。azami skills install を再実行してください。再び拒否された場合は、示されたファイルを保存して退避してから再実行してください。
cli-skills-duplicate = 同じ名前の skill が重複しています: { $path }。変更していません。標準フォルダーを分けるか azami skills show を使ってください。
cli-skills-conflict = 手元の変更・外部ファイル・リンクを保持しました: { $path }。更新する場合は先に保存して退避してください。
cli-skills-busy = 別の skills 操作が実行中です: { $path }。
cli-skills-io = 操作を完了できませんでした: { $path }。先の対象は完了している可能性があります。skills status で確認し、skills install を再実行してください。
cli-skills-choose-role = コーディネーター（チームの調整役）は coordinator、メンバーは member を選んでください。
cli-skills-scope = 標準の個人フォルダーと現在の workspace を確認しました。将来の workspace は対象外です。
cli-skills-next = 更新: azami skills install。会話の本文を切り替えるには新しい session で役割を明示して呼び出してください。
cli-skills-target = インストール先
cli-skills-state-current = 最新
cli-skills-state-outdated = 更新あり
cli-skills-state-modified = 手元の変更あり
cli-skills-state-foreign = 管理対象外
cli-skills-state-absent = 未導入
cli-skills-state-incomplete = 前回の操作が未完了

cli-skills-retained = 保持したファイル（スキルとして読み込まれません。手動で削除する前に確認してください）:

cli-skills-cross-device = スキルの配置先は HOME の退避先とは別のファイルシステムです: { $path }。この配置への導入は非対応です。ファイルは保持しています。azami skills show で読んでください。

cli-error-member-selection-no-match = 一致する有効な席がありません。azami member show で自分の席を確認してください。打ち直すときは記録で元の Team ID を確かめ、同じ Team を指定してください。
cli-error-member-pane-unseated = このペインに有効な Member の席がありません。Member として操作するには、席のあるペインを開いてください。
cli-error-member-selection-ambiguous = 一致する席が複数あります。azami member show で確認し、目的の Team を --team で指定してください。
cli-error-member-selection-candidates = 一致する席が複数あります。目的の Team を --team で指定してください。候補には { $candidates } があります。

cli-member-added = Member を { $count } 人追加しました。
cli-error-member-add-role-unavailable = その Role にはすでに席があります。team show で、選択した Team の空いている Role を確認してください。
cli-error-member-add-role-unknown = 選択した Team にその Role はありません。team show で空いている Role を確認してください。
cli-error-member-add-mixed-modes = --new-role は Role を新設します。--add と位置引数 ROLE@LABEL は既存の空き Role を埋めます。別々に実行してください。
cli-error-member-add-missing-target = 空き Role を埋めるには ROLE@LABEL を位置引数または --add で指定してください。Role を新設して最初の Member を配席するには --new-role ROLE@LABEL を使ってください。

cli-option-add = 空いた Role だけに、自動生成した Member ID で追加します。ROLE@LABEL を複数指定できます。

cli-service-codex = Codex の場所（保存済みの service 環境）
cli-service-path-restart = 新しい PATH を保存しました。稼働中の Worker に反映するには azami worker restart を実行してください。
cli-service-path-next-start = 新しい PATH を保存しました。次に Worker を起動したときに反映します。
cli-service-saved-path = 保存済みの PATH を使います。変更するには、使いたい端末で azami worker install を実行してください。
cli-service-codex-unavailable = 保存済み PATH に利用できる Codex queue コマンドがありません。登録は続けられますが、Codex の窓へは届きません。codex と必要な実行ファイルを PATH で使えるようにして、azami worker install を実行してください。
cli-service-minimal-path = 保存済み PATH はシステムのディレクトリだけです。それ以外の場所のツールを使うには、使いたい端末で azami worker install を実行してください。

cli-error-team-not-found = Team が見つかりません。Team ID とサーバーの接続先を確認してください。

cli-error-team-actor-required = この Team の操作を許可された資格情報を使用してください。
cli-error-task-read-actor-required = この席からは指定した Task の報告を読めません。Task の担当者かチームのコーディネーターに、自分の席で次のコマンドを実行して報告を共有してもらってください。

cli-error-team-ended = この Team はすでに終了しています。
cli-error-ledger-read = サーバーが Team の台帳を読み取れませんでした。Operator にストレージへの接続を確認してもらってください。 { -cli-server-check-ready-location }
cli-error-ledger-history-unreadable = サーバーが記録済みの履歴から Team を復元できませんでした。再実行の前に Operator にサーバーログを確認してもらってください。 { -cli-server-check-ready-location }
cli-error-target-member-not-seated = 対象に利用できる席がありません。Team の状態を確かめてから対象を選び直してください。
cli-error-target-seat-unavailable = 選んだ窓に利用できる席がありません。利用できる窓を確認してから対象を選び直してください。
cli-error-target-observation-stale = 窓の状態がまだ更新されていません。Worker が観測を更新してから、選び直して確定してください。
cli-error-target-selection-changed = 観測した後に対象の窓かセッションが変わりました。Team の状態を確かめて対象を選び直してください。
cli-error-worker-retirement-unsupported = サーバーまたは現在の Worker は、安全に配送を終了できるか確認する機能に対応していません。入れ替えの前に Worker の状態を確認してください。
cli-error-worker-retirement-stale = 終了の要求が、現在の Worker の接続または受付の一時停止と一致しません。入れ替えの前に Worker の状態を確認してください。
cli-error-worker-retirement-pending = Receipt 待ちなど、結果が確定していない配送がサーバーに残っています。入れ替えの前に Worker の状態を確認してください。
cli-worker-retirement-not-paused = 入れ替えは受付の一時停止を確認する前に止まりました。
cli-worker-retirement-released = 受付の一時停止を解除し、現在の配送プロセスが受付を続けています。

cli-error-team-has-open-tasks = Team を終了する前に、未完了の Task に対処してください。

cli-run-members-self = 以下は自分の分だけ（集計の公開範囲は従来どおり）
cli-run-members-all = 以下はこのTeamのMember全員
cli-run-members-unavailable = Memberの概要は利用できません
cli-run-members-role = Role
cli-run-members-window = 窓
cli-run-members-open = 未終了Task
cli-run-members-closed = 終了済み
cli-run-members-canceled = 取り消し済み
cli-run-members-report = 最後に出した報告
cli-run-members-cancellation = 最後の取り消し
cli-run-members-observation = 観測
cli-run-members-codex-thread-missing = 配送を保留しました。窓と Worker が同じ Codex の保存先を使っているか確かめてください。
cli-run-members-current = 連続性あり
cli-run-members-stale = 古い観測
cli-run-members-unknown = 不明
cli-run-members-no-observation = 観測なし
cli-run-members-received = 受信からの経過時間
cli-run-members-guidance = 観測からTaskの進み具合や停止は判断できません。受信時刻は採取時刻ではありません。報告がなくても質問はあり得ます。報告で分からなければ示した窓を確認してください。
cli-run-members-template = 報告確認の共通形（TASK_IDを上の完全なIDに置換）:
cli-run-members-state-open = 未終了
cli-delivery-recovery = Task { $task }: Delivery { $delivery }、試行 { $attempt }: { $state ->
    [pending] 配送はまだ確認できていません
    [waiting] 自動復旧を待っています
    [retrying] 届け直し中です。入力結果はまだ確認できていません
    [recovered] 引き渡しの証拠を記録しました
    [blocked] 自動復旧できません。理由を確認し、azami task list で元の Task を読んでください
    [uncertain] 入力結果が不明です。再送せず、元の証拠を確認してください
   *[stopped] 自動復旧を停止しました
    }。理由: { cli-delivery-reason }（{ $reason }）。{ $next }
cli-delivery-recovery-next = 次回確認（Unix ms、— は予定なし）: { $time }。
cli-delivery-recovery-capacity = 順番待ちです。元の配送を自動で再確認します。
cli-task-list-reported-input-unconfirmed = Task { $task }: Delivery { $delivery }、試行 { $attempt }: Report あり（自動入力は未確認）。再送や手動での再入力はしないでください。
cli-recovery-more-in-task-list = 続きの復旧状況は { $command } を開き、ページの続きを確認してください。

worker-task-cancellation = 取り消した Task { $task }{ $scope }
    この Task は取り消されました。この Task の作業や Report は不要です。許可済みの後続の仕事はそのままです。取り消しの履歴を確認: { $task_list } --all
    この通知は実行中のツールを停止したり変更を巻き戻したりしません。理由:

cli-cancellation-notice = Task { $task } の取消通知 { $delivery }: { $state }。前の作業が停止したことを示すものではありません。

cli-cancellation-worker-unsupported = この Worker は取り消し通知に対応していません。今後の通知には Worker の更新が必要です。この保留済み通知は自動再送されません。azami task list --all を確認してください。

cli-error-task-selection-no-match = 自分が持つ未完了の Task がありません。azami task list で確認し、--task を指定してください。
cli-error-task-selection-ambiguous = 自分が持つ未完了の Task が複数あります。azami task list で確認し、--task を指定してください。
cli-error-task-selection-candidates = 自分が持つ未完了の Task が複数あります。目的の Task を --task で指定してください。候補には { $candidates } があります。
cli-error-task-full-id-required = 短い Task 参照を使えません。元の Team を選び直し（分からなければ送り主に確認し）、azami task list --team TEAM --all --json で履歴を開いて完全な Task ID を指定してください。

cli-self-default = 省いたら自分。席が2つ以上なら --team（team list と pane list は例外）。

cli-command-team = Team を管理します。

cli-command-team-create = 名前付きの Team を初期配席とともに作ります。
cli-example-team-create =
    Team を作るには、登録済み Worker が確認できる、まだ席のないエージェントの窓で実行します。登録済みの資格情報が使われます。
    例: azami team create example --formation formation.toml --seat lead=lead@lead
    Formation のコーディネーター（チームの調整役）を、コマンドを打つ窓の一意なラベルで割り当てます。他の席には --seat を繰り返します。
    Team 名には 1〜63 文字の小文字 ASCII 英数字を使い、区切りにはハイフン 1 個を使えます。同じ Operator の稼働中の Team と名前が重複しないようにしてください。

cli-command-team-show = Team の状態と、閲覧できる Member ごとの未完了 Task ID を確認します。 席には Node ID と、設定済みの Worker 表示名が出ます。

cli-command-team-rename = 不変の Team ID を指定して Team の名前を変更します。
cli-command-team-close = 対象を明示し、終了条件を満たした Team を終えます。

cli-command-team-list = 同じ Operator の動いている Team を機械をまたいで一覧表示します。

cli-command-team-abandon-input = 結果が不明な Delivery の入力を、入力の予約期限と猶予期間の満了後に記録します。

cli-command-member-show = 対象を指定せずに azami member show を打つと、自分の席を確認できます。コーディネーターの席を見るには coordinator を指定します。 閲覧できる席には Node ID と、設定済みの Worker 表示名が出ます。

cli-command-member-list = Member を一覧表示します。着席した窓では --team で、その稼働中の Team のメッセージ宛先 ID を確認できます。
cli-member-message-recipients = メッセージの宛先（Member | 役 | 窓）
cli-message-recipient-candidates = 選べる宛先（Member | 役）

cli-command-member-add = 空き Role に配席するか、--new-role で Role と席を作ります。Formation 由来と追加分の空き Role は team show で、窓の名前は pane list で確認してください。

cli-command-member-delete = 明示した席をまとめて外し、すべての記録を残します。未完了の Task がある席は外せず、以前の Member ID は再利用できません。

cli-command-member-move = ROLE=MEMBER で同じ Member とセッションをまとめて移します。未完了の Task があれば移せません。Task の引継ぎや会話の復旧ではありません。

cli-command-task-create = Member に範囲を決めた Task を割り当てます。宛先は必ず指定します。依頼の詳細は --summary に書き、標準入力は空にします。

cli-command-task-write = 標準入力から --kind progress|result を記録します。自分の未完了 Task が1つなら、ID を付けずに task write -k result を使えます。

cli-command-task-read = Task の最新の報告を読みます。自分の未完了 Task が1つなら、ID を省略できます。すべての報告を順に読むには --history を使います。

cli-command-task-list =
    未完了の Task を表示します。作業可能なパスと受け入れ条件は --json で確認できます。
    「結果提出済み」は、Result が届いていて Task がまだ閉じていないことを示します。
    終了済み・取り消し済みの Task と、取り消しや配送の履歴は --all で確認できます。

cli-command-task-close = 結果を受理し、明示した Task を閉じます。

cli-command-task-cancel = 明示した Task を取り消し、理由を記録します。

cli-command-task-wait =
    会話に報告が届く席では、待つ間はターンを終えてください。直接届かないコーディネーターの席やスクリプトでは azami task wait -p で待てます。待機中に追加された Task も含みます。必要なら --team を付けてください。
    対象を絞るには Task ID を指定します。-p を省くと Result だけを待ちます。同じ席と条件で最後の報告を照合できれば、同じコマンドで続けられます。再起動で同じ席に戻った後に先頭から読むには --after=0 を付けます。
    報告を読み直すときや届いたか分からないときは task read を使ってください。

cli-example-member-add = 窓の label は azami pane list で確認します（席からは --operator を付けません）。identity_pending ならその窓の人に1ターン終えてもらってから見直します。
cli-examples-member-add =
    既存の空き Role に配席
      azami member add --add review@review-pane
    Role を新設して最初の Member を配席
      azami member add --new-role docs@docs-pane

cli-root-short =
    人が入れる・整えるとき: azami help setup
    詳しいヘルプ: azami --help
    版: -v, --version

    エージェントの方へ
      コーディネーター（チームの調整役）: azami skills show coordinator
      メンバー: azami skills show member
      席が分からないとき: azami member show
      対応するskillを読み込み済みなら、読み直す必要はありません。

cli-root-long =
    動詞の説明、対象、省略時の動き: azami <物> --help
    人が入れる・整えるとき: azami help setup

    仕事の報告
      task write は --kind progress または --kind result が必須。本文は標準入力。
      質問や行き詰まりは progress で伝えます。
      task read で報告の本文、task list --json で作業範囲と受け入れ条件、task list --all で取り消しを読む。
    仕事が見当たらないとき
      task list → member show → team show で未読と席を確認。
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
          有効な公開設定と出所はazami config explainで確認。tokenは表示しない。

    エージェントの方へ
      コーディネーター（チームの調整役）: azami skills show coordinator
      メンバー: azami skills show member
      席が分からないとき: azami member show
      対応するskillを読み込み済みなら、読み直す必要はありません。

cli-agent-footer =
    エージェントの方へ
      コーディネーター（チームの調整役）: azami skills show coordinator
      メンバー: azami skills show member
      席が分からないとき: azami member show
      対応するskillを読み込み済みなら、読み直す必要はありません。

cli-error-explicit-team-seat-unavailable = 一致する現在の席がありません。元の Team が終了している場合は、管理者に { $command } で記録の確認を頼んでください。打ち直すときは元の Team を指定してください。

cli-error-member-reconnect-required = 席がまだ以前の窓を指しています。この会話で席をつなぎ直してから、元のコマンドを実行してください。

cli-error-missing-target = { $flag } に空でない対象を指定してください。

cli-error-conflicting-target = 位置引数と { $flag } の対象が一致していません。

cli-error-task-create-stdin-not-supported = Task の詳細は --summary に書き、標準入力は空にしてください。

cli-option-team = 稼働中の Team の正確な名前か、不変の Team ID で選びます。

cli-option-move-entry = ROLE=MEMBER の形で Member を移動先の Role に移します。

cli-error-reserved-member-id = Member ID の self と coordinator は大文字と小文字にかかわらず予約されています。別の ID を指定してください。

cli-option-operator = Operator の権限を明示して実行します。
cli-option-machine = 不変の機械 ID で絞り込みます。
cli-repair-missing-subcommand = このコマンドのヘルプから動詞を選んでください。

cli-root-shape = azami <物> <動詞>
cli-details-team = 対象と権限: --team は稼働中の Team の名前か不変 ID を受け付けます。Member 操作の既定は自分の席です。rename、close、abandon-input には対象の不変 Team ID が必要です。--operator は対応する操作だけで使います。list は閲覧できる Team を機械 ID で絞れます。
cli-details-member = 対象と権限: --member は相手を選び、実行する席は選びません。show の既定は自分の席です。--team で Team を絞り、add、delete、move の対象は明示してください。
cli-details-task =
    対象と権限: --team は自分の席の Team を選びます。list は自分への依頼を表示します。コーディネーター席では、list は Team の未完了 Task を表示し、wait は Task ID を省くとその全件を待ちます。write と read の --task 省略は自分の未完了 Task が1つの場合だけです。create の宛先と、close、cancel の Task ID は明示してください。

    すでに届いた報告を読み返すには、一覧に出た Task ID を TASK に指定します。
      azami task list --team TEAM
      azami task read TASK --team TEAM
cli-details-message = 対象と権限: --team は送受信に使う自分の席を選びます。別の Team への宛先は、その Team のコーディネーターです。read では自分が送信または受信したメッセージを読めます。
cli-details-pane = 対象と権限: list は自分の席から閲覧できる窓を一覧表示します。--machine で機械 ID を選べます。管理者として見るには --operator を使います。
cli-details-skills = 対象と権限: show は役割を指定してオフラインで読めます。導入、状態確認、削除は手元のファイルを対象にします。azami help setup を参照してください。
cli-error-hook-ownership-conflict = { $path } にある既存の受領フックを Azami が確認できませんでした。設定を確認し、不要と確かめた項目だけを取り除いてから azami hooks install を再実行してください。
cli-error-service-executable-unavailable = 保存済みの Worker 実行ファイルを { $path } で利用できません。同じ場所に実行可能なファイルを戻してから azami worker install を再実行してください。登録とプロセスはそのままです。

cli-service-delivery-child = 配送を担当する Worker の PID
cli-service-activation-pending = 確定した Worker の切り替えが完了していません。
cli-service-receipt-intake-fault = Worker ホストが hook の受け取り記録を保存できませんでした。

cli-option-new-role = 新しい Role と最初の Member の席を追加します。組ごとに --new-role ROLE@LABEL を指定します。
cli-error-member-add-role-exists = その Role はすでにあります。新しい Role ID を選ぶか、既存の空き Role には --new-role なしで member add を使ってください。
cli-team-added-roles = 追加した Role: { $roles }
cli-team-vacant-roles = 空いている Role: { $roles }
picker-role-added = （追加した Role）

cli-join-existing-node = { $origin } に登録済みの Worker があります。Node ID は { $node } です。
cli-join-no-active-seats = この Node に稼働中のチームの席はありません。
cli-join-active-team = チーム { $team } に、この Node の席が { $count } つあります。
cli-join-impact-unknown = { $origin } に既存の登録があります。Node と席を確認できませんでした。置き換える前に Operator に確認してください。
cli-error-worker-replacement-required = 置き換える前に Task を片づけ、必要に応じて席を外すか移してください。同じ登録を使うには azami worker recover SERVER を実行してください。確認なしで置き換える場合は join に --replace を付けてください。
cli-join-confirm-replacement = 既存の登録を置き換えますか。続けるには yes と入力して Enter を押してください。登録を保つには Enter だけを押してください（入力は表示されません）。
cli-join-replacement-completed = Worker の登録を保存しました。既存の Task と席を片づけた後、以前の Node の取り消しを Operator に依頼してください。
cli-join-revoke-old-node = 以前のサーバーに対して { $command } を実行し、Operator のトークンを標準入力で渡してください。
cli-join-revoke-unknown-node = { $origin } の以前の Node を確認し、azami worker revoke SERVER NODE を実行して Operator のトークンを標準入力で渡してください。
cli-error-worker-enrollment-busy = 別の登録または復旧が進行中です。完了してからやり直してください。
cli-option-replace = 既存の Worker 登録を明示的に置き換えます。
cli-error-worker-input-empty = 入力が空です。コマンドのヘルプに従い、ペアリング入力または Operator トークンを標準入力に渡してください。
cli-error-worker-stdin-unreadable = Worker の入力を標準入力から読み取れませんでした。入力元のファイルやパイプを読み取れるか確認し、やり直してください。
cli-error-worker-input-encoding = 標準入力の Worker 入力が正しい UTF-8 ではありません。元のペアリング入力または Operator トークンをコピーし直し、最初の行だけを渡してください。
cli-error-worker-input-too-long = Worker 入力の最初の行が上限の 4 KiB を超えています。ペアリング入力または Operator トークンだけを標準入力に渡してください。
cli-error-worker-pairing-terminal = Worker のペアリングでは、一度だけ使う秘密の値を表示するため、標準出力に端末が必要です。端末で標準出力をリダイレクトせず、--json を外して実行してください。
cli-error-worker-node-id = Node ID は空にできず、16 進数字だけを使えます。ペアリングの出力か Worker の状態表示にある Node ID を使ってください。
cli-worker-enrolled = Worker Node { $node } を { $origin } に登録しました。
cli-worker-recovered = Worker の登録を確認し、サーバーのアドレス { $origin } を保存しました。
cli-worker-revoked = { $origin } に Worker Node { $node } の有効な登録はありません。
cli-hook-settings-updated = { $path } に受領フックを設定しました。
cli-hook-settings-current = { $path } の受領フックは設定済みです。

cli-service-admission-awaiting-child = Worker の起動を待っているため、配送はまだ始まっていません。
cli-service-admission-connecting = Worker がサーバーに接続するまで配送を待っています。
cli-service-admission-server-unavailable = サーバーとの接続を待っています。Worker が再接続するまで配送受付を一時停止しています。
cli-service-admission-server-incompatible = Worker とサーバーが配送やペイン確認に必要な機能に対応していないため、配送できません。双方のバージョンと下の Worker ログを確認してください。
cli-service-admission-preparing-observations = Worker が利用できるペインを確認するまで配送を待っています。
cli-service-admission-observation-failed = Worker がペインを確認できず、配送を一時停止しています。Herdr が動いていることを確認し、下の Worker ログを調べてください。
cli-service-admission-child-ready = Worker の起動を確認しているため、配送はまだ始まっていません。
cli-service-admission-origin-mismatch = 実行中の Worker とサービスでサーバーのアドレスが異なるため、配送できません。保存済みの Worker 設定と下のログを確認してください。
cli-service-admission-retirement-unsupported = 配送受付を一時停止しています。サーバーは Worker の安全な入れ替えに必要な機能に対応していません。下に表示されたコマンドで Worker ログを確認してください。
cli-service-admission-retirement-check-waiting = 以前の Worker は配送を停止しました。新しい Worker はサーバーが準備できるまで待っています。
cli-service-admission-receipt-failed = サービスが Worker を受領記録の保存先に接続できなかったため、配送を一時停止しています。下の Worker ログを確認してください。
cli-service-admission-open-not-sent = サービスが Worker に配送の開始を依頼できませんでした。下の Worker ログを確認してください。
cli-service-admission-awaiting-confirmation = 配送を開始できるという Worker の応答を待っています。
cli-service-admission-confirmation-timeout = Worker が期限内に配送開始の確認を返さなかったため、配送を一時停止しています。下の Worker ログを確認してください。
cli-service-admission-confirmation-failed = Worker から配送開始の有効な確認を受け取れなかったため、配送を一時停止しています。下の Worker ログを確認してください。
cli-service-admission-open = Worker は配送できる状態です。
cli-service-admission-child-disconnected = サービスと Worker の配送プロセスとの接続が切れたため、配送を一時停止しています。下の Worker ログを確認してください。
cli-service-admission-activation-pending = 新しい Worker への切り替えを確認するまで配送を一時停止しています。
cli-service-admission-stopping = Worker サービスの停止処理中は配送を一時停止します。

cli-delivery-check-worker = 次の操作の前に、届け先の機械で { $command } とログを確認してください。
cli-delivery-check-compatibility = 届け先の機械で { $command } を確認し、Worker とサーバーのバージョンが配送に対応しているか確かめてください。
cli-delivery-wait-maintenance = Worker のメンテナンスが終わったら Task を確認してください。自動復旧を利用できる場合は azami が再提示します。
cli-delivery-wait-capacity = 元の配送を保留したままお待ちください。空きができ、自動復旧を利用できる場合は azami が再提示します。
cli-delivery-check-executable = 届け先の機械で { $command } を使い、Worker が保存済みの PATH で Codex を見つけられるか確認してください。
cli-delivery-check-agent = 届け先のペインで動いているエージェントを直接確認してください。その機械で { $command } を使って Worker ログを確認できます。
cli-delivery-check-codex-store = 届け先の機械で { $command } から Worker が使う Codex を確認します。同じ保存先を使う Codex で窓を開き、席を確かめてください。
cli-delivery-check-socket = 届け先の機械で { $command } から Worker ログを確認し、届け先のセッションがネイティブソケットを開いているか確かめてください。
cli-hook-settings-removed = { $provider }: 管理対象の受領フックを削除しました。
cli-hook-settings-absent = { $provider }: 管理対象の受領フックは見つかりませんでした。

cli-command-message = 確認済みの Member の席の間で、非公開のメッセージをやり取りします。
cli-command-message-write = 最大 16 KiB の UTF-8 本文を標準入力から送るか、以前の書き込みを照合します。
cli-command-message-list = 自分が送った Message と、記録されている最新の配送状況を表示します。
cli-option-message-list-sent = 送信済みの Message を一覧表示します。
cli-option-message-list-undelivered = 配送待ちか、配送の成否が不明な Message だけを表示します。
cli-command-message-read = 受信メッセージのうち最新の1件を読みます。受信履歴には --history、特定のメッセージには ID を指定します。サーバーが本文を削除した後も、出力は会話履歴や保存ファイルに残ることがあります。
cli-example-message-write =
    コーディネーターは、別 Team のコーディネーターへの宛先を azami team list の team_name または team_id 列から選べます。
    位置引数に宛先 Team の名前か ID を指定します。--team は自分の送信元 Team を選びます。
    送信: azami message write target < message.txt
    保存した宛先や、名前が coordinator または member の Team には Team ID を使います。azami message write run:target < message.txt
    自分以外の全コーディネーターへ: azami message write --all < notice.txt（Operator は --operator を足すと全員に送れます）。
    同じ Team の役名に新しい Message を送る: azami message write member lead --team TEAM < message.txt
    azami message read に表示された送り主に返信する: azami message write member --member-id MEMBER_ID --team TEAM < reply.txt
    ほかの宛先の役名と Member ID は azami member list --team TEAM で確認できます。
    送信結果の照合: azami message write --team run:source -c COMMAND </dev/null
cli-example-message-read =
    席から読む: azami message read 1a2b3c4d
    別 Team への返信は、左側に表示された送信元 Team ID を宛先に指定します。
    azami message write run:original-source < reply.txt
    返信先はその Team のコーディネーターです。同じ Team の送り主へ返信するには、表示された送信元 Member ID を使います。azami message write member --member-id MEMBER_ID --team TEAM < reply.txt
cli-example-team-list-message =
    team_name と team_id 列の値を azami message write の宛先に指定できます。
    coordinator_node_id が空欄の Team には、メッセージを受け取るコーディネーターの席がありません。
cli-option-message-page-size = 履歴の1ページに 1〜50 件を返します。履歴の既定は 20 件です。
cli-option-message-destination = 宛先の Team 名か ID、coordinator、または member に続けて役名か Member ID を指定します。
cli-option-message-member = 宛先を正確な役名または Member ID で指定します。
cli-option-message-id = 完全な Message ID か16進8桁を指定して1件を読みます。省略すると受信した最新の1件を読みます。
cli-option-message-command-id = 元の送信時と同じ権限で Command ID を照合します。記録済みの送信は、元の送信者なら 8 桁の 16 進数でも照合できます。宛先を省き、標準入力は </dev/null にします。新規送信では --command-id を外してください。
cli-message-lookup-with-write-input =
    メッセージは送信されていません。--command-id は以前の書き込みの照合専用で、宛先や本文の入力と一緒には使えません。
    本文を送るには --command-id を外してください。
        azami message write DESTINATION --team=TEAM < message.txt
    照合には元の Team と Command ID を使ってください。
        azami message write --team=TEAM --command-id=COMMAND </dev/null
cli-message-invalid-destination = 宛先には Team 名か Team ID を指定してください。同じ Team の Member へ送るには、member に続けて役名を指定するか、member と --member-id で完全な Member ID を指定します。
cli-message-invalid-input = 宛先と必要な指定を確認してください。照合には元の Team と Command ID を使い、標準入力は端末か null デバイスにします。
cli-message-body-blank = 本文が空白だけです。標準入力に空でない UTF-8 本文を渡してください。
cli-message-body-too-large = 本文が 16 KiB を超えています。UTF-8 本文を短くしてから送信してください。
cli-message-body-encoding = 本文が正しい UTF-8 ではありません。変換してから送信してください。
cli-message-body-unreadable = 本文を読み取れませんでした。標準入力のファイルやパイプを確認してください。
cli-message-secret = 資格情報の形式に一致する文字列があります。その部分を取り除いてから送信してください。
cli-message-source-required = 稼働中の Team に確認済みの Member の席が必要です。着席した窓で実行し、複数の席がある場合は Team を指定してください。
cli-message-destination-unavailable = 宛先が存在しない、未着席、または終了済みか権限外の Team にいる可能性があります。権限のある範囲で現在の宛先を確認してください。
cli-message-cross-team-coordinator-required = 別の Team に直接送信できるのはコーディネーターだけです。自分の Team のコーディネーターにメッセージの転送を頼んでください。
cli-message-destination-changed = 書き込み前に確定済みの宛先が変わりました。送信するか判断する前に、現在の宛先を確認してください。
cli-message-team-address-advice = 別の Team への連絡は、自分の Team のコーディネーターに頼んでください。同じ Team の着席中の Member へは直接送れます。
cli-message-conflict = Command ID が記録済みの送信内容と一致しません。元の結果を照合してください。
cli-message-unknown = サーバーが記録したか確認できませんでした。再送するか判断する前に照合してください。
cli-message-unavailable-outcome = 元の結果を確認できませんでした。すでに記録された可能性があります。再送するか決める前に、権限のある連絡手段で宛先に確認してください。
cli-message-not-recorded = 記録されていません。送り直してください。
cli-message-not-found = この Member は指定のメッセージを利用できません。確認済みの席で受信箱を読んでください。
cli-message-lookup-full-id-required = 短い参照から送信記録を特定できません。送信結果にある完全な Command ID を使い、元の Team または Operator モードを指定してください。
cli-message-full-id-required = 短い Message 参照を使えません。元の Team を選び直し（分からなければ送り主に確認し）、azami message read --team TEAM --history --json で受信一覧を開いてください。必要なら次のページに進み、完全な Message ID を指定してください。
cli-message-page-invalid = このページトークンは現在の受信箱で使えません。最初のページから読み直してください。
cli-message-rate-after = 送信回数の上限に達し、記録されませんでした。新たに送るか判断する前に、少なくとも { $seconds } 秒待ってください。
cli-message-rate = 送信回数の上限に達し、記録されませんでした。新たに送るか判断する前に待ってください。
cli-message-capacity = 容量の上限に達し、記録されませんでした。メンテナンスで容量が空いてから、新たな送信を検討してください。
cli-message-pending = 結果は未確定です。準備の期限まで最大 { $seconds } 秒です。再度照合してください。
cli-message-incompatible = サーバーはこの操作に対応していません。クライアントとサーバーの版を確認してください。
cli-message-exact-recipient-unsupported = 接続先の Azami Server は --member-id に対応していません。Operator に Member ID の完全一致指定に対応した版へ Server を更新してもらい、更新後に元のコマンドを実行してください。次のコマンドで手元の CLI のバージョンを確認できます。
cli-message-lookup-connection = 照合でサーバーの応答を確認できませんでした。書き込みの成否は不明です。
cli-message-connection = 有効なサーバー応答を確認できませんでした。接続とコマンドのヘルプを確認してください。
cli-message-recorded = メッセージを記録しました
cli-message-notice = 窓への通知
cli-message-delivery-waiting = 待っている
cli-message-delivery-handed-off = 窓に渡した
cli-message-delivery-codex-queued = Codex の列に入れました
cli-message-delivery-codex-awaiting-pickup = 会話が読み始めるのを待っています
cli-message-delivery-codex-queued-reason = 今の作業が終わると順に読みます
cli-message-delivery-started = 読み始めた
cli-message-delivery-unknown = 分からない
cli-message-sent-unsupported = この Server はまだ送信済みの一覧に対応していません。
cli-message-sent-unconfirmed = 一覧では未確認
cli-message-sent-none = 該当する送信済み Message はありません。
cli-message-sent-remaining = このほかに未達の宛先が { $count } 件あります。
cli-message-recipient-can-read = 本文の保存期限内であれば、受信者は確認済みの席で azami message read を実行して読めます。通知の状態は次のコマンドで確認できます。
cli-message-none = 受信したメッセージはありません。
cli-message-expired = サーバーに保存された本文は期限切れです。
cli-message-continue = 続きを読むには
worker-team-message = 非公開メッセージ · { $address }
    { $command }
cli-message-notice-pending = 宛先の窓への通知を待っています。
cli-message-notice-capacity = 通知の待ち行列が満杯のため省略しました。
cli-message-notice-expired = 通知の期限が切れました。
cli-message-notice-suppressed = 指定した席が現在の席と合わないため省略しました。
cli-message-notice-deferred = Worker が通知を送れませんでした。
cli-message-notice-received = Worker が窓への受け渡しを確認しました。
cli-message-notice-turn-started = 窓で会話が始まった記録があります。
cli-message-notice-unknown = 窓への入力は許可されましたが、受け渡しは未確認です。
cli-message-notice-unavailable = 通知の記録を確認できません。
cli-message-notice-short-pending = 通知待ち
cli-message-notice-short-capacity = 枠不足
cli-message-notice-short-expired = 期限切れ
cli-message-notice-short-suppressed = 席変更
cli-message-notice-short-deferred = 通知不可
cli-message-notice-short-received = 引き渡し済み
cli-message-notice-short-turn-started = ターン開始済み
cli-message-notice-short-unknown = 未確認
cli-message-notice-short-unavailable = 記録なし
cli-message-announcement-read = 受信者は確認済みの席で azami message read を実行できます。
cli-message-notice-binding-changed = 保留中です。観測された窓またはセッションが宛先の席と一致しません。
cli-message-notice-observation-unavailable = 保留中です。宛先の窓とセッションを観測できません。
cli-message-notice-retrying = 保留中です。Worker が通知を再試行できるのを待っています。
cli-message-notice-short-binding-changed = 保留（席と不一致）
cli-message-notice-short-observation-unavailable = 保留（観測なし）
cli-message-notice-short-retrying = 保留（再試行待ち）
cli-message-notice-follow-up = 別の手段で連絡するか、相手の Operator に azami team show --operator --team { $team } で席を確認してもらってください。
cli-message-announcement-follow-up = 別の手段で対象の宛先に連絡するか、相手の Operator に席を確認してもらってください。
cli-message-body-missing = 台帳にメッセージの記録はありますが、保存期限前の本文が見つかりません。Server の管理者に台帳とバックアップの確認を依頼してください。
cli-message-recorded-output = Server はメッセージを記録しましたが、標準出力に受領結果を書けませんでした。案内の照合コマンドで、再送せずに受領結果を確認してください。
cli-error-invalid-team-selector = 稼働中の Team の正確な名前か、run: で始まる不変の Team ID を指定してください。
cli-error-team-create-inspect-owner = 新しい Team に確認済みの席がない場合は、所有する Operator に、本人の端末から同じ Team ID を --operator 付きで確認するよう依頼してください。
cli-error-team-name-invalid = 名前は小文字の ASCII 英数字で1〜63バイトとし、区切りにはハイフンを1個ずつ使ってください。
cli-error-team-name-conflict = この Operator の別の稼働中の Team が同じ名前を使用しています。別の名前を選んでください。
cli-error-team-name-not-found = この名前に一致する、参照可能な稼働中の Team がありません。
cli-error-team-name-ambiguous = 参照可能な Team が複数あります。位置引数か --team を候補の ID に置き換えてください。両方を書く場合は同じ ID にそろえてください。
cli-error-team-name-ambiguous-candidates = 参照可能な Team が複数あります。位置引数か --team を候補の ID に置き換えてください。両方を書く場合は同じ ID にそろえてください。候補: { $candidates }
cli-error-team-target-id-required = 書き込みは送信されていません。Team を ID で確認してください。以前の試行を調べる場合は、その試行の Team ID と Command ID を使ってください。元の ID が分からなければ記録を確認してください。
cli-error-team-rename-authority-lost = 元のコーディネーターの席では認可できません。所有する Operator に、ご自身の端末で確認するよう依頼してください。
cli-error-team-rename-unknown = Command ID { $command } の結果は未確認です。元の Team ID、Command ID、資格の種類、新しい名前で照合してください。現在の名前だけでは確定を判断できません。
cli-team-name = Team 名: { $name }
cli-error-operator-create-origin-required = 接続先が設定されていません。この機械の Worker と同じ接続先でよければ、下のコマンドを実行してください。
cli-run-renamed = Team { $run } の名前を変更しました（Command ID { $command }）。
cli-named-team-recorded = Team { $name }（{ $run }）を Command ID { $command } で記録しました。
worker-delivery-input-refused = Worker は { $stage }（{ $reason }）で入力前に停止しました。次の操作の前に { $command } で配送記録を確認してください。
worker-delivery-admission-unconfirmed = 再送せず、{ $command } で確認してください。{ $stage }（{ $reason }）で入力の許可を確認できませんでした。
worker-delivery-outcome-recorded = 再送せず、{ $command } で確認してください。この配送の結果は記録済みです。
worker-delivery-payload-too-large = メッセージが Codex の入力サイズ上限を超えています。{ $command } で配送記録を確認し、届け先の機械で { $worker } を実行してください。
worker-delivery-input-stage = { $stage ->
    [bind_session] セッションの関連付け
    [begin_input] 入力許可の取得
   *[before_input] ネイティブ入力直前の確認
}
worker-delivery-input-reason = { $reason ->
    [delivery_deadline_expired] 配送期限を過ぎました
    [deadline_expired] ネイティブ入力の期限を過ぎました
    [client_outcome_unknown] Server の確かな応答がありません
    [ledger_command_conflict] 以前の関連付けが記録されている可能性があります
    [delivery_input_already_admitted] 前の試行で入力が許可されています
    [session_mismatch] 観測したセッションが固定した宛先と一致しません
    [rejected_before_input] エージェントに入力を送る前に処理が失敗しました
    [unavailable] エージェントに直接入力できなくなりました
   *[other] { $reason }
}

herdr-picker-tab-picker = 席の選択
herdr-picker-tab-teams = チーム
herdr-picker-tab-settings = 設定
herdr-picker-tab-controls = ←→ タブ
herdr-picker-tabs-help = q 閉じる
herdr-picker-draft-help = ↑↓ 窓  e 役割  ↵ 編成  l 場所  r 更新  f 定義  n 名前  q 閉じる
herdr-picker-seated-help = ↑↓ 窓  l 場所  r 更新  q 閉じる
herdr-picker-place-nearby = このワークスペースとリポジトリ
herdr-picker-place-elsewhere = この機械のほかの場所
herdr-picker-place-remote = ほかの機械
herdr-picker-seat-team = チーム
herdr-picker-untitled-tab = 名前のないタブ
herdr-picker-activity-idle = 空き
herdr-picker-activity-working = 作業中
herdr-picker-activity-blocked = 人の確認待ち
herdr-picker-activity-unknown = 不明
herdr-picker-source-unavailable = この窓からはチームを作成できません。R で席の情報を更新できます。
herdr-picker-edit-help = ↵ 適用
herdr-picker-review-help = q 戻る
herdr-picker-review-resize = すべての席を確認できるよう、窓を広げてください。
herdr-picker-teams-help = ↑↓ 選択  ↵ 詳細  r 更新  m 続き  q 閉じる
herdr-picker-file = チームの定義ファイル
herdr-picker-name = チーム名
herdr-picker-team-id = チーム ID
herdr-picker-roles = 役割
herdr-picker-coordinator = コーディネーター
herdr-picker-ready = 準備完了
herdr-picker-identity-pending = 識別待ち
herdr-picker-stale = 観測が古い
herdr-picker-unavailable = 観測なし
herdr-picker-observed = 観測あり
herdr-picker-vacant = 空席
herdr-picker-no-panes = 窓の観測がありません。Worker の接続を確かめて R を押してください。
herdr-picker-pending-help = この窓のエージェントを一度操作し、R を押してください。
herdr-picker-stale-help = この窓の Worker の接続を確かめて R を押してください。
herdr-picker-unavailable-help = この窓の Worker とエージェントを確かめて R を押してください。
herdr-picker-incompatible = サーバーがこの読み取りに対応していません。Azami の版を揃えて R を押してください。
herdr-picker-denied = この Operator に読み取り権限がありません。再試行の前に設定したアカウントを確かめてください。
herdr-picker-read-error = サーバーから一覧を読み取れませんでした。接続を確かめて R を押してください。
herdr-picker-read-timeout = ピッカーの情報を時間内に読み切れませんでした。R を押して読み直してください。
herdr-picker-roles-loading = 読み込み中
herdr-picker-roles-unread = 読めていません
herdr-picker-changed = 選んだ席の観測が変わりました。変わっていない選択は残っています。席を確認してください。
herdr-picker-file-error = 有効なチームの定義ファイルを読み込めません。F を押し、ファイルと役割の定義を確認してください。
herdr-picker-required = チームの定義ファイルと名前が必要です。F と N を使ってください。
herdr-picker-conflict = 同じ役割か窓が複数選ばれています。重複する選択を直してください。
herdr-picker-coordinator-required = コーディネーターが空席です。準備済みの窓を割り当ててください。
herdr-picker-review = 最初の着席を確認
herdr-picker-review-unseated = 空席
herdr-picker-secret = チーム名か Formation に含まれる資格情報を取り除き、下書きを確認し直してください。
herdr-picker-empty-teams = この一覧に稼働中のチームはありません。
herdr-picker-teams-unavailable = チーム一覧を取得できません。
herdr-picker-settings-readonly = 実効設定 · 読み取り専用
herdr-picker-settings-error = Azami の設定を読めません。azami config explain で確認してください。
herdr-picker-endpoint = サーバー
herdr-picker-endpoint-help = サーバーが未設定です。server_url を設定し、開き直してください。
herdr-picker-source = サーバー設定元
herdr-picker-language = 表示言語
herdr-picker-language-en = 英語
herdr-picker-language-ja = 日本語
herdr-picker-shortcut = 開くキー（Herdr の設定）
herdr-picker-shortcut-unknown = Herdr のキー設定を読み取れません。
herdr-picker-authority = 接続に使う資格
herdr-picker-operator = Operator
herdr-picker-operator-missing = 端末で azami operator save を実行し、開き直してください。
herdr-picker-operator-unreadable = Operator の資格を読めません。キーリングか資格ファイルを確認してください。
herdr-picker-operator-endpoint = Azami のサーバー URL を確認し、開き直してください。
herdr-picker-keyless = コマンドで開く　herdr plugin action invoke azami.open
herdr-picker-binding = キーを割り当てる場合は Herdr で未使用のキーに azami.open を指定してください。
cli-error-task-close-input-unresolved =
    まだ閉じられません。この Task がメンバーの窓に届いたかを確認できていません。下のコマンドで Receipt を確かめ、記録されていたら同じコマンドをもう一度実行してください。
    入力の予約期限と猶予期間が終わっても結果が不明なら、Team のコーディネーターは azami team abandon-input --help の手順で記録できます。
cli-error-task-close-input-active = 結果は届いています。入力の期限と猶予が過ぎたら、同じ task close をもう一度実行してください。
cli-delivery-deferral-history = 過去の延期記録。Task { $assignment }、Delivery { $delivery }。{ cli-delivery-reason }。
cli-service-install-unchanged = Worker は選択済みの実行ファイルで動作しています。
cli-service-install-switched = Worker を選択した実行ファイルに切り替えました。
cli-service-install-unconfirmed = Worker の切り替えを確認できませんでした。azami worker status を実行してください。
cli-service-install-left-stopped = Worker は停止したままです。

formation-recovery-waiting = Azami サーバーの応答を待っています。

herdr-picker-review-create-help = ↑↓ メッセージ  c チームを作成  q 戻る
herdr-picker-source-pane = この窓
herdr-picker-name-invalid = チーム名が無効です。N を押し、1〜63 字の小文字英数字を使い、区切りはハイフン 1 個にしてください。
herdr-picker-create-connect = この窓の Worker に接続できません。azami worker status を確認し、R を押してください。
herdr-picker-create-window = 開いた窓を使えません。空いている準備済みの窓で開いてください。
herdr-picker-coordinator-local = 「この窓」にコーディネーターを割り当て、もう一度確認してください。
herdr-picker-create-name-conflict = チームを作成できません。名前が使われています。N を押して別の名前にしてください。
herdr-picker-create-changed = 窓が変わったか使用中のため作成できません。R を押し、席を確認し直してください。
herdr-picker-create-denied = Worker または窓の権限が無効です。azami worker status を確認し、開き直してください。
herdr-picker-create-connection = サーバーに接続できず作成できません。azami worker status を確認し、R を押してください。
herdr-picker-create-refused = 作成が拒否されました。Formation と選んだ窓を見直し、もう一度確認してください。
herdr-picker-created = チームを作成しました
herdr-picker-prompt-unconfirmed = 案内が届かなければ、azami skills show coordinator を読むよう頼んでください。
worker-picker-coordinator-guide =
    登録済み Worker がチーム { $run } を作成しました。あなたはコーディネーターです。
    まず `azami skills show coordinator` を読んでください。
herdr-picker-unknown = チームの作成結果を確認できません
herdr-picker-unknown-next = 別のチームを作る前に、このチーム ID を確認してください。
herdr-picker-unknown-help = ↵ 元の結果を確認  q 閉じる

cli-message-audience-limit = 記録は0件です。稼働中の Team が64件、または着席済みのコーディネーターが32人を超えています。{ $advice }
cli-message-announcement-recorded = メッセージを { $count } 件記録しました。
cli-message-announcement-skipped-unseated = 司令塔の席が無いので送らなかった Team: { $teams }
cli-message-announcement-no-separate-notice = Message 記録済み。個別通知なし（この Team で読めます）。
cli-message-operator = Operator
cli-message-announcement-relay = コーディネーターに中継を頼んでください。
cli-message-announcement-individual = 一覧で確認し、Team ごとに送ってください。
worker-team-message-operator = Operator
worker-team-announcement = お知らせ · { $address }
    { $command }
cli-message-audience-empty = 記録は0件です。お知らせを受け取れるコーディネーターがいません。
cli-message-announcement-expired = 記録は0件です。準備は期限切れで閉じました。書き直す前に宛先を確認してください。
cli-message-announcement-response-too-large = 記録は0件です。結果が通信の上限を超えます。{ $advice }

cli-command-member-rebind = エージェントの会話が変わった Member の席を立て直します。
cli-command-member-reconnect = 同じペインで Claude Code を起動し直した後、自分の席をつなぎ直します。
cli-member-rebind-preview = 新しい会話にこの Member の席と、有効期限内の非公開 Message を読む権限が移ります。
cli-member-rebind-other-team-seats = 他の Team の席:
cli-member-rebind-no-candidates = 確認済みの候補がありません。Member の Worker で新しい会話を始め、候補を表示し直してください。
cli-member-rebind-restored = 立て直した席
cli-member-rebind-unsent = 入力を送り直さなかった Task
cli-member-rebind-continue = 立て直した Member の席から Task を確認してください
cli-error-member-rebind-ineligible = 新しい席を確かめられませんでした。参照の期限が切れたか、元の会話がまだ動いているか、選んだ席や観測が変わりました。
cli-error-member-rebind-target-not-found = この Team に、指定された Member ID または Role ID に一致する着席済みの Member はいません。Member と Role を確認してからやり直してください。
cli-error-member-rebind-unknown = Command ID { $command } の結果は未確認です。もう一度立て直す前に、読み取り専用の照合コマンドで結果を確認してください。
cli-member-rebind-registered = 後継の Delivery を登録しました。登録時点では入力は未確認です。現在の配送状態を確認してください
cli-option-reconcile = 元の Command ID と確認済みの TARGET で、書き込みをせずに結果を確かめます。不変のチーム ID を指定してください。
cli-member-rebind-owner-preview = 新しい会話に、このコーディネーターのチーム管理権限と、有効期限内の非公開 Message を読む権限が移ります。
cli-member-rebind-messages = 立て直したコーディネーターの席から、保持されている非公開 Message を確認してください
cli-member-rebind-owner-no-candidates = 同じ窓に確認済みの候補がありません。Worker が現在のローカル会話を確かめてから、候補を表示し直してください。
cli-error-coordinator-recovery-needs-owner = コーディネーターが席を失った場合は、そのチームを所有する Operator に member rebind --operator での復旧を頼んでください。
cli-option-rebind-target = 候補一覧が示す 8 桁の確認用参照を 5 分以内に指定します。省くと候補を表示します。
cli-option-rebind-team = チームを名前か不変の ID で指定します。--operator では不変の ID が必要です。
cli-option-rebind-operator = チームを所有する Operator としてコーディネーターの席を復旧します。
cli-option-rebind-command-id = Command ID を指定します。--operator を付けて TARGET を省くと、書き込まずに同じ ID の結果を確認します。

cli-command-agent = この端末で対話型エージェントを起動します。
cli-command-agent-run = この端末で Azami の管理下に Claude Code または Codex を起動します。Codex はこの起動専用の App Server を使います。
cli-option-agent-run-arguments = -- より後の引数を Codex に渡します。
cli-command-config-plugin = 同梱の連携機能とエージェント用の skill を管理します。
cli-command-plugin-enable = 指定した連携機能を有効にするか、設定を修復します。
cli-command-plugin-disable = 指定した連携機能を無効にします。登録は保持します。
cli-command-plugin-remove = 指定した連携機能の管理対象の登録を削除します。
cli-error-agent-launch-failed = Azami が管理するエージェントを起動できませんでした。
cli-error-managed-restart-pending = この席の再起動が保留中です。新しい仕事を渡す前に結果を照会してください。
cli-service-managed-restart-reserved = 新しい会話への再起動を予約しました。このコマンドを照会すると進み具合が分かります。
cli-service-managed-restart-claimed = 端末が再起動を引き受けました。このコマンドを照会して結果を確認してください。 親プロセスを失った場合は同じ Command ID で照会し、結果が不明のままなら azami member delete で旧い席を退役できます。
cli-service-managed-restart-seated = 新しい会話が元の Role の席に着きました。
cli-service-managed-restart-unseated = 再起動後の新しい席を確認できませんでした。端末と Team を確認してください。
cli-service-managed-restart-closed = 新しい会話が始まる前に予約を閉じました。
cli-service-managed-restart-missing = この Member と Team に一致する再起動の記録はありません。
cli-service-managed-restart-no_start = 親プロセスが Claude Code を起動しなかったことを確認しました。
cli-error-managed-child-running = この Member の端末で Claude Code が動いています。作業を保存するか終えてから Claude Code を終了し、再起動を頼んでください。
cli-error-managed-parent-unavailable = 管理対象の端末が終了後に待機していることを確認できません。端末と azami worker status を確認してください。
cli-error-managed-restart-work-unresolved = この席に未完了の仕事か結果不明の配送入力があります。Team を確認し、仕事か配送を解決してから再起動してください。
cli-details-agent = 対象と権限: agent run は今の端末で Claude Code を起動します。Team の席は不要です。
cli-command-member-restart = 利用者が Claude Code を終了した後、新しい会話を開きます。
cli-option-restart-command-id = 選んだ Team の元の依頼を照会します。新しい会話は起動しません。

cli-command-operator = 設定したサーバーの Operator トークンを手元で管理します。
cli-command-operator-save = 標準入力からトークンを読み、設定したサーバー用に保存します。端末での入力は表示しません。
cli-command-operator-forget = 設定したサーバー用に保存したトークンを削除します。
cli-operator-saved = { $origin } の Operator トークンをキーリングに保存しました。
cli-operator-saved-cleanup-unconfirmed = { $origin } の Operator トークンをキーリングに保存しました。古い保護ファイルの片付けは未確認です。キーリングに保存された値を読み出せないときは古い値が選ばれる場合があります。キーリングへのアクセス、HOME または絶対パスの XDG_DATA_HOME、保存先を確認してから azami operator save を再実行してください。
cli-operator-saved-protected-file = { $origin } の Operator トークンを保護ファイルに保存しました。キーリングに再びアクセスできると、古いキーリングの値が優先される場合があります。置き換えるには、キーリングにアクセスできるセッションで azami operator save を実行してください。
cli-operator-forgotten = { $origin } の保存済み Operator トークンをキーリングと保護ファイルから削除しました。
cli-error-operator-token-invalid = 空白や制御文字を含まないトークンを入力してください。
cli-error-operator-credential-save-unconfirmed = キーリングへの保存を確認できませんでした。再試行する前にキーリングを確認してください。
cli-error-operator-credential-save-failed = Operator トークンを保存できませんでした。キーリングへのアクセスと、手元の資格情報の保存先の権限を確認してください。
cli-error-operator-keyring-removal-unconfirmed = 保護ファイルは削除済みです。キーリングからの削除は未確認です。キーリングにアクセスできるセッションで azami operator forget を再実行してください。
cli-error-operator-file-removal-unconfirmed = キーリングは削除済みです。保護ファイルの削除は未確認です。HOME または絶対パスの XDG_DATA_HOME と保存先を確認し、azami operator forget を再実行してください。
cli-error-operator-credential-forget-unconfirmed = キーリングと保護ファイルの両方で削除は未確認です。HOME または絶対パスの XDG_DATA_HOME と保存先を確認し、キーリングにアクセスできる状態で azami operator forget を再実行してください。

cli-error-macos-keychain-save =
    Operator トークンを保存できませんでした。{ $stage ->
        [open] 既定のキーリングを開く
        [find] 項目を検索する
        [add] 項目を追加する
       *[update] 項目を更新する
    }段階で失敗しました（OSStatus { $status }）。{ $cause ->
        [interaction_denied] macOS が対話を許可しませんでした。既定のキーチェーンのロックを確認し、macOS にログインしている端末からやり直してください。
        [missing_default] 普段の macOS アカウントと通常の HOME、既定のキーチェーンが使える端末で実行してください。
        [authentication_failed] キーチェーンの認証に失敗しました。既定のキーチェーンのロック状態と、macOS の認証要求を確認してください。
        [permission_denied] macOS がアクセスを拒否しました。この Azami プロセスにキーチェーンとその項目へのアクセス権限があるか確認してください。
        [cancelled] キーチェーンの要求がキャンセルされました。端末でやり直し、macOS の確認画面に応答してください。
       *[other] このセッションからキーリングを利用できるか確認してください。
    } { $registration ->
        [true] その後、同じコマンドで登録を再開してください。
       *[false] 再試行する前に azami config explain で選ばれる資格情報を確認してください。
    }

worker-continuation-moved = Azami は { $address } の席を使用中の Claude の会話ブランチに移しました。
worker-continuation-conflict = 使用中の Claude の会話ブランチには別のメンバーがいるため、Azami は { $address } の席を維持しました。
cli-message-notice-retrying-codex-thread-missing = 再試行待ちです。Worker の Codex の保存先に窓のセッションが見つかりません。
cli-message-notice-expired-codex-thread-missing = 再試行の期限が切れました。Worker の Codex の保存先に窓のセッションが見つかりませんでした。
cli-message-notice-deferred-codex-thread-missing = Worker の Codex の保存先に窓のセッションが見つかりませんでした。
cli-message-notice-short-retrying-codex-thread-missing = 再試行待ち（Codex セッションなし）
cli-message-notice-short-expired-codex-thread-missing = 期限切れ（Codex セッションなし）
cli-message-notice-short-deferred-codex-thread-missing = Codex セッションなし

cli-command-setup = ローカルのエージェント連携と Worker サービスを準備します。
cli-option-setup-yes = 確認せずにローカルの設定を適用します。
cli-option-setup-agent = 指定したエージェントのスキルとフックに絞ります。
cli-option-hooks-install-agent = 指定したエージェントに絞って導入します。
cli-setup-environment = 検出した環境
cli-setup-agents = エージェント
cli-setup-detected = 検出済み
cli-setup-absent = 未検出
cli-setup-skills = スキル
cli-setup-hooks = フック
cli-setup-herdr = Herdr プラグイン
cli-setup-worker = Worker サービス
cli-setup-ready = 準備完了
cli-setup-skipped = スキップ
cli-setup-disabled = インストール済み（無効）
cli-setup-deferred = Worker の登録待ち
cli-setup-failed = 失敗
cli-setup-next = 次のコマンド
cli-setup-registration = 任意の登録  ·  役割別の次のコマンド
cli-error-setup-terminal-required = setup の一覧表示と入力には端末が必要です。対話せずに設定する場合は --yes を指定してください。
cli-error-setup-input-closed = 入力が終了したためセットアップを中断しました。端末からやり直してください。導入済みの部品はそのまま使えます。
cli-error-setup-agent-unavailable = 指定したエージェントが見つかりませんでした。
cli-error-setup-herdr-failed = Herdr コマンドが失敗しました。
cli-error-setup-herdr-manifest-missing = このインストールには Azami の Herdr マニフェストが含まれていません。
cli-setup-group-claude = Claude Code
cli-setup-group-codex = Codex
cli-setup-plugins = プラグイン
cli-setup-herdr-enable = Herdr（導入して有効にする）
cli-setup-autostart = 自動起動（Worker サービス）
cli-setup-choose = インストールする項目を選択
cli-setup-controls = ↑/↓ 移動  スペース 切り替え  Enter 内容を確認  Esc 中止
cli-setup-language = 言語
cli-setup-switch-preference = Tab / ←→ 切り替え
cli-error-setup-language-save = ユーザー設定に表示言語を保存できませんでした。
cli-setup-review-title = この内容で入れる
cli-setup-review-install = インストールする部品
cli-setup-review-config = 書き込む設定（config.toml）
cli-setup-review-none = なし
cli-setup-review-controls = ↑/↓ スクロール  Enter インストールと保存  Backspace 編集  Esc 中止
cli-setup-applying = セットアップを実行しています…
cli-setup-results = セットアップの結果
cli-setup-unavailable = 確認できません
cli-setup-install-operation = インストール
cli-setup-detect-operation = 状態の確認
cli-error-setup-incomplete = 確認またはインストールできなかった部品があります。
cli-error-setup-herdr-timeout = Herdr が { $detail } 秒以内に応答しませんでした。
cli-error-setup-herdr-exit = Herdr が { $detail } で終了しました。
cli-error-setup-herdr-connection = Herdr のサービスに接続できませんでした（{ $detail }）。
cli-error-setup-herdr-status = Herdr が返したプラグイン状態の JSON が正しくありません（{ $detail }）。
cli-error-setup-herdr-io = Herdr が対象にアクセスできませんでした（{ $detail }）。

cli-command-login = 照合コードを使って Operator 資格情報を登録します。
cli-command-approve = 確認した端末からの登録内容を確認し、承認します。
cli-enrollment-origin = サーバー { $origin }
cli-enrollment-request =
    サーバー { $origin }
    承認コード { $code }
    照合句 { $phrase }
    Operator に azami approve を実行し、この画面と照合してもらってください。承認を待っています。
cli-enrollment-enter-code = 承認コード:
cli-enrollment-enter-phrase = 確認済みの要求端末の画面から照合句を読み、入力してください:
cli-enrollment-confirm = この変更を承認しますか？ [y/N]
cli-enrollment-preview =
    サーバー { $origin }
    端末のラベル（未確認） { $label }
    有効期限 { $deadline }
cli-enrollment-operator-effect = Operator に Team 管理権限を付与します。登録を承認する権限は含まれません。
cli-enrollment-worker-effect = Worker Node { $node } を登録します。
cli-enrollment-replace-effect = Node { $node } の Worker 資格情報を置き換えます。
cli-enrollment-credential-id = 資格情報 { $id }
cli-enrollment-approved = 承認しました。要求端末で登録を完了できます。
cli-enrollment-registered = { $origin } への登録が完了しました。
cli-error-enrollment-terminal-required = この登録コマンドは対話端末で実行してください。
cli-error-enrollment-origin-mismatch = 有効なサーバーのアドレスを登録先と一致させてから再実行してください。
cli-error-enrollment-https-required = コード登録には HTTPS の Server URL を指定してください。ローカルの HTTP Server を試す場合は、docs/getting-started.md の「Try a local SQLite server」にある従来のペアリング手順に従ってください。
cli-error-enrollment-https-required-windows = HTTPS のサーバー URL を使い、azami worker join SERVER --code で Operator に登録の承認を依頼してください。
cli-error-enrollment-credential-override = AZAMI_TOKEN を解除してから Operator 資格情報を登録してください。
cli-error-enrollment-store-unconfirmed = ローカルの資格情報ストアを確認し、同じコマンドで登録を再開してください。
cli-error-enrollment-worker-credential-save-unconfirmed = 資格情報マネージャーで Worker の資格情報を確認できませんでした。この Windows アカウントでのアクセスを確認し、同じ登録コマンドで再開してください。
cli-error-enrollment-slot-busy = 同じ保存先を使っている別の登録が終わるまで待ってください。
cli-error-enrollment-pending-scope = 元のスコープと置き換えオプションで登録を再開してください。
cli-error-enrollment-worker-replacement-required = 既存の Worker 登録を確認してください。Node を維持して資格情報を置き換えるには --replace を使います。
cli-error-enrollment-worker-origin-changed = 保存済みの Worker は別のサーバーに登録されています。置き換えるには、ペアリング入力を用意し、従来の worker join に --replace を付けてください。
cli-error-enrollment-worker-origin-changed-windows = 保存済みの Worker は別のサーバーに登録されています。接続先を登録時の URL に戻すか、URL の上書き設定を解除して保存済みの接続先を使い、Worker を起動してください。
cli-error-enrollment-worker-identity-unconfirmed = 資格情報を置き換える前に既存の Worker 登録を確認してください。
cli-error-enrollment-inactive = サーバーはこの登録を有効にしませんでした。
cli-error-enrollment-code-expired = コードの期限が切れました。登録コマンドをもう一度実行して、新しいコードを取得してください。
cli-error-enrollment-approval-pending = 承認はまだ保留です。要求端末を確認してください。
cli-error-code-enrollment-unsupported = このサーバーは承認コードによる登録に対応していません。
cli-error-code-enrollment-unsupported-windows = サーバーが承認コード登録に対応していません。Operator とサーバーの版を確認し、対応する HTTPS サーバーに対して azami worker join SERVER --code を実行してください。
cli-error-code-enrollment-invalid-request = サーバーが登録要求を拒否しました。
cli-error-code-enrollment-lookup-rejected = サーバーが承認または登録要求を確認できませんでした。
cli-error-code-enrollment-requester-proof-rejected = サーバーが要求元を確認できませんでした。
cli-error-code-enrollment-candidate-proof-rejected = サーバーが登録予定の資格情報を確認できませんでした。
cli-error-code-enrollment-authority-rejected = サーバーが登録要求を拒否しました。Worker を置き換える場合は、そのサーバー用に保存した Worker 資格情報を確認してください。元の登録コマンドをもう一度実行し、要求の状態を確認するか、新しいコードを申請してください。
cli-error-code-enrollment-approval-authority-rejected = サーバー設定の初期 Operator トークンを AZAMI_TOKEN に設定して azami approve を実行してください。client_token_sha256 に対応するトークンを使ってください。
cli-error-code-enrollment-intent-conflict = 保存済みの登録要求と今回の要求が一致しません。
cli-error-code-enrollment-capacity = サーバーの登録枠が埋まっています。時間をおいて再実行してください。
cli-error-code-enrollment-slow-down = 少し待ってから同じ登録操作を再実行してください。
cli-error-code-enrollment-retry-allocation = サーバーがコードを発行できませんでした。同じコマンドを再実行してください。
cli-error-code-enrollment-registry-unavailable = 登録情報を利用できません。サーバーを確認してください。

cli-setup-registration-title = Server に登録する · 任意
cli-setup-register-operator = Operator ログイン
cli-setup-register-worker = Worker の登録
cli-setup-register-both = Operator と Worker · 1 回の承認
cli-setup-register-choice = 番号を選んで進むか、Enter でスキップします。
cli-setup-register-invalid-choice = 一覧の番号を選ぶか、Enter でスキップしてください。
cli-setup-register-origin = Server の URL · Enter で既定値を確定、- を入力するとスキップ
cli-setup-register-origin-empty = Server の HTTPS URL · Enter でスキップ
cli-setup-register-resume = 単独で実行・再開するコマンド
cli-setup-register-interrupted = 登録を中断しました。インストール済みの部品はそのまま使えます。
cli-setup-review-resize = 端末を広げて確認。Esc で中止。
cli-setup-preserved = 既存の登録を維持
cli-setup-register-complete = この Server には両方の役割が登録済みです。
cli-setup-register-resuming = 登録を再開
cli-setup-not-applicable = この環境では利用できません
cli-setup-left-stopped = インストール済み・停止のまま
cli-setup-unconfirmed = Worker サービスの状態を確認できません
cli-setup-review-language-override = 今回は選んだ言語で表示し、config.toml に保存します。次回は AZAMI_LANG が優先されます。
cli-setup-service-status = Worker サービスの状態
cli-setup-not-running = インストール済み・未稼働
cli-setup-running = 稼働中・準備状態は未確認

herdr-picker-loading = 窓の一覧を取得中…
herdr-picker-herdr-unavailable = Herdr の窓の一覧を取得できませんでした。R で更新してください。
herdr-picker-herdr-mismatch = この窓と Worker の Herdr セッションが異なります。Worker が使うセッションでピッカーを開いてください。
herdr-picker-session-changed = 会話が変わりました（R で更新）
herdr-picker-session-changed-help = 窓と Server で確認できる会話が一致しません。R で更新してください。
herdr-picker-repo-unverified = リポジトリを確認できません
herdr-picker-repo-unverified-help = リポジトリを確認できない窓があります。L で表示、R で更新できます。

herdr-picker-add-help = ↑↓ 窓  space 選ぶ  e 役割  ↵ 編成  d 解散  l 場所  r 更新  n 役割名  t チーム  q 閉じる
herdr-picker-close-only-help = d 解散  r 更新  t チーム  q 閉じる
herdr-picker-close-review = チーム解散の確認
herdr-picker-close-seats = 外す席の数
herdr-picker-close-keeps-windows = 会話と窓はそのまま残り、席だけが外れます。
herdr-picker-close-announce = 解散する前にメンバーへお知らせを送ります。
herdr-picker-close-open-members = 終わっていない仕事があるメンバー
herdr-picker-close-open-tasks = 終わっていない仕事
herdr-picker-close-result-open = 報告あり・まだ閉じていない
herdr-picker-close-task-open = 進行中
herdr-picker-close-cancel-task = 報告済みの仕事を閉じてください。不要な仕事は、理由をつけて取り消すこともできます。
herdr-picker-close-input = 入力結果が確定していない仕事があります。解散する前にチームの状態を確認してください。
herdr-picker-close-new-tasks = 終わっていない仕事があります。仕事を閉じるか、不要な仕事を理由つきで取り消してください。
herdr-picker-close-unavailable = 終わっていない仕事の一覧を確認できませんでした。ここからは解散できません。
herdr-picker-close-finished = チームを解散しました
herdr-picker-close-unconfirmed = 窓へ渡ったことを確認できなかった席
herdr-picker-close-refused = チームは解散しませんでした。
herdr-picker-close-seats-changed = 席が変わりました。もう一度確かめてください。
herdr-picker-close-correction-unconfirmed = 取りやめの知らせが窓に届いたか確認できなかった席
herdr-picker-close-notice-replayed = 解散は済みました。席ごとの知らせの結果は分かりません。
herdr-picker-close-notice-unsupported = この Server は席への知らせに対応していないため、知らせていません。
cli-error-closure-seats-changed = 席が変わりました。もう一度確かめてください。
herdr-picker-close-unknown = 解散できたか確認できませんでした。同じコマンド ID で結果を確認してください。
herdr-picker-close-confirm-help = c 解散する  q 戻る
herdr-picker-close-refresh-help = ↑↓ スクロール  r 更新  q 戻る
herdr-picker-close-back-help = ↑↓ スクロール  q 戻る
herdr-picker-seated-teams-help = ↑↓ 窓  l 場所  r 更新  t チーム  q 閉じる
herdr-picker-add-planned = 追加予定
herdr-picker-add-review = 追加する席を確認
herdr-picker-add-changed = 選んだ窓か配席が変わりました。R を押し、席を確認し直してください。
herdr-picker-add-review-help = ↑↓ メッセージ  c 追加を確定  q 戻る
herdr-picker-add-retry-help = c 同じコマンドを照合  q 閉じる
herdr-picker-add-committed = 席を追加しました。
herdr-picker-add-unknown = 追加の結果を確認できません。C で同じコマンドを照合します。
herdr-picker-notice-preview = 司令塔にこの形式のメッセージが届きます
herdr-picker-notice-received = 司令塔に編成のメッセージが届きました。
herdr-picker-notice-pending = 編成のメッセージが届いたか確認できていません。
herdr-picker-notice-unavailable = 司令塔に編成のメッセージが届きませんでした。
herdr-picker-notice-result-help = r 配送を確認  q 閉じる
herdr-picker-add-role = 新しい役割
herdr-picker-add-role-invalid = まだ使われていない役割名を入力してください。

formation-notice-created = チーム「{ $team }」を編成しました。あなたの役割は司令塔（{ $coordinator }）です。
herdr-picker-settings-invalid = チームの言語設定を読み取れませんでした。azami config explain を確認し、もう一度配席を確認してください。
formation-notice-added = チーム「{ $team }」に席を追加しました。あなたの役割は司令塔（{ $coordinator }）です。
formation-notice-idle = 待機中
formation-notice-working = 作業中
formation-notice-blocked = 人の確認待ち
formation-notice-waiting = 会話の開始待ち
formation-notice-unknown = 状態不明
formation-notice-window = 窓「{ $window }」
formation-notice-window-unavailable = 窓名不明
formation-notice-guide = 司令塔の案内: azami skills show coordinator
formation-notice-assign = 仕事を頼む: azami task create --team { $team } --member { $member } --summary "変更をレビューする" --acceptance "指摘を Result にまとめる"
formation-notice-member-joined-team = チーム「{ $team }」に入りました。
formation-notice-member-joined = チームに入りました。
formation-notice-member-role = あなたは { $role } です。
formation-notice-member-coordinator = 司令塔は { $coordinator } です。
formation-notice-member-wait = 仕事は司令塔から届きます。返事は要りません。届くまで待ってください。
formation-notice-member-separator = { "" }
formation-notice-closure = チーム「{ $team }」を解散します。席は無くなりますが、この会話はそのまま使えます。返事は要りません。
formation-notice-closure-canceled = チーム「{ $team }」の解散は取りやめになりました。返事は要りません。

cli-message-notice-awaiting-first-turn = 席あり・会話の開始待ち
cli-message-notice-short-awaiting-first-turn = 席あり・会話の開始待ち

direct-report-progress = Task { $task } | { $member } | 途中経過
direct-report-result = Task { $task } | { $member } | 結果 | { $close }

formation-delivery-notice =
    Azami · { $kind } · { $status } · { $time }
    { $sender } → { $recipient } · { $preview }
    { $reason } { $action }
formation-delivery-kind-message = 便り
formation-delivery-kind-report = 報告
formation-delivery-preview-empty = 本文の抜粋なし
formation-delivery-reason-window = 宛先の窓を確認できませんでした。
formation-delivery-reason-checking = 宛先の窓を引き続き確認しています。
formation-delivery-reason-codex-awaiting-pickup = Codex の列に入りましたが、会話が読み始めたことは確認できていません。
formation-delivery-reason-codex-hold-expired = 宛先の Codex の会話を確認できないまま、便りの期限が切れました。
formation-delivery-reason-legacy-timeout = 以前の配送経路は、届いたことを確かめる前に時間切れになりました。
formation-delivery-reason-waiting-for-window = 便りはまだ受け手の窓に届いていません。
formation-delivery-reason-size = 以前の配送経路では、この長さの便りを送れませんでした。
formation-delivery-reason-unconfirmed = 届いたか確認できませんでした。
formation-delivery-reason-unavailable = 宛先の窓に渡せませんでした。
formation-delivery-action-wait = 今は操作不要です。元の配送は待機中です。
formation-delivery-action-codex-awaiting-pickup = 宛先の人に元の Codex の会話を開き直してもらい、送り直す前に届いたか確かめてください。
formation-delivery-action-wait-for-window = 受け手の窓がつながったら azami が届けます。送り直しは要りません。急ぐ場合は別の手段で連絡してください。
formation-delivery-action-window = 宛先の人に席を確かめてもらってください。元の配送は待機中です。
formation-delivery-action-confirm = 送り直さず、宛先の人に届いたか確かめてください。
formation-delivery-action-message-status = 最新の配送状況は azami message list --sent で確認できます。
formation-delivery-action-shorter = 元の便りが届かず、配送の待機も終わったと確かめた場合だけ、短くして送り直してください。
formation-delivery-action-resolved = その後、元の配送は窓に渡りました。操作は不要です。

formation-notice-member-window-missing = Azami: { $member } の席の窓が見つかりません。残っている Task { $count } 件: { $tasks }{ $more }。続けるには: { $command }
formation-notice-member-window-missing-more = 、ほか { $remaining } 件

herdr-picker-connected = Worker 接続済み
herdr-picker-window = 窓の名前
herdr-picker-agent = エージェント
herdr-picker-state = 状態
herdr-picker-window-count = { $n }窓
herdr-picker-window-position = { $n }窓中{ $shown }窓
herdr-picker-seat-count = { $n }席
herdr-picker-seats-more = ほか { $n } 席
herdr-picker-planned-count = 追加予定{ $n }席
herdr-picker-count = { $n }件
herdr-picker-current-team = 現在のチーム
herdr-picker-active-teams = 稼働中のチーム
herdr-picker-self = 自分
herdr-picker-settings-connection = 接続と表示
herdr-picker-readonly = 読み取り専用
herdr-picker-setting = 項目名
herdr-picker-value = 現在値
herdr-picker-setting-source = 取得元
herdr-picker-shortcuts = 起動ショートカット
herdr-picker-blocked-badge = 人の確認待ち
herdr-picker-open = 開く
herdr-picker-session-badge = 会話が変化
herdr-picker-repo-badge = リポジトリ未確認
herdr-picker-close-ready = 解散できます
herdr-picker-close-blocked = まだ解散できません
herdr-picker-own-team = 自分のチーム
herdr-picker-current-seat = 現在の席
herdr-picker-reading-teams = 稼働中のチームを取得中…
herdr-picker-settings-context = 適用中の設定と起動キー
herdr-picker-shortcut-set = 設定済み
herdr-picker-explain-settings = 設定の確認

cli-service-adapter-no-endpoint = なし
cli-service-adapter-absent = 端末アダプターを使わずに Worker を起動します。
cli-setup-plugin = プラグイン
cli-setup-integration-skill = 連携とエージェント用スキル
cli-setup-plugin-registration = 登録
cli-setup-registration-still-enabled = 既存の登録は有効なままです。
cli-setup-registration-still-disabled = 既存の登録は無効なままです。
cli-setup-plugin-skill-installation = スキルの導入
cli-setup-removed = 取り外し済み
cli-setup-skill-preserved = ローカルのスキルを保持
cli-setup-getting-started = はじめかた
cli-error-setup-plugin-failed = プラグインの設定処理に失敗しました。
cli-error-setup-plugin-config = プラグインの設定を保存できませんでした。
cli-error-setup-plugin-skill-cleanup = 一部のプラグイン用スキルを取り外せませんでした。
cli-error-setup-plugin-timeout = 連携先が { $detail } 秒以内に応答しませんでした。
cli-error-setup-plugin-exit = 連携先が { $detail } で終了しました。
cli-error-setup-plugin-connection = 連携先のサービスに接続できませんでした（{ $detail }）。
cli-error-setup-plugin-status = 連携先が返したプラグイン状態の JSON が正しくありません（{ $detail }）。
cli-error-setup-plugin-io = 連携先が対象にアクセスできませんでした（{ $detail }）。
cli-error-unknown-plugin = この ID の同梱プラグインはありません。
cli-error-plugin-unavailable = プラグインの実行ファイルまたは同梱ファイルを利用できません。
cli-error-plugin-worker-config-mismatch = 管理 Worker とこのコマンドが使う設定ファイルが異なります。先に表示した Worker の設定を使ってください。
cli-service-adapter = 端末アダプター
cli-service-adapter-pending = Worker のアダプター設定は反映待ちです。azami worker restart の後に azami worker status を実行してください。
cli-service-adapter-applied = 稼働中の Worker がアダプター設定を確認しました。
cli-service-adapter-start-pending = Worker は端末アダプターなしで起動しました。保留中の設定を適用するには、azami worker restart の後に azami worker status を実行してください。
cli-error-service-adapter-restart-required = Worker サービスのアダプター設定を更新する必要があります。azami worker restart の後に azami worker status を実行してください。
cli-error-service-adapter-start-failed = 更新したアダプター設定で Worker を起動できませんでした。復旧用に以前の定義を保持しています。azami worker restart で再試行してください。
cli-error-service-adapter-approval-unsafe = { $path } のアダプター設定は、自分が所有し、自分だけが書き込める必要があります。設定ファイルとその親ディレクトリを確認してから再試行してください。
cli-message-prepare-timed-out-unsent = Message は未送信です。Command ID は取得できませんでした。

cli-member-observation-stage =
    { $stage ->
        [local_herdr] ローカルの Herdr から観測を取得できませんでした。Herdr のセッションを確認してください。
        [server_prepare] Server がコマンドを準備する段階で観測を確認できませんでした。
       *[server_execute] Server が準備済みのコマンドを実行する段階で観測を確認できませんでした。
    }

cli-error-command-outcome-unknown = Command ID "{ $command }"。再送前に結果を照合してください。

cli-error-result-seat-binding-changed =
    この依頼に使った Member の席を Server が確認できなくなったため、Result は拒否されました。
    Task の Report 履歴を最後のページまで確認し、report:{ $command } を探してください。
    未記録と確認できたら、{ $retry } を実行し、元と同じ Result 本文を標準入力で渡してください。
    履歴で確認できない場合は、再提出する前に司令塔へ Command ID { $command } の確認を頼んでください。

cli-error-codex-owned-launch-required = 専用ペインで azami agent run codex を起動し、配席画面でそのペインを選んでください。

cli-legacy-operator-token-configured = AZAMI_TOKEN を unset し、保存済みのアカウントを使うか、azami login で登録してください。

cli-option-agent-run-team = この Codex の会話で使う Team を ID で選びます。

cli-option-agent-run-member = 選んだ Team 内の Member を ID で選びます。

cli-owned-console-waiting = 待機中 | Enter で入力 | Ctrl+D で終了

cli-owned-console-typing = 入力中 | Enter で送信 | Ctrl+C で取消

cli-owned-console-prompt-waiting = 送信待ち | Enter でコマンド入力 | Ctrl+C で送信待ちを取消

cli-owned-console-typing-command = コマンド入力中 | Enter で実行 | Ctrl+C で下書きを取消

cli-owned-console-task-waiting = 待機中の Task あり

cli-owned-console-invalid-draft = 入力が長すぎるか、制御文字を含んでいます。

cli-owned-console-draft-kept = 入力を保持しました。

cli-owned-console-draft-waiting = 送信待ちの文があります。この下書きは入力欄に残っています。

cli-setup-review-continue = ↑/↓ スクロール  Enter 次へ  Backspace 編集  Esc 中止

cli-error-client-self-revocation-unknown = サーバーがこの Client 資格を失効させた可能性があります。サーバーの管理者にローカル管理コマンドでの照合を依頼してください。

cli-client-self-revoked = Client 資格を失効しました

cli-service-member-reconnect-recorded = Member の席を引き継ぎました。

cli-service-member-reconnect-list-tasks = 残っている Task の確認コマンド

cli-error-reconnect-worker-unavailable = ローカルの Worker が要求を受け付けられませんでした。再接続する前に Worker の状態を確認してください。

cli-error-reconnect-unsupported = このプロバイダーまたは Worker は席の再接続に対応していません。対応プロバイダーを使っている場合は Worker を更新し、管理サービスを再起動してください。Member の席は現在の司令塔に、司令塔の席は Team を所有する Operator に復旧を頼んでください。

cli-error-reconnect-caller-unverified = 呼び出し元を前景の Claude 会話として確認できませんでした。Worker が観測できる状態になってから、その会話内でコマンドを実行してください。

cli-error-reconnect-destination-pending = Server は引き継ぎ先の現在の会話をまだ観測できていません。Worker が確認した後に再接続を試してください。

cli-error-reconnect-source-alive = 元の会話に対応する Claude がまだ動いています。そのプロセスを終了してから再接続してください。

cli-error-reconnect-source-unknown = 元の会話に対応するすべての起動の終了を確認できませんでした。Member の席は現在の司令塔に、司令塔の席は Team を所有する Operator に復旧を頼んでください。

cli-error-reconnect-missing-history = Worker に元の起動の観測が残っていません。Member の席は現在の司令塔に、司令塔の席は Team を所有する Operator に復旧を頼んでください。

cli-error-reconnect-different-herdr = 元と現在の Herdr が同じ稼働中のインスタンスだと確認できませんでした。司令塔か所有 Operator に復旧を頼んでください。司令塔が別の窓に移る場合は既存の着席手順を使ってください。

cli-error-reconnect-no-placement = この窓で指定に合う席を一つに絞れませんでした。Team ID を確認するか、司令塔または所有 Operator に復旧を頼んでください。司令塔が別の窓に移る場合は既存の着席手順を使ってください。

cli-error-reconnect-ambiguous = 引き継げる席が複数の Team にあります。次のコマンドから対象の Team を選んでください。

cli-error-reconnect-cannot-confirm = 結果を確認できませんでした。書き込みはやり直さず、元の Command ID で照会してください。

cli-error-reconnect-no-response = Worker が返答せずに接続を閉じました。古い Worker または管理サービスが動いている可能性があります。Worker を更新して管理サービスを再起動し、書き込みは繰り返さずに元の Command ID で照会してください。

cli-window-loss-notice = 窓の消失の通知 { $id } — { $state ->
    [waiting_for_coordinator] コーディネーター待ち
    [waiting_for_placement] コーディネーターの着席待ち
    [waiting_for_route] 確認済みの配送経路待ち
    [expired_before_address] 宛先が決まる前に期限切れ
    [expired_before_input] 入力前に期限切れ
    [in_flight] 入力の確認待ち
    [input_outcome_unknown] 入力の成否不明
    [unavailable] 配送できません
    [team_ended] 宛先が決まる前に Team が終了
    [handed_off] 引き渡し済み
   *[other] 配送結果を確認できません
}
cli-window-loss-pending-work = Member { $member } の未完了 Task { $count } 件（{ $tasks }）
