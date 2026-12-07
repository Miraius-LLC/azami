+++
date = "2026-12-07"
area = "Testing"
title = "PostgreSQL-only test feature"
status = "Declined"
experiment = "Approach considered: add a test feature in place of the explicit PostgreSQL selection in `run_postgres_test` in `xtask/src/main.rs`."
result = "Build impact: not measured."
reason = "A dedicated feature would couple test selection to Cargo features. Revisit if the existing selector cannot express the needed test setup."
+++
