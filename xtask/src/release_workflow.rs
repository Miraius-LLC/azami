//! Keep the intentional pre-plan guard compatible with cargo-dist's CI overlay.
use std::{fs, io::Write, path::Path};

const CHECK: &str = include_str!("../release/check-step.yml");
const CANDIDATE: &str = include_str!("../release/candidate-step.yml");
const GUARD: &str = include_str!("../release/guard-step.yml");
const WINDOWS_VERIFY: &str = include_str!("../release/windows-verify-step.yml");
const WINDOWS_FETCH: &str = include_str!("../release/windows-fetch-step.yml");

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Could not access release workflow: {0}")]
    Io(#[from] std::io::Error),
    #[error("dist generate failed; install cargo-dist 0.34.0 and retry")]
    Generate,
    #[error(
        "Could not snapshot checkout inputs; run from a Git checkout with regular UTF-8 source paths"
    )]
    Snapshot,
    #[error("cargo-dist plan template changed; review the publication guard placement")]
    Template,
    #[error("Release workflow differs; run cargo xtask release-workflow --write")]
    Different,
}

fn guarded(source: &str) -> Result<String, Error> {
    let (plan, _) = source
        .split_once("  build-local-artifacts:")
        .ok_or(Error::Template)?;
    let anchor = "      - name: Install dist\n";
    if plan.matches(anchor).count() != 1 || source.contains(GUARD) {
        return Err(Error::Template);
    }
    let check_anchor = "      - name: Cache dist\n";
    if plan.matches(check_anchor).count() != 1 || source.contains(CHECK) {
        return Err(Error::Template);
    }
    let source = source
        .replacen(anchor, &format!("{GUARD}{anchor}"), 1)
        .replacen(
            check_anchor,
            &format!("{CHECK}{WINDOWS_VERIFY}{check_anchor}"),
            1,
        );
    let (before_publisher, publisher_tail) = source
        .split_once("      - name: Create GitHub Release\n")
        .ok_or(Error::Template)?;
    let (publisher, after_publisher) = publisher_tail
        .split_once("  custom-homebrew-bump:")
        .ok_or(Error::Template)?;
    if publisher.matches("gh release create ").count() != 1 || publisher.contains("\n      - ") {
        return Err(Error::Template);
    }
    let mut source =
        format!("{before_publisher}{CANDIDATE}\n  custom-homebrew-bump:{after_publisher}");
    for (old, new) in [
        (
            "      publishing: ${{ !github.event.pull_request }}\n    env:\n",
            "      publishing: ${{ !github.event.pull_request }}\n      windows_artifact: ${{ steps.windows-candidate.outputs.artifact_name }}\n    permissions:\n      actions: read\n      attestations: read\n      contents: write\n    env:\n",
        ),
        (
            "      - id: host\n",
            &format!("{WINDOWS_FETCH}      - id: host\n"),
        ),
        (
            "(!github.event.pull_request && format('host",
            "(!github.event.pull_request && !contains(github.ref_name, '-rc.') && format('host",
        ),
        (
            "          cat plan-dist-manifest.json",
            "          if [[ \"$GITHUB_EVENT_NAME\" == push ]]; then bash .config/release/check-plan.sh plan-dist-manifest.json \"$GITHUB_REF_NAME\"; fi\n          cat plan-dist-manifest.json",
        ),
        (
            "          dist host ${{ needs.plan.outputs.tag-flag }} --steps=upload --steps=release --output-format=json > dist-manifest.json",
            "          bash .config/release/check-plan.sh target/distrib/plan-dist-manifest.json \"$GITHUB_REF_NAME\"\n          if [[ \"$GITHUB_REF_NAME\" == *-rc.* ]]; then\n            dist plan ${{ needs.plan.outputs.tag-flag }} --output-format=json > dist-manifest.json\n          else\n            dist host ${{ needs.plan.outputs.tag-flag }} --steps=upload --steps=release --output-format=json > dist-manifest.json\n          fi\n          bash .config/release/check-plan.sh dist-manifest.json \"$GITHUB_REF_NAME\"",
        ),
        // GitHub accepts both forms; the pinned actionlint recognizes only ./.
        (
            "    uses: $/.github/workflows/homebrew-bump.yml",
            "    uses: ./.github/workflows/homebrew-bump.yml",
        ),
        (
            "|| 'plan' }} --output-format=json > plan-dist-manifest.json",
            "|| (!github.event.pull_request && format('plan --tag={0}', github.ref_name)) || 'plan' }} --output-format=json > plan-dist-manifest.json",
        ),
    ] {
        if source.matches(old).count() != 1 {
            return Err(Error::Template);
        }
        source = source.replacen(old, new, 1);
    }
    Ok(source)
}

