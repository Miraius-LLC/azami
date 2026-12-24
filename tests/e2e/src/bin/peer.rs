#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    azami_e2e::run_peer().await
}

#[cfg(windows)]
#[tokio::main(flavor = "current_thread")]
async fn main() -> azami_e2e::Result<()> {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|mode| mode == "app-server")
    {
        azami_e2e::providers::run().await
    } else {
        azami_e2e::platform::windows::run_relay().await
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn main() {
    eprintln!("The end-to-end peers require Unix controlling terminals.");
    std::process::exit(2);
}
