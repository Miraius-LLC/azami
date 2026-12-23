use std::{fs, path::Path};

pub(super) fn register(config_home: &Path) {
    let directory = config_home.join("herdr");
    fs::create_dir_all(&directory).unwrap();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/herdr/popup/herdr-plugin.toml")
        .canonicalize()
        .unwrap();
    fs::write(
        directory.join("plugins.json"),
        serde_json::to_vec(&serde_json::json!([{
            "plugin_id": "azami", "manifest_path": manifest, "enabled": true
        }]))
        .unwrap(),
    )
    .unwrap();
}
