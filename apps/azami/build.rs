use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Native Windows debug checks overflowed the default main-thread
        // stack. The required frames are not yet identified. This reserve
        // applies to every profile, including release.
        println!("cargo:rustc-link-arg-bin=azami=/STACK:8388608");
    }
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let directory = manifest.join("../../locales");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut catalogs = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension == "ftl") {
            let tag = path.file_stem().unwrap().to_string_lossy();
            catalogs.push(format!("({tag:?}, include_str!({:?})),", path));
        }
    }
    catalogs.sort();
    let output = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("formation_catalogs.rs");
    fs::write(output, format!("&[{}]", catalogs.join("\n")))
}
