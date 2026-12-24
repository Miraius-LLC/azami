# Contributing to Azami

By participating, you agree to our [Code of Conduct](CODE_OF_CONDUCT.md).

1. [Prepare and verify your checkout](#set-up-your-checkout).
2. For a typo, documentation correction, or behavior-preserving refactor, make
   the change on your branch. For a user-visible behavior change,
   [propose it first](#propose-a-change).
3. [Run the checks and open a pull request](#check-your-work-and-open-a-pull-request)
   against `develop`.

## Set up your checkout

Fork Azami on GitHub and include the `develop` branch in your fork. Copy the
clone URL of your fork and use it in place of `YOUR_FORK_URL`.

```sh
git clone --branch develop YOUR_FORK_URL azami
cd azami
git switch -c clarify-setup-docs
```

Follow the [development setup](docs/development.md#set-up-and-check-a-checkout)
to install the tools, including the pinned external OpenSpec CLI, enable the
Git hooks, and run the initial workspace check.

## Check your work and open a pull request

Write code comments, documentation, and commit messages in English.
Follow the [naming conventions](docs/conventions/naming.md) and run the
workspace check with `mise run check` in your checkout before pushing. The
[standalone check](docs/development.md#set-up-and-check-a-checkout) needs no shared service.
For changes that affect the Ledger, test with SQLite and
[PostgreSQL 19](docs/development.md#continuous-integration) and report the
number of passing tests separately for each backend. Pull requests rely on
local verification. The maintainer runs checks on macOS, Windows, and Linux
for integration candidates. GitHub Actions runs the full platform
checks [before a release is tagged](docs/release-candidates.md#prepare-before-tagging).

Stage the files you changed before committing. Begin the commit subject with exactly one
emoji from the [gitmoji list](https://gitmoji.dev/), followed by one ASCII
space and a short English summary.

```sh
git commit -m "📝 Clarify setup guidance"
git push -u origin clarify-setup-docs
```

On GitHub, open a pull request from your branch to `develop` in the Azami
repository. Explain what changed and why, link the relevant issue, OpenSpec
proposal, or ADR when one exists, and include the checks you ran.
When a change includes a performance or latency trial, include its
[record and generated index update](docs/experiments/README.md#record-improvement-decisions)
in the same change, regardless of its outcome.

### Design and review

Account for implementation effort and runtime cost. Use the
[experiment guide](docs/experiments/README.md) to substantiate performance
claims. For a change that affects an upgrade, follow the
[Ledger compatibility policy](docs/adr/0005-storage-and-speed.md#migrations-and-version-compatibility)
and record the operator action in the [release record](docs/release.md#release-records).

Check correctness and answer these five questions during review.

- Does a change to one rule require edits to copies, lists, or records elsewhere?
- Does each piece support the current workflow? Leave deferred features out
  of the current specification.
- Can the next contributor find the relevant code and tell where a change belongs?
- Does each type, function, and crate have a clear and focused responsibility?
- Does this add steps, things to remember, or settings for Operators, users,
  or contributors? Is each addition necessary to protect users from harm?

Remove unused code, configuration, and tests unless they serve a documented
purpose. Verify the affected behavior after a removal with the same care as
after an addition.

## Propose a change

Start with an OpenSpec proposal before changing user-visible behavior, such
as the CLI, API, protocol, deployment contracts, or ledger data. Contributor-only
changes to CI, Git hooks, or development tasks can go directly into a pull
request, as can behavior-preserving edits such as typo fixes and refactors.

1. Find the current behavior contract in the applicable delta specification
   under [OpenSpec changes](openspec/changes/). Read the relevant
   `specs/<capability>/spec.md` inside that change. If the capability has a
   consolidated specification, check [OpenSpec specs](openspec/specs/) as well.
2. Create a named change. For example, run
   `sh .config/openspec-ci new change improve-setup-guidance`.
   Use the external OpenSpec version listed in `.config/openspec-version`.
3. Under `openspec/changes/improve-setup-guidance/`, explain the problem and
   scope in `proposal.md` and record the design and implementation tasks.
   Write the behavior and scenarios in a delta file at
   `openspec/changes/<change>/specs/<capability>/spec.md` for each affected
   capability, substituting the change and capability names. Validate the
   proposal with `sh .config/openspec-ci validate improve-setup-guidance --strict`.
4. Open a draft pull request with the proposal for feedback before
   implementing the behavior. Once the proposal is agreed on, add the
   implementation to the same pull request and mark it ready for review.
   If the proposal merges separately, link its pull request from the
   implementation pull request.

Write an architecture decision record (ADR) when a change makes or revises a
lasting decision about system structure, boundaries, or compatibility. Use
the [existing ADRs](docs/adr/) as examples. Capture the context, decision,
and alternatives so future contributors can understand the choice.
