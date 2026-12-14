# Proposed screen examples

These are illustrative acceptance fixtures, not captured execution. Existing
summary and Delivery details remain. The eight rows below are eight seated
Members, with Member 1 acting as coordinator. IDs are intentionally short;
production output never substitutes these aliases for actual IDs.

Invocation: `azami run status --run run:demo --as-member member-1`.
All panes below are on `node:demo`. `t1` below means the literal ID `task:t1`
(and likewise for the other Task IDs); the renderer prints full IDs.

## English

```text
Run run:demo  Members 8  Open Tasks 4  Canceled Tasks 2
Member   Role         Window       Open Tasks       Last authored report          Last canceled   Window observation
member-1 coordinator  node:demo/p1  —                —                             —               working; current; received 2s ago
member-2 developer-a  node:demo/p2  —                progress task:t2 [canceled]    task:t2         idle; current; received 10s ago
member-3 developer-b  node:demo/p3  —                —                             task:t3         blocked; current; received 10s ago
member-4 reviewer-a   node:demo/p4  task:t4           progress task:t4 [open]        —               working; current; received 5s ago
member-5 reviewer-b   node:demo/p5  task:t5 [Result]  result task:t5 [open]          —               idle; current; received 12m ago
member-6 developer-c  node:demo/p6  task:t6           —                             —               working; stale; received 4m ago
member-7 reviewer-c   node:demo/p7  task:t7           —                             —               no observation; age unknown
member-8 support      node:demo/p8  —                result task:t8 [closed]        —               activity unknown; current; received 3s ago

Observations do not establish Task progress or stopping. Receipt age is not sample age.
No report does not mean no question. Check the named window if reports do not explain it.
member-2 reports: azami task reports task:t2 --run run:demo --as-member member-1
member-3 reports: azami task reports task:t3 --run run:demo --as-member member-1
member-4 reports: azami task reports task:t4 --run run:demo --as-member member-1
member-5 reports: azami task reports task:t5 --run run:demo --as-member member-1
member-6 reports: azami task reports task:t6 --run run:demo --as-member member-1
member-7 reports: azami task reports task:t7 --run run:demo --as-member member-1
member-8 reports: azami task reports task:t8 --run run:demo --as-member member-1
Check your seat: azami member current
```

## Japanese presentation

The English artifact language is retained outside this requested localized
screen fixture. Provider values and identifiers are not translated.

```text
Run run:demo  Member 8人  未終了Task 4件  取り消し済みTask 2件
Member   Role         窓           未終了Task        最後に出した報告              最後の取り消し  窓の観測
member-1 coordinator  node:demo/p1  —                —                             —               working・連続性あり・2秒前に受信
member-2 developer-a  node:demo/p2  —                progress task:t2 [取り消し済み] task:t2        idle・連続性あり・10秒前に受信
member-3 developer-b  node:demo/p3  —                —                             task:t3         blocked・連続性あり・10秒前に受信
member-4 reviewer-a   node:demo/p4  task:t4           progress task:t4 [未終了]      —               working・連続性あり・5秒前に受信
member-5 reviewer-b   node:demo/p5  task:t5 [Result]  result task:t5 [未終了]        —               idle・連続性あり・12分前に受信
member-6 developer-c  node:demo/p6  task:t6           —                             —               working・古い観測・4分前に受信
member-7 reviewer-c   node:demo/p7  task:t7           —                             —               観測なし・経過時間不明
member-8 support      node:demo/p8  —                result task:t8 [終了済み]      —               活動不明・連続性あり・3秒前に受信

窓の観測からTaskの進み具合や停止は判断できません。受信時刻は観測元の採取時刻ではありません。
報告がなくても質問がないとは限りません。報告で分からなければ、示した窓を確認してください。
member-2の報告: azami task reports task:t2 --run run:demo --as-member member-1
member-3の報告: azami task reports task:t3 --run run:demo --as-member member-1
member-4の報告: azami task reports task:t4 --run run:demo --as-member member-1
member-5の報告: azami task reports task:t5 --run run:demo --as-member member-1
member-6の報告: azami task reports task:t6 --run run:demo --as-member member-1
member-7の報告: azami task reports task:t7 --run run:demo --as-member member-1
member-8の報告: azami task reports task:t8 --run run:demo --as-member member-1
自分の席を確認: azami member current
```

## JSON additions

Keep the complete existing result; this fragment shows only the added field
and one row. Real report/cancellation sequence numbers and times come from
Events. The example's two canceled Tasks do not increase `open_tasks`.

```json
{
  "member_overview": {
    "availability": "available",
    "reason": null,
    "scope": "run",
    "members": [{
      "member_id": "member-3",
      "role_id": "developer-b",
      "seat": {"node_id": "node:demo", "pane_id": "p3"},
      "open_tasks": [],
      "latest_report": null,
      "latest_cancellation": {
        "task_id": "task:t3", "sequence": 42,
        "occurred_at": "2026-12-14T00:00:00Z"
      },
      "observation": {
        "availability": "available", "continuity": "current",
        "activity": "blocked", "received_at": "2026-12-14T00:01:00Z",
        "age_ms": 10000, "reason": null, "label": null
      },
      "next_commands": [
        "azami task reports task:t3 --run run:demo --as-member member-1",
        "azami member current"
      ]
    }]
  }
}
```

Ordinary `member-3` sees only their own row with scope `self` and commands
using `--as-member member-3`. They cannot see member-2's report. Neither the
JSON nor either screen claims to know what is written inside p3. If p3's
session has changed, show session mismatch instead of `blocked`.
