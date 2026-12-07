+++
date = "2026-12-07"
area = "CI"
title = "Job timeouts and read-only content access"
status = "Adopted"
experiment = "Approach: use `timeout-minutes` and `contents: read` in `.github/workflows/ci.yml:10`, `.github/workflows/ci.yml:17`, `.github/workflows/ci-develop.yml:9`, and `.github/workflows/ci-develop.yml:21`."
result = "Configured bounds: 15 min for Rust and 10 min for documentation and secret scanning. Observed run durations: not measured."
reason = "Bound job duration and limit repository access. Revisit when a job needs a different bound or permission."
+++
