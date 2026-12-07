+++
date = "2026-12-07"
area = "Distribution"
title = "cargo-dist shell installer"
status = "Declined"
experiment = "Test the generated shell installer in an isolated home directory."
result = "The installer modified four files."
reason = "The default modifies shell startup files and cannot be configured to leave PATH alone by default. Revisit when cargo-dist exposes that setting."
+++
