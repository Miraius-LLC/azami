+++
date = "2026-12-12"
area = "Distribution"
title = "Decline enabling the image reviewer gate on an unsupported private repository"
status = "Declined"
experiment = "Review the availability of GitHub environment required reviewers before enabling server image publication."
result = "GitHub environment required reviewers are available in public repositories. Availability in private repositories depends on the GitHub plan."
reason = "Enable image publication only in a public repository or on a plan that supports required reviewers for private repositories. The workflow must be able to verify an explicit approval."
details = "[GitHub required reviewers](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments#required-reviewers) · [Verify and publish a release image](../../operations/server.md#verify-and-publish-a-release-image)"
+++