pub fn run(root: &Path, write: bool) -> Result<(), Error> {
    run_with_generator(root, write, |scratch| {
        let status = crate::git_environment::command("dist")
            .args(["generate", "--mode", "ci"])
            .current_dir(scratch)
            .status()?;
        if !status.success() {
            return Err(Error::Generate);
        }
        Ok(())
    })
}

fn run_with_generator(
    root: &Path,
    write: bool,
    generate: impl FnOnce(&Path) -> Result<(), Error>,
) -> Result<(), Error> {
    let workflow = root.join(".github/workflows/release.yml");
    let original = fs::read_to_string(&workflow)?;
    let scratch = tempfile::tempdir()?;
    // Copy the checkout contents, including unstaged source changes, without
    // Git state, ignored build products, or links back into the real checkout.
    let files = crate::git_environment::command("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .current_dir(root)
        .output()?;
    if !files.status.success() {
        return Err(Error::Snapshot);
    }
    for name in files
        .stdout
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
    {
        let name = std::str::from_utf8(name).map_err(|_| Error::Snapshot)?;
        let source = root.join(name);
        if !source.exists() {
            continue;
        }
        if !fs::symlink_metadata(&source)?.is_file() {
            return Err(Error::Snapshot);
        }
        let destination = scratch.path().join(name);
        fs::create_dir_all(destination.parent().ok_or(Error::Template)?)?;
        fs::copy(source, destination)?;
    }
    let manifest = scratch.path().join("Cargo.toml");
    let contents = fs::read_to_string(&manifest)?;
    let setting = "allow-dirty = [\"ci\"]\n";
    if contents.matches(setting).count() != 1 {
        return Err(Error::Template);
    }
    fs::write(manifest, contents.replacen(setting, "", 1))?;
    generate(scratch.path())?;
    let generated = guarded(&fs::read_to_string(
        scratch.path().join(".github/workflows/release.yml"),
    )?)?;
    if write {
        let mut replacement =
            tempfile::NamedTempFile::new_in(workflow.parent().ok_or(Error::Template)?)?;
        replacement.write_all(generated.as_bytes())?;
        replacement
            .as_file()
            .set_permissions(fs::metadata(&workflow)?.permissions())?;
        replacement
            .persist(workflow)
            .map_err(|error| Error::Io(error.error))?;
    } else if original != generated {
        return Err(Error::Different);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlays_release_gates_and_rejects_template_drift() {
        let source = UPSTREAM;
        let result = guarded(source).unwrap();
        assert_eq!(result.matches(GUARD).count(), 1);
        assert!(result.find(GUARD).unwrap() < result.find("  build-local-artifacts:").unwrap());
        assert!(result.find(WINDOWS_VERIFY).unwrap() < result.find("host --steps=create").unwrap());
        assert!(result.find(WINDOWS_FETCH).unwrap() < result.find("dist host ").unwrap());
        assert!(
            result
                .contains("windows_artifact: ${{ steps.windows-candidate.outputs.artifact_name }}")
        );
        assert!(result.contains("    uses: ./.github/workflows/homebrew-bump.yml\n"));
        assert!(guarded(&result).is_err());
        assert!(guarded(&source.replace("Install dist", "Install distribution tool")).is_err());
    }

    fn fixture() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        assert!(
            crate::git_test_support::isolated_command("git")
                .args(["init", "-q"])
                .current_dir(root.path())
                .status()
                .unwrap()
                .success()
        );
        fs::create_dir_all(root.path().join(".github/workflows")).unwrap();
        fs::write(
            root.path().join("Cargo.toml"),
            "[workspace.metadata.dist]\nallow-dirty = [\"ci\"]\n",
        )
        .unwrap();
        fs::write(
            root.path().join(".github/workflows/release.yml"),
            "original workflow\n",
        )
        .unwrap();
        root
    }

    const UPSTREAM: &str = r#"  plan:
      publishing: ${{ !github.event.pull_request }}
    env:
      - name: Install dist
      - name: Cache dist
          dist ${{ (!github.event.pull_request && format('host --steps=create --tag={0}', github.ref_name)) || 'plan' }} --output-format=json > plan-dist-manifest.json
          cat plan-dist-manifest.json
  build-local-artifacts:
      - uses: actions/example@expected
  host:
      - id: host
          dist host ${{ needs.plan.outputs.tag-flag }} --steps=upload --steps=release --output-format=json > dist-manifest.json
      - name: Create GitHub Release
        run: gh release create example
  custom-homebrew-bump:
    uses: $/.github/workflows/homebrew-bump.yml
"#;

    #[test]
    fn checks_full_contents_and_only_writes_after_success() {
        let fixture = fixture();
        let root = fixture.path();
        let workflow = root.join(".github/workflows/release.yml");
        let manifest = fs::read(root.join("Cargo.toml")).unwrap();
        let expected = guarded(UPSTREAM).unwrap();
        let generate = |scratch: &Path| {
            assert_ne!(scratch, root);
            assert!(
                !fs::read_to_string(scratch.join("Cargo.toml"))
                    .unwrap()
                    .contains("allow-dirty")
            );
            fs::write(scratch.join(".github/workflows/release.yml"), UPSTREAM)?;
            Ok(())
        };
        assert!(matches!(
            run_with_generator(root, false, generate),
            Err(Error::Different)
        ));
        assert_eq!(
            fs::read_to_string(&workflow).unwrap(),
            "original workflow\n"
        );
        run_with_generator(root, true, generate).unwrap();
        assert_eq!(fs::read_to_string(&workflow).unwrap(), expected);
        let modified = fs::metadata(&workflow).unwrap().modified().unwrap();
        run_with_generator(root, false, generate).unwrap();
        assert_eq!(
            fs::metadata(&workflow).unwrap().modified().unwrap(),
            modified
        );
        fs::write(&workflow, expected.replace("@expected", "@changed")).unwrap();
        assert!(matches!(
            run_with_generator(root, false, generate),
            Err(Error::Different)
        ));
        assert!(fs::read_to_string(&workflow).unwrap().contains("@changed"));
        assert_eq!(fs::read(root.join("Cargo.toml")).unwrap(), manifest);
    }

    #[test]
    fn failed_or_interrupted_generation_never_touches_checkout() {
        for write in [false, true] {
            let fixture = fixture();
            let root = fixture.path();
            let workflow = root.join(".github/workflows/release.yml");
            let manifest = root.join("Cargo.toml");
            let before = (fs::read(&manifest).unwrap(), fs::read(&workflow).unwrap());
            let mtimes = (
                fs::metadata(&manifest).unwrap().modified().unwrap(),
                fs::metadata(&workflow).unwrap().modified().unwrap(),
            );
            assert!(matches!(
                run_with_generator(root, write, |scratch| {
                    fs::write(
                        scratch.join(".github/workflows/release.yml"),
                        "partial output",
                    )?;
                    Err(Error::Generate)
                }),
                Err(Error::Generate)
            ));
            let interrupted = std::panic::catch_unwind(|| {
                run_with_generator(root, write, |scratch| {
                    fs::write(
                        scratch.join(".github/workflows/release.yml"),
                        "partial output",
                    )?;
                    panic!("simulated interrupted generation");
                })
            });
            assert!(interrupted.is_err());
            assert_eq!(
                (fs::read(&manifest).unwrap(), fs::read(&workflow).unwrap()),
                before
            );
            assert_eq!(
                (
                    fs::metadata(&manifest).unwrap().modified().unwrap(),
                    fs::metadata(&workflow).unwrap().modified().unwrap()
                ),
                mtimes
            );
        }
    }

    #[test]
    fn inherited_git_environment_cannot_modify_another_repository() {
        if crate::git_test_support::in_decoy(
            "release_workflow::tests::inherited_git_environment_cannot_modify_another_repository",
        ) {
            return;
        }
        checks_full_contents_and_only_writes_after_success();
    }
}
