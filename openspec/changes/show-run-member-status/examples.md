# Proposed screen examples

These are proposed layouts, not captured CLI output. The same eight-Member
fixture is shown at 80 and 120 display columns, in both presentation languages.
The Run has five open Tasks (two owned by member-4), two canceled Tasks and a
long Role name for each Member. Member 1 is the coordinator. Task and Node IDs
use full synthetic 32-hex suffixes, not shortened aliases. Run/Member/Role/pane
IDs are caller/provider supplied and use realistic descriptive lengths here.

Existing summary and Delivery details remain; these screens show the summary
and new overview section. A Member entry is a logical row that wraps into a
labeled block. Complete identifiers stay intact in these examples. Common
report guidance appears once, not eight times; TASK_ID is explicitly a template
placeholder, not an identifier alias. JSON next_commands remain concrete and
complete. Exact copyable commands can use shell continuation between arguments.

For longer identifiers, move values onto their own line before wrapping. If one
identifier alone exceeds the width, soft-wrap without removing any characters;
do not add ellipses or substitute an alias. JSON retains the original string.
Use terminal display cells, not byte or character counts, for Japanese widths.
When width is unavailable, use the 80-column block layout.

Invocation:

```sh
azami run status --run run:release-readiness-2026-12-14 --as-member member-1
```

## 80 columns — English

```text
Run run:release-readiness-2026-12-14
Members 8 | Open Tasks 5 | Canceled Tasks 2
Below: all seated Members in this Run

member-1
  Role release-readiness-coordinator
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-01
  Open Tasks none
  Last report none
  Observation working; current; received 2s ago

member-2
  Role storage-migration-compatibility-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-02
  Open Tasks none
  Last report progress [canceled] task:be8c771c9e2cc5a996363932d52084a7
  Last canceled task:be8c771c9e2cc5a996363932d52084a7
  Observation idle; current; received 10s ago

member-3
  Role worker-reconnection-recovery-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-03
  Open Tasks none
  Last report none
  Last canceled task:64ab39f221b3c7ae40eae2479308fa39
  Observation blocked; current; received 10s ago

member-4
  Role release-candidate-distribution-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-04
  Open task:a07e6d2fe4198b70981d0ac3e9c155e6
  Open task:4bfb5930ba1f7cea1296bbcd4f85d67d
  Last report progress [open] task:a07e6d2fe4198b70981d0ac3e9c155e6
  Observation working; current; received 5s ago

member-5
  Role protocol-backward-compatibility-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-05
  Open task:e4a76d94125284de22b091b1e836d735 [Result]
  Last report result [open] task:e4a76d94125284de22b091b1e836d735
  Observation idle; current; received 12m ago

member-6
  Role cli-documentation-and-localization-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-06
  Open task:791cff51d173da37834d3e861e6a13ed
  Last report none
  Observation working; stale; received 4m ago

member-7
  Role cross-platform-installation-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-07
  Open task:61624f9af18a82338abd6b1faf56c2da
  Last report none
  Observation no observation; age unknown

member-8
  Role integration-verification-support
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-08
  Open Tasks none
  Last report result [closed] task:386b81bf08e34679389629e3a49f2ac6
  Observation activity unknown; current; received 3s ago

Observations do not establish Task progress or stopping.
Receipt age is not sample age. No report does not mean no question.
If reports do not explain it, inspect the named window.
Report template: replace TASK_ID with a full ID above.
azami task reports TASK_ID \
  --run run:release-readiness-2026-12-14 \
  --as-member member-1
Your seat: azami member current
```

## 80 columns — Japanese

