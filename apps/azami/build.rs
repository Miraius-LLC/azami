fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // The debug CLI polls Formation commands on the main thread. Give it
        // the same stack reserve as a typical Unix main thread.
        println!("cargo:rustc-link-arg-bin=azami=/STACK:8388608");
    }
}
