+++
date = "2026-12-08"
area = "CLI"
topic = "cli"
kind = "performance"
title = "Share the parsed CLI message catalog"
status = "Adopted"
experiment = "Compare the debug version command on the base and on the CLI presentation implementation. Use the same Japanese display locale and require byte-for-byte output equivalence."
result = "The median instruction count increases 3.94% in 40 alternating pairs, within the 5% tolerance. Output and exit status match. Release startup and network latency are unmeasured."
reason = "Help and terminal diagnostics can share the parsed product catalog within an invocation."
details = "[CLI presentation startup](../cli/startup/cli-presentation-startup.md)"
trial_kind = "instructions"
+++

The [trial record](../cli/startup/cli-presentation-startup.md#trial-record) gives
the target lines, measured commits, machine conditions, 20 A/A and 40
A/B pairs, and the sample checksum for this decision.
