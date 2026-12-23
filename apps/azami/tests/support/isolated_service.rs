use std::{fs, path::Path, process::Command};

pub(crate) fn isolate_service(command: &mut Command, root: &Path) {
    const { assert!(azami_config::TEST_FIXTURES_ENABLED) };
    fs::create_dir_all(root).unwrap();
    fs::write(root.join(".azami-service-fixture"), "").unwrap();
    command.env("AZAMI_TEST_SERVICE_HOME", root);
    #[cfg(windows)]
    command.env("LOCALAPPDATA", root);
}
