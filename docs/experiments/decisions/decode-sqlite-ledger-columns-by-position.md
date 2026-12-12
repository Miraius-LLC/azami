+++
date = "2026-12-07"
area = "Storage"
title = "Decode fixed SQLite ledger columns by position"
status = "Adopted"
experiment = "Compare named and positional column extraction on the same SQLite replay workload using nine AB/BA pairs."
result = "Median paired instruction reduction: 5.86% (5.62–5.90%). The maximum A/A width was 0.1859%."
reason = "The improvement exceeded the adoption threshold and preserved normalized output. Most of the remaining read cost is in SQLx fetching, at about 17,000 instructions per event. Stop tuning this path in Azami for now."
details = "[SQLite ledger replay read measurements](../storage/ledger-replay-read.md)"
topic = "storage"
trial_kind = "instructions"
+++
