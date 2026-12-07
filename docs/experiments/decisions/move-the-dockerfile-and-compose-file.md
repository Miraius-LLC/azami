+++
date = "2026-12-07"
area = "Layout"
title = "Move the Dockerfile and Compose file"
status = "Adopted"
experiment = "Approach: place the Dockerfile at `apps/azami/Dockerfile:1` and Compose at `deploy/compose.yaml:1` while using the repository root as the build context."
result = "Build performance: not measured."
reason = "Keep the image definition with the executable and Compose with deployment files. Revisit if image ownership or build context changes."
+++
