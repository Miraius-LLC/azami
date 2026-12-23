use std::{fs, path::Path, process::Command};

pub(crate) fn isolate_service(command: &mut Command, home: &Path) {
    const { assert!(azami_config::TEST_FIXTURES_ENABLED) };
    fs::create_dir_all(home).unwrap();
    fs::write(home.join(".azami-service-fixture"), "").unwrap();
    command.env("AZAMI_TEST_SERVICE_HOME", home);
}
