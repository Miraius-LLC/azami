use std::{
    error::Error,
    io,
    path::{Path, PathBuf},
    process::Command,
};

const SCHEMA: &str = "azami/v1/formation.proto";
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

pub fn checked_in_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/generated")
}

pub fn generate(output: &Path) -> Result<()> {
    let proto_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("proto");
    let scratch = tempfile::Builder::new()
        .prefix("azami-protocol-")
        .tempdir()?;
    let descriptor = scratch.path().join("formation.pb");
    let result = Command::new(protoc_bin_vendored::protoc_bin_path()?)
        .current_dir(&proto_dir)
        .arg("-I")
        .arg(&proto_dir)
        .arg("-I")
        .arg(protoc_bin_vendored::include_path()?)
        .args(["--include_imports", "--include_source_info", "-o"])
        .arg(&descriptor)
        .arg(SCHEMA)
        .output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "bundled protoc failed ({}): {}",
            result.status,
            String::from_utf8_lossy(&result.stderr)
        ))
        .into());
    }

    connectrpc_build::Config::new()
        .files(&[SCHEMA])
        .descriptor_set(descriptor)
        .out_dir(output)
        .include_file("mod.rs")
        .file_per_package(true)
        .generate_json(false)
        .emit_rerun_directives(false)
        .compile()?;
    Ok(())
}
