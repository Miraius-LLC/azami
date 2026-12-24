#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "peer/unix.rs"]
mod unix;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::io::Result<()> {
    unix::run().await
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn main() {
    eprintln!("The end-to-end peers require Unix controlling terminals.");
    std::process::exit(2);
}