```text
Run run:release-readiness-2026-12-14
Member 8人・未終了Task 5件・取り消し済みTask 2件
以下はこのRunのMember全員

member-1
  Role release-readiness-coordinator
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-01
  未終了Task なし
  最後の報告 なし
  観測 working・連続性あり・2秒前に受信

member-2
  Role storage-migration-compatibility-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-02
  未終了Task なし
  最後の報告 progress [取り消し済み] task:be8c771c9e2cc5a996363932d52084a7
  最後の取り消し task:be8c771c9e2cc5a996363932d52084a7
  観測 idle・連続性あり・10秒前に受信

member-3
  Role worker-reconnection-recovery-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-03
  未終了Task なし
  最後の報告 なし
  最後の取り消し task:64ab39f221b3c7ae40eae2479308fa39
  観測 blocked・連続性あり・10秒前に受信

member-4
  Role release-candidate-distribution-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-04
  未終了 task:a07e6d2fe4198b70981d0ac3e9c155e6
  未終了 task:4bfb5930ba1f7cea1296bbcd4f85d67d
  最後の報告 progress [未終了] task:a07e6d2fe4198b70981d0ac3e9c155e6
  観測 working・連続性あり・5秒前に受信

member-5
  Role protocol-backward-compatibility-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-05
  未終了 task:e4a76d94125284de22b091b1e836d735 [Result]
  最後の報告 result [未終了] task:e4a76d94125284de22b091b1e836d735
  観測 idle・連続性あり・12分前に受信

member-6
  Role cli-documentation-and-localization-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-06
  未終了 task:791cff51d173da37834d3e861e6a13ed
  最後の報告 なし
  観測 working・古い観測・4分前に受信

member-7
  Role cross-platform-installation-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-07
  未終了 task:61624f9af18a82338abd6b1faf56c2da
  最後の報告 なし
  観測 観測なし・経過時間不明

member-8
  Role integration-verification-support
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-08
  未終了Task なし
  最後の報告 result [終了済み] task:386b81bf08e34679389629e3a49f2ac6
  観測 活動不明・連続性あり・3秒前に受信

観測からTaskの進み具合や停止は判断できません。
受信時刻は採取時刻ではありません。報告がなくても質問はあり得ます。
不明な点は示した窓で確認してください。
報告確認の共通形（TASK_IDを上の完全なIDに置換）:
azami task reports TASK_ID \
  --run run:release-readiness-2026-12-14 \
  --as-member member-1
自分の席: azami member current
```

## 120 columns — English

```text
Run run:release-readiness-2026-12-14
Members 8 | Open Tasks 5 | Canceled Tasks 2
Below: all seated Members in this Run

member-1 | Role release-readiness-coordinator
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-01 | Observation working; current; received 2s ago
  Open Tasks none
  Last report none

member-2 | Role storage-migration-compatibility-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-02 | Observation idle; current; received 10s ago
  Open Tasks none
  Last report progress [canceled] task:be8c771c9e2cc5a996363932d52084a7
  Last canceled task:be8c771c9e2cc5a996363932d52084a7

member-3 | Role worker-reconnection-recovery-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-03 | Observation blocked; current; received 10s ago
  Open Tasks none
  Last report none
  Last canceled task:64ab39f221b3c7ae40eae2479308fa39

member-4 | Role release-candidate-distribution-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-04 | Observation working; current; received 5s ago
  Open task:a07e6d2fe4198b70981d0ac3e9c155e6
  Open task:4bfb5930ba1f7cea1296bbcd4f85d67d
  Last report progress [open] task:a07e6d2fe4198b70981d0ac3e9c155e6

member-5 | Role protocol-backward-compatibility-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-05 | Observation idle; current; received 12m ago
  Open task:e4a76d94125284de22b091b1e836d735 [Result]
  Last report result [open] task:e4a76d94125284de22b091b1e836d735

member-6 | Role cli-documentation-and-localization-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-06 | Observation working; stale; received 4m ago
  Open task:791cff51d173da37834d3e861e6a13ed
  Last report none

member-7 | Role cross-platform-installation-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-07 | Observation no observation; age unknown
  Open task:61624f9af18a82338abd6b1faf56c2da
  Last report none

member-8 | Role integration-verification-support
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-08
  Open Tasks none
  Last report result [closed] task:386b81bf08e34679389629e3a49f2ac6
  Observation activity unknown; current; received 3s ago

Observations do not establish Task progress or stopping.
Receipt age is not sample age. No report does not mean no question.
If reports do not explain it, inspect the named window.
Report template: replace TASK_ID with a full ID above.
azami task reports TASK_ID \
  --run run:release-readiness-2026-12-14 \
  --as-member member-1
Your seat: azami member current
```

## 120 columns — Japanese

