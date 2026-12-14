# Homebrew tap credential research

**Date:** 2026-12-14. **Researcher:** not identified in the source.

**Follow-up:** The review chose a GitHub App for the tap credential. It was subsequently implemented.

Command names refer to the inspected revision. See the [upgrade mapping](../operations/upgrade-v0-0-3.md) for current usage.

## Verified facts

- The current credential expires on **2027-12-13**, as recorded in
  `TODO.md:170–173`. The TODO requires a release that updates the tap with
  its replacement. Local `git tag --list 'v*'` showed two tags, v0.0.1 and
  v0.0.2. Release cadence and auth failure rates were not measured.
- `.github/workflows/release.yml:305–335` publishes the GitHub Release
  before calling the tap workflow with inherited secrets. The announcement
  job requires a successful host job and a successful or skipped tap job.
  `.github/workflows/homebrew-bump.yml:17–56` warns and skips for a
  private source repository and only proceeds for a stable tag with a
  matching release plan. Lines 57–135 use the workflow's `github.token`
  for API reads, compare published archive digests and checksum files,
  and render the formula. `HOMEBREW_TAP_TOKEN` authenticates the tap
  checkout at lines 136–143. Checkout persists it by default, so the same
  credential authenticates the push to tap `main` at lines 170–180.
  The version check at lines 152–167 guards against older retries replacing
  a newer formula. [Pinned checkout inputs][checkout]
- Current commands cover publisher-side verification and consumer-side
  upgrades. The release guide calls for comparing official formula URLs
  and hashes and running isolated fresh install and upgrade checks
  (`docs/release.md:181–207`). Homebrew can refresh definitions
  automatically before certain commands. Upgrading the installed binary
  is a separate operation, such as `brew upgrade <tap>/azami`. The
  default automatic upgrade of stable Azami is a stated goal.
  [Homebrew manual][brew]

| Credential | Setup and scope | Expiry and failure signal |
| --- | --- | --- |
| GitHub App | Create a private organization App, grant repository Contents write, and install on the tap alone. Keep its client ID in a variable and PEM in a source repo Actions secret. Mint an installation token in the bump job immediately before tap checkout, explicitly scoping it to the tap and Contents write. Continue using HTTPS for the tap. This grants repository contents access, wider than one file or branch. | Installation tokens expire in one hour and the action revokes them on job cleanup by default. The PEM has no automatic expiry and needs rotation or revocation. Missing installation, invalid PEM, or wrong permissions show up at token mint, checkout, or push. [GitHub credentials][keys] · [App private keys][pem] · [Token action][mint] |
| Deploy key | Register a dedicated public SSH key in tap Settings → Deploy keys with write access. Store its private key as a source repo Actions secret and pass it to checkout as `ssh-key`, keeping strict host verification and credentials for the subsequent push. Its Git access covers one repository, with repository-wide write rather than fine-grained permission selection. | No automatic expiry. Rotate or remove the key explicitly. Wrong key or SSH connection fails at checkout, while read-only access or branch rules can allow checkout and fail at push. [GitHub deploy keys][keys] · [Pinned checkout inputs][checkout] |

## Operational implications and options

The write path runs once per eligible stable release. If the existing token
expires without renewal, the first subsequent eligible bump that needs a
write, and later ones, can leave the tap on its last successful formula even
with new Release assets online. Automatic consumers of the tap would have
the same stale input. Checkout can succeed while push fails. The existing
workflow can also report successful skips, so a green job alone cannot prove
that the intended formula reached users.

An existing-tools option is to assign a release owner to check the bump job
and compare the official formula version, URLs and hashes with the intended
stable Release every time, then verify `brew update`, `brew upgrade <tap>/azami`
and `azami --version` in isolation. An expiry reminder and a runbook entry
could cover the current credential without a CLI change. Actions failure
notifications cover runs the recipient triggers, so agree who checks
skips or missing runs. After fixing access, rerun the failed bump within
GitHub's 30-day window. It uses the original ref and SHA, so a workflow
edit on a newer commit will not fix that run. If rerun is unavailable or
still uses obsolete auth, an authorized maintainer can verify the assets
and publish the matching formula through the tap's normal review path,
checking the current version first. The work falls on release maintainers.
[Actions notifications][notify] · [GitHub reruns][rerun]

## Checklist to show before requesting approval

1. Identify the chosen credential, its exact tap-only scope and the owner
   for rotation, alerts and recovery. Confirm organization policy and tap
   `main` rules for the intended actor. List any ruleset adjustment for
   approval. [GitHub rulesets][rules]
2. List App registration, installation, client ID and PEM secret, or tap
   deploy key and SSH secret. Show which release job consumes it and when.
3. Show how to rehearse checkout and write on an approved disposable target,
   then verify a real stable bump and public install/upgrade before the
   deadline. Keep the old credential available for rollback until then.
   Revoke it and remove its secret after the new route is proven.

This was static inspection of the checkout and vendor documentation.
No authentication, release run, GitHub settings, or secret values were tested.

[checkout]: https://github.com/actions/checkout/blob/3d3c42e5aac5ba805825da76410c181273ba90b1/action.yml
[brew]: https://docs.brew.sh/Manpage
[keys]: https://docs.github.com/en/authentication/connecting-to-github-with-ssh/managing-deploy-keys
[pem]: https://docs.github.com/en/apps/creating-github-apps/authenticating-with-a-github-app/managing-private-keys-for-github-apps
[mint]: https://github.com/actions/create-github-app-token/blob/main/README.md
[notify]: https://docs.github.com/en/actions/concepts/workflows-and-actions/notifications-for-workflow-runs
[rerun]: https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs
[rules]: https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/managing-rulesets-for-a-repository
