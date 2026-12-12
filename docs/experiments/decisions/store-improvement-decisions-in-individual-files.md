+++
date = "2026-12-07"
area = "Documentation"
title = "Store improvement decisions in individual files"
status = "Adopted"
experiment = "Keep one file per proposal and generate the index from those records during release preparation."
result = "Each proposal has an independent file and the index can be regenerated."
reason = "Independent records prevent parallel candidates from competing to edit the same table."
details = "[Decision record format](../README.md#record-decisions)"
+++

## Policy update

The earlier release-only refresh kept concurrent proposals from editing
the same table. Keep one file per proposal and regenerate the decision
index in the same change as its records so readers can find the evidence
and outcome as soon as the change lands. See the
[current record policy](../README.md#record-decisions).