```text
Run run:release-readiness-2026-12-14
Member 8人・未終了Task 5件・取り消し済みTask 2件
以下はこのRunのMember全員

member-1 | Role release-readiness-coordinator
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-01 | 観測 working・連続性あり・2秒前に受信
  未終了Task なし
  最後の報告 なし

member-2 | Role storage-migration-compatibility-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-02 | 観測 idle・連続性あり・10秒前に受信
  未終了Task なし
  最後の報告 progress [取り消し済み] task:be8c771c9e2cc5a996363932d52084a7
  最後の取り消し task:be8c771c9e2cc5a996363932d52084a7

member-3 | Role worker-reconnection-recovery-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-03 | 観測 blocked・連続性あり・10秒前に受信
  未終了Task なし
  最後の報告 なし
  最後の取り消し task:64ab39f221b3c7ae40eae2479308fa39

member-4 | Role release-candidate-distribution-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-04 | 観測 working・連続性あり・5秒前に受信
  未終了 task:a07e6d2fe4198b70981d0ac3e9c155e6
  未終了 task:4bfb5930ba1f7cea1296bbcd4f85d67d
  最後の報告 progress [未終了] task:a07e6d2fe4198b70981d0ac3e9c155e6

member-5 | Role protocol-backward-compatibility-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-05 | 観測 idle・連続性あり・12分前に受信
  未終了 task:e4a76d94125284de22b091b1e836d735 [Result]
  最後の報告 result [未終了] task:e4a76d94125284de22b091b1e836d735

member-6 | Role cli-documentation-and-localization-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-06 | 観測 working・古い観測・4分前に受信
  未終了 task:791cff51d173da37834d3e861e6a13ed
  最後の報告 なし

member-7 | Role cross-platform-installation-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-07 | 観測 観測なし・経過時間不明
  未終了 task:61624f9af18a82338abd6b1faf56c2da
  最後の報告 なし

member-8 | Role integration-verification-support
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-08 | 観測 活動不明・連続性あり・3秒前に受信
  未終了Task なし
  最後の報告 result [終了済み] task:386b81bf08e34679389629e3a49f2ac6

観測からTaskの進み具合や停止は判断できません。
受信時刻は採取時刻ではありません。報告がなくても質問はあり得ます。
不明な点は示した窓で確認してください。
報告確認の共通形（TASK_IDを上の完全なIDに置換）:
azami task reports TASK_ID \
  --run run:release-readiness-2026-12-14 \
  --as-member member-1
自分の席: azami member current
```

## Ordinary Member — 80 columns

Invocation uses `--as-member member-3`. No other Member entry, Task or
observation appears. The summary retains existing visibility: seated/open counts cover the Run,
while this Member sees one cancellation, not the coordinator's two. The
scope label distinguishes the existing summary from self-only details.

### English

```text
Run run:release-readiness-2026-12-14
Members 8 | Open Tasks 5 | Canceled Tasks 1
Below: your own details only (summary scope is unchanged)

member-3
  Role worker-reconnection-recovery-reviewer
  Window node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-03
  Open Tasks none
  Last report none
  Last canceled task:64ab39f221b3c7ae40eae2479308fa39
  Observation blocked; current; received 10s ago

Observations do not establish Task progress or stopping.
Receipt age is not sample age. No report does not mean no question.
If reports do not explain it, inspect the named window.
Report template: replace TASK_ID with a full ID above.
azami task reports TASK_ID \
  --run run:release-readiness-2026-12-14 \
  --as-member member-3
Your seat: azami member current
```

### Japanese

```text
Run run:release-readiness-2026-12-14
Member 8人・未終了Task 5件・取り消し済みTask 1件
以下は自分の分だけ（集計の公開範囲は従来どおり）

member-3
  Role worker-reconnection-recovery-reviewer
  窓 node:8b2c46e19f034d28a761c905de423ab7 | pane:release-review-03
  未終了Task なし
  最後の報告 なし
  最後の取り消し task:64ab39f221b3c7ae40eae2479308fa39
  観測 blocked・連続性あり・10秒前に受信

観測からTaskの進み具合や停止は判断できません。
受信時刻は採取時刻ではありません。報告がなくても質問はあり得ます。
不明な点は示した窓で確認してください。
報告確認の共通形（TASK_IDを上の完全なIDに置換）:
azami task reports TASK_ID \
  --run run:release-readiness-2026-12-14 \
  --as-member member-3
自分の席: azami member current
```

## JSON additions

This fragment is only the added field, with member-3's row from the coordinator
view. Existing JSON fields are unchanged. Full identifiers and concrete
next_commands are not affected by terminal width or the shared text template.
For the ordinary Member view, scope is `self`, only this row is present and
its report command uses `--as-member member-3`.

```json
{
  "member_overview": {
    "availability": "available",
    "reason": null,
    "scope": "run",
    "members": [
      {
        "member_id": "member-3",
        "role_id": "worker-reconnection-recovery-reviewer",
        "seat": {
          "node_id": "node:8b2c46e19f034d28a761c905de423ab7",
          "pane_id": "pane:release-review-03"
        },
        "open_tasks": [],
        "latest_report": null,
        "latest_cancellation": {
          "task_id": "task:64ab39f221b3c7ae40eae2479308fa39",
          "sequence": 42,
          "occurred_at": "2026-12-14T00:00:00Z"
        },
        "observation": {
          "availability": "available",
          "continuity": "current",
          "activity": "blocked",
          "received_at": "2026-12-14T00:01:00Z",
          "age_ms": 10000,
          "reason": null,
          "label": null
        },
        "next_commands": [
          "azami task reports task:64ab39f221b3c7ae40eae2479308fa39 --run run:release-readiness-2026-12-14 --as-member member-1",
          "azami member current"
        ]
      }
    ]
  }
}
```

Neither screen nor JSON claims to know the question inside the window. A
session mismatch replaces activity with unavailable evidence. Canceled work
never appears under open Tasks, including in the self-only view.
