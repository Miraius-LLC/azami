//! Cross-target Clippy uses placeholders because it checks Rust without linking Windows code.

use std::path::Path;
use std::process::{Command, ExitCode};

const TARGET: &str = "x86_64-pc-windows-msvc";
pub(super) const STUB: &str = "AZAMI_XTASK_WINDOWS_CHECK_STUB";

pub(super) fn run() -> bool {
    let Some(libdir) = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--print", "target-libdir", "--target", TARGET])
        .output()
        .ok()
        .filter(|output| output.status.success())
    else {
        eprintln!("Could not locate the {TARGET} Rust target.");
        return false;
    };
    if !Path::new(String::from_utf8_lossy(&libdir.stdout).trim()).is_dir() {
        println!("Windows Clippy skipped. Install the target with `rustup target add {TARGET}`.");
        return true;
    }
    let Ok(exe) = std::env::current_exe() else {
        eprintln!("Could not locate xtask for Windows Clippy.");
        return false;
    };
    // Keep placeholder native artifacts out of any real cross-build.
    let cache = exe.with_file_name("windows-clippy-target");
    Command::new("cargo")
        .args(["clippy", "--locked", "--workspace", "--all-targets"])
        .args(["--target", TARGET, "--target-dir"])
        .arg(cache)
        .args(["--", "-D", "warnings"])
        .env(STUB, "1")
        .env("CC_x86_64_pc_windows_msvc", &exe)
        .env("CXX_x86_64_pc_windows_msvc", &exe)
        .env("AR_x86_64_pc_windows_msvc", &exe)
        .status()
        .inspect_err(|error| eprintln!("Could not run Windows Clippy ({error})."))
        .is_ok_and(|status| status.success())
}

pub(super) fn stub() -> ExitCode {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let output = match arg.as_str() {
            "-o" | "cq" | "crs" | "crus" => args.next(),
            "-E" | "/E" | "-?" | "/?" => return ExitCode::SUCCESS,
            _ => ["-Fo", "/Fo", "-out:", "/out:", "/OUT:"]
                .into_iter()
                .find_map(|prefix| arg.strip_prefix(prefix).map(str::to_owned)),
        };
        if let Some(output) = output {
            return match std::fs::write(output, []) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("Could not create a Windows Clippy placeholder ({error}).");
                    ExitCode::FAILURE
                }
            };
        }
    }
    ExitCode::SUCCESS
}
