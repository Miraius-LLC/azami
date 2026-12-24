+++
[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
anchor = "cold-large-team"
title = "Cold large Team"
status = "On hold"
reason = "All six release openings beat two seconds on the synthetic backends. The test-profile SQLite control still had timeout frames."
revisit_when = "Repeat at the same history size in the intended deployment profile and keep actual timeout frames in the sample."

[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "latency"
anchor = "integrated-staged-opening"
title = "Integrated staged opening"
status = "Adopted"
reason = "The historical integrated candidate kept showing the roster without a two-second timeout. One opening missed each of the window and Team targets."

[[trials]]
date = "2026-12-21"
topic = "cli"
trial_kind = "size"
anchor = "renderer-cost-screen"
title = "Renderer cost screen"
status = "On hold"
reason = "The historical recommendation kept the direct renderer. The widget fixture exchanged 17 nonblank lines for larger output and a longer build."
revisit_when = "Revisit when the widget replaces enough real code or enables a needed interaction. Compare equal rendering behavior and clean builds."
+++

# Historical Picker trials

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Cold large Team

At `dda80b7f`, a synthetic Team had 46,199 Events. Release SQLite openings took
860, 820 and 1,019 ms. PostgreSQL 19 took 515, 456 and 456 ms. The initial test
SQLite attempt stopped at the first timeout. Its repeat had one timeout (2,019
ms) and two passing openings (1,848 and 1,803 ms). Source `918c5cbd3`.

**Decision.** All six release openings beat two seconds on the synthetic
backends. The test-profile SQLite control still had timeout frames.

**Revisit.** Repeat at the same history size in the intended deployment profile
and keep actual timeout frames in the sample.

## Integrated staged opening

The integrated repeat (`9c47db40`, record `4566f8154`) reused the
[staged opening](pane/picker-staged-opening.md) fixture and the 200 ms / 1,000 ms
targets. Four openings gave windows in 11.8–256.1 ms, Teams in 352.8–1,130.3 ms,
and settled frames in 354.4–1,132.1 ms. In the longest settle, verified snapshot
took 337.5 ms and Team prepare took 691.5 ms. The run was observational and its
elapsed stages can overlap. The four
[stage traces](fixtures/picker-staged-opening/integrated-stages.jsonl) are
retained.

**Decision.** The historical integrated candidate kept showing the roster without
a two-second timeout. One opening missed each of the window and Team targets.

## Renderer cost screen

The standalone release fixture (`0c0f93693`, `ae7f9fa4d`) compared 171 and 154
nonblank lines. The unstripped executable grew from 522,576 to 873,792 bytes.
Clean build pairs were 4.489/11.787 and 3.555/10.871 seconds. The fixture
compared renderer boundaries without an Azami product revision change.

**Decision.** The historical recommendation kept the direct renderer. The widget
fixture exchanged 17 nonblank lines for larger output and a longer build.

**Revisit.** Revisit when the widget replaces enough real code or enables a
needed interaction. Compare equal rendering behavior and clean builds.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| Cold Picker timing | `9e7faf8dbfd121ad721b2d6632e163aa59413952ee3edd3785b351ff53c3defc` |
| Integrated stage traces | `e5bcf08c91a75647c08d23b1b3c38567cbd4fe15bab691724749878b6fc97fbf` |
| Renderer build pairs | `58498aec514806601248c0fa65e8ee70d82662e2696c12471cefc3880e94d390` |
