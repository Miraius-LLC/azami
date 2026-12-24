use std::{fs, path::Path};

/// Stops skill discovery before it reaches the developer's directories above the fixture.
pub fn isolate_skill_discovery(root: &Path) {
    fs::create_dir(root.join(".git")).unwrap();
}
