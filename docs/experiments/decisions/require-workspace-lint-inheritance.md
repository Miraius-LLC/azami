+++
date = "2026-12-09"
area = "Checks"
title = "Require workspace lint inheritance"
status = "Adopted"
experiment = "Read each workspace member's manifest in the workspace check in `xtask/src/main.rs`. Report the crate name when it lacks `[lints] workspace = true`."
result = "Before the check was added, the fixture with missing inheritance produced no diagnostic. With the check, the fixture identifies the offending crate, and both the corrected fixture and the current workspace pass. Runtime impact: not measured."
reason = "Every crate must inherit `unsafe_code = \"forbid\"` from the workspace. Reusing the existing Cargo metadata makes new members discoverable without maintaining a second list. The check adds one manifest read and parse per member with no additional Cargo invocation. There are no exceptions to the lint policy."
+++
