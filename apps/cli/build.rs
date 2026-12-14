mod build_identity;
#[path = "../../locales/check.rs"]
mod catalog;

#[derive(Debug, thiserror::Error)]
enum BuildError {
    #[error(transparent)]
    Catalog(#[from] azami_i18n::CatalogCheckError),
    #[error(transparent)]
    Identity(#[from] build_identity::BuildIdentityError),
}

fn main() -> Result<(), BuildError> {
    catalog::check()?;
    let manifest = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.parent().unwrap().parent().unwrap();
    let output =
        std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("build_identity.rs");
    build_identity::generate(root, &output, &std::env::var("CARGO_PKG_VERSION").unwrap())?;
    Ok(())
}
