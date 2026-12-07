+++
date = "2026-12-07"
area = "Checks"
title = "Automerge Renovate patch and minor updates"
status = "Adopted"
experiment = "Enable Renovate-managed pull request merges for patch and minor updates to develop, with CI checks enabled."
result = "Renovate 45.19.0 passes strict configuration validation and the update rule checks. Performance: not measured. The first automated merge after the configuration reaches the default branch is unverified."
reason = "Passing CI gates routine dependency updates. Major and Rust toolchain updates retain dashboard approval and manual merge, and digest, pinDigest, and lockFileMaintenance updates stay outside automerge."
+++
