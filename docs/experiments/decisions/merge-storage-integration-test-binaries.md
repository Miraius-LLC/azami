+++
date = "2026-12-07"
area = "Checks"
title = "Merge storage integration test binaries"
status = "Adopted"
experiment = "Compare five integration targets in packages/storage/tests at 2a18d2a with one merged storage target. Run three cold A/A pairs and four alternating A/B pairs for normal build and test compilation."
result = "Cold test compilation saved a median 6.623% of retired user instructions across four pairs against a 0.01002% frozen A/A width. Executable bytes fell from 551,517,184 to 120,236,976. All 24 nextest names and ignored states matched."
reason = "The candidate exceeds the 0.5% adoption threshold, preserves the test inventory, and leaves ordinary library build instructions within the predefined tolerance."
details = "[Storage integration test binaries](../check/storage-integration-test-binaries.md)"
topic = "check"
trial_kind = "instructions"
+++
