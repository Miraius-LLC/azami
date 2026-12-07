use std::{collections::BTreeMap, error::Error, ffi::OsString, fs, io, path::Path};

#[path = "../codegen.rs"]
mod codegen;

fn files_in(directory: &Path) -> io::Result<BTreeMap<OsString, Vec<u8>>> {
    fs::read_dir(directory)?
        .map(|entry| {
            let entry = entry?;
            Ok((entry.file_name(), fs::read(entry.path())?))
        })
        .collect()
}

#[test]
fn checked_in_bindings_match_regeneration() -> Result<(), Box<dyn Error + Send + Sync>> {
    let output = tempfile::Builder::new()
        .prefix("azami-protocol-")
        .tempdir()?;
    codegen::generate(output.path())?;
    let generated = files_in(output.path())?;
    let checked_in = files_in(&codegen::checked_in_dir())?;
    let regenerate = "cargo run --locked -p azami-protocol --example regenerate";

    assert_eq!(
        checked_in.keys().collect::<Vec<_>>(),
        generated.keys().collect::<Vec<_>>(),
        "generated file list changed; run `{regenerate}` and remove obsolete outputs"
    );
    for (name, contents) in generated {
        assert!(
            checked_in[&name] == contents,
            "{name:?} is stale; run `{regenerate}`"
        );
    }
    Ok(())
}
