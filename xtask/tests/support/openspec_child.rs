use std::{env, ffi::OsStr, process::ExitCode};

fn main() -> ExitCode {
    let pinned = env::current_exe().unwrap().file_stem() == Some(OsStr::new("bunx"));
    let args: Vec<_> = env::args().skip(1).collect();
    if !pinned && args == ["--version"] {
        println!(
            "{}",
            env::var("FIXTURE_VERSION").unwrap_or_else(|_| "1.2.3".into())
        );
        return ExitCode::SUCCESS;
    }
    println!("{}", env::current_dir().unwrap().display());
    println!("{}", env::var("OPENSPEC_TELEMETRY").unwrap());
    for arg in args {
        println!("{arg}");
    }
    if pinned {
        eprintln!("pinned diagnostic");
        ExitCode::from(8)
    } else {
        eprintln!("local diagnostic");
        ExitCode::SUCCESS
    }
}
