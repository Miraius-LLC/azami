use std::{fs, io::Write as _, path::Path};

pub(super) fn register(config_home: &Path) {
    let directory = config_home.join("herdr");
    fs::create_dir_all(&directory).unwrap();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/herdr/popup/herdr-plugin.toml")
        .canonicalize()
        .unwrap();
    let registration = serde_json::to_vec(&serde_json::json!([{
        "plugin_id": "azami", "manifest_path": manifest, "enabled": true
    }]))
    .unwrap();
    // A CLI retry can read the registry while the fixture starts a Worker.
    let mut pending = tempfile::NamedTempFile::new_in(&directory).unwrap();
    pending.write_all(&registration).unwrap();
    pending.persist(directory.join("plugins.json")).unwrap();
}
