+++
date = "2026-12-07"
area = "Dependency"
title = "Remove duplicate sha2 versions from Web UI dependencies"
status = "On hold"
experiment = "Checked the crates.io index against Azami baseline 91e382d and inspected the locked azami-web dependency graph using cargo tree."
result = "Topcoat 0.12.1 is the latest published release checked. Its topcoat-cookie dependency requires cookie 0.18, which resolves to 0.18.3 and pulls sha2 0.10.9. Other Topcoat crates use sha2 0.11.3. The cargo-deny bans check passed with a duplicate sha2 warning. Performance: not measured."
reason = "Keep the current dependency versions until a published Topcoat release removes the sha2 0.10 path. Verify cookie and session compatibility and confirm that the duplicate warning clears before adopting the update."
+++
