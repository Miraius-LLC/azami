fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Native Windows debug checks overflowed the default main-thread
        // stack. The required frames are not yet identified. This reserve
        // applies to every profile, including release.
        println!("cargo:rustc-link-arg-bin=azami=/STACK:8388608");
    }
}
