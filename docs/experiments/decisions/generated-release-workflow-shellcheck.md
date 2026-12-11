+++
date = "2026-12-11"
area = "Distribution"
title = "Generated release workflow ShellCheck findings"
status = "Declined"
experiment = "Run actionlint 1.7.12 with ShellCheck 0.12.0 on the generated release workflow at c59a8b75. Compare the affected upstream templates and exercise the shell behavior with local fixtures."
result = "Three SC2086 info findings and two SC2129 style findings. Workflow validation with the ShellCheck integration disabled passed. Four local shell checks passed."
reason = "The affected template blocks are unchanged in cargo-dist 0.34.0. Keep the generated workflow and the pinned version. Revisit when upstream fixes the blocks or the workflow begins using a container or different host runner."
+++

The [generated workflow](../../../.github/workflows/release.yml) comes from
cargo-dist 0.33.0. The
[configuration reference](https://axodotdev.github.io/cargo-dist/book/reference/config.html)
describes runner selection, action pinning, and additional jobs or setup
steps. These options provide no way to rewrite the affected built-in
shell statements. The relevant blocks match in the
[0.33.0 template](https://github.com/axodotdev/cargo-dist/blob/v0.33.0/cargo-dist/templates/ci/github/release.yml.j2)
and the
[0.34.0 template](https://github.com/axodotdev/cargo-dist/blob/v0.34.0/cargo-dist/templates/ci/github/release.yml.j2).
Editing the generated YAML would be lost when the workflow is regenerated.

| Finding at `c59a8b75` | Impact in the current configuration |
| --- | --- |
| SC2086 at line 128 | `$GITHUB_PATH` is unquoted in the Rust installation step guarded by `matrix.container`. Neither target in the release rehearsal plan uses a container, so the step is skipped. |
| SC2129 at lines 155–157 and 202–204 | Separate, quoted appends write the multiline output header, paths, and terminator to `GITHUB_OUTPUT`. Grouping the appends would address a style finding. Both blocks preserved existing output and produced the expected delimiters in local fixtures. |
| SC2086 at line 277 | The notes redirect assumes a temporary path without whitespace or glob characters. The host job uses GitHub-hosted Ubuntu, and the [GitHub runner context example](https://docs.github.com/en/actions/reference/workflows-and-actions/contexts#example-contents-of-the-runner-context) shows a path with that shape. Treat this as a runner assumption and revisit it if the environment changes. |
| SC2086 at line 279 | The unquoted prerelease expansion is intentional. The workflow expression supplies either the literal `--prerelease` as one argument or an empty value that contributes no argument. Quoting the empty value would pass an extra empty argument. |

The local checks used the workflow shell blocks with synthetic manifests
and a stub `gh` to verify the notes and arguments in both stable and
prerelease cases. No hosted release was run. The path assumption remains
relevant to runner changes, and the container step remains relevant if
either build target starts using a container.
