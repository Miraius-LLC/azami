+++
date = "2026-12-07"
area = "CI"
title = "Reuse workspace build outputs through Actions cache"
status = "Declined"
experiment = "Restore cached workspace build outputs after a fresh checkout. The observation was made in a separate workspace."
result = "A fresh checkout set newer file modification times and reused no build outputs. Azami-specific savings were not measured."
reason = "The observed cache path did not avoid recompilation after a fresh checkout."
topic = "check"
trial_kind = "ci-time"
+++
