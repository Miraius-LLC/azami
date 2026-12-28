use serde::Deserialize;

#[derive(Deserialize)]
struct Manifest {
    workspace: Workspace,
}

#[derive(Deserialize)]
struct Workspace {
    package: WorkspacePackage,
    members: Vec<String>,
}

#[derive(Deserialize)]
struct WorkspacePackage {
    version: String,
}

#[derive(Deserialize)]
struct MemberManifest {
    package: MemberPackage,
}

#[derive(Deserialize)]
struct MemberPackage {
    name: String,
}

#[derive(Deserialize)]
struct Lockfile {
    package: Vec<LockedPackage>,
}

#[derive(Deserialize)]
struct LockedPackage {
    name: String,
    version: String,
    source: Option<String>,
}

pub fn check(tag: &str, object: &str, strict: bool) -> Result<(), String> {
    let Some(expected) = publication_version(tag) else {
        return if strict {
            Err(format!(
                "Expected a stable or numbered RC tag (v0.0.3-rc.1), got {tag:?}."
            ))
        } else {
            Ok(())
        };
    };
    let commit = git(&[
        "rev-parse",
        "--verify",
        "--end-of-options",
        &format!("{object}^{{commit}}"),
    ])
    .map_err(|error| format!("Could not resolve the commit for release tag {tag} ({error})."))?;
    let commit = commit.trim();

    let manifest: Manifest = read_toml(commit, "Cargo.toml")?;
    let actual = manifest.workspace.package.version;
    if actual != expected {
        return Err(format!(
            "Release tag {tag} does not match workspace.package.version in Cargo.toml ({actual})."
        ));
    }

    let lock: Lockfile = read_toml(commit, "Cargo.lock")?;
    for member in manifest.workspace.members {
        let manifest: MemberManifest = read_toml(commit, &format!("{member}/Cargo.toml"))?;
        let name = manifest.package.name;
        let entry = lock
            .package
            .iter()
            .find(|entry| entry.name == name && entry.source.is_none())
            .ok_or_else(|| format!("Cargo.lock is missing workspace package {name} for {tag}."))?;
        if entry.version != expected {
            return Err(format!(
                "Release tag {tag} does not match Cargo.lock for {name} ({}).",
                entry.version
            ));
        }
    }
    // Only pre-push checks the tag object. Rehearsals accept a bare commit.
    if !strict
        && std::env::var_os("AZAMI_CHECK_RELEASE_ANNOTATION").is_some()
        && !git(&[
            "ls-tree",
            commit,
            "--",
            "xtask/release/windows-verify-step.yml",
        ])?
        .is_empty()
    {
        let guidance = "Expected an annotated release tag. See docs/release-candidates.md#prepare-before-tagging.";
        let annotated = git(&["cat-file", "tag", object]).map_err(|_| guidance.to_owned())?;
        let (_, message) = annotated.split_once("\n\n").ok_or(guidance)?;
        crate::windows_release::check_annotation(message).map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn check_plugin_compatibility() -> Result<(), String> {
    if git(&["rev-parse", "--is-shallow-repository"])?.trim() == "true" {
        return Err("The plugin API release check requires the full Git history and tags.".into());
    }
    let tags = git(&["tag", "--merged", "HEAD"])
        .map_err(|error| format!("Could not list release tags ({error})."))?;
    let Some(tag) = tags
        .lines()
        .filter_map(|tag| release_version(tag).map(|(_, version)| (version, tag)))
        .max()
        .map(|(_, tag)| tag)
    else {
        println!("Skipping the azami-plugin compatibility check: no previous release tag.");
        return Ok(());
    };

    let baseline =
        if tag == "v0.0.2" && env!("CARGO_PKG_VERSION").split('-').next() == Some("0.0.3") {
            // This commit contains the accepted v0.0.3 plugin API breaks.
            "a942401d0378b4e86b246123aff89db2330b85f5".to_owned()
        } else {
            format!("refs/tags/{tag}")
        };
    println!("Checking the azami plugin API against {baseline}.");
    let status = crate::git_environment::command("mise")
        .args([
            "exec",
            "cargo-semver-checks@release",
            "--",
            "cargo",
            "semver-checks",
            "check-release",
            "--package",
            "azami-plugin",
            "--baseline-rev",
            &baseline,
            "--release-type",
            "minor",
        ])
        .status()
        .map_err(|error| format!("Could not start cargo-semver-checks ({error})."))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "The plugin API compatibility check against {baseline} failed ({status})."
        ))
    }
}

pub fn is_newer(candidate: &str, current: &str) -> Result<bool, String> {
    let (_, candidate) = release_version(candidate).ok_or_else(|| invalid_tag(candidate))?;
    let (_, current) = release_version(current).ok_or_else(|| invalid_tag(current))?;
    Ok(candidate > current)
}

fn invalid_tag(tag: &str) -> String {
    format!("Expected a stable release tag such as v0.0.1, got {tag:?}.")
}

// Publication accepts numbered candidates; stable comparators deliberately do not.
pub(crate) fn publication_version(tag: &str) -> Option<&str> {
    if let Some((version, _)) = release_version(tag) {
        return Some(version);
    }
    let (base, number) = tag.split_once("-rc.")?;
    release_version(base)?;
    let number_value: u64 = number.parse().ok()?;
    (number_value > 0 && number_value.to_string() == number)
        .then(|| tag.strip_prefix('v'))
        .flatten()
}

fn release_version(tag: &str) -> Option<(&str, [u64; 3])> {
    let version = tag.strip_prefix('v')?;
    let mut parts = version.split('.');
    let mut numbers = [0; 3];
    for number in &mut numbers {
        let part = parts.next()?;
        *number = part.parse().ok()?;
        if number.to_string() != part {
            return None;
        }
    }
    parts.next().is_none().then_some((version, numbers))
}

fn read_toml<T: serde::de::DeserializeOwned>(commit: &str, path: &str) -> Result<T, String> {
    let text = git(&["show", &format!("{commit}:{path}")])
        .map_err(|error| format!("Could not read {path} from {commit} ({error})."))?;
    toml::from_str(&text)
        .map_err(|error| format!("Could not parse {path} from {commit} ({error})."))
}

fn git(args: &[&str]) -> Result<String, String> {
    let output = crate::git_environment::command("git")
        .args(args)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    String::from_utf8(output.stdout).map_err(|error| error.to_string())
}

#[cfg(test)]
mod candidate_tests {
    use super::*;
    #[test]
    fn candidate_publication_does_not_widen_stable_selection() {
        assert_eq!(publication_version("v0.0.3-rc.1"), Some("0.0.3-rc.1"));
        assert_eq!(publication_version("v0.0.3"), Some("0.0.3"));
        for tag in [
            "v0.0.3-rc",
            "v0.0.3-rc.0",
            "v0.0.3-rc.01",
            "v0.0.3-dev",
            "v0.0.3-beta.1",
            "v0.0.3+build",
            "v0.0.3-rc.1+build",
            "v00.0.3-rc.1",
        ] {
            assert!(publication_version(tag).is_none(), "{tag}");
        }
        assert!(release_version("v0.0.3-rc.1").is_none());
        assert!(is_newer("v0.0.3-rc.1", "v0.0.2").is_err());
    }
}
