+++
date = "2026-12-12"
area = "Release"
title = "Verify the final release commit on macOS"
status = "On hold"
experiment = "Trace which commit the platform checks, branch integration, and release preparation use."
result = "A check recorded for a candidate can refer to a different commit from a newly stacked integration. Release preparation also generates a separate version commit. Runtime cost was not measured."
reason = "Before requiring native macOS preflight on every integration or release, define which commit must pass and where the result is enforced."
+++

The [release procedure](../../release.md) requires the hosted platform
checks for the current `origin/develop` commit. It then prepares a new
version commit and waits for CI on the main release commit. These
checks have different subjects.

The historical inspection found a candidate exit status carried
forward after its patch was stacked on a different base. The matching
patch did not establish that the new checkout had passed on macOS.
If native macOS verification becomes a push requirement, bind the
result to the repository, full commit, and check plan. Require a fresh
result after stacking changes the commit. Decide separately whether
the tagged version commit requires its own native check and when
hosted macOS is an acceptable fallback. Keep the
[platform check](../../../.github/workflows/platform-check.yml) and
[release build](../../../.github/workflows/release.yml) as separate
evidence.
