use std::{env, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    if args == ["--version"] {
        println!("{}", env::var("FIXTURE_VERSION").unwrap_or_else(|_| "1.2.3".into()));
        return fixture_exit("FIXTURE_VERSION_EXIT");
    }
    println!("{}", env::current_dir().unwrap().display());
    println!("{}", env::var("OPENSPEC_TELEMETRY").unwrap());
    for arg in args {
        println!("{arg}");
    }
    eprintln!("validator diagnostic");
    fixture_exit("FIXTURE_EXIT")
}

fn fixture_exit(key: &str) -> ExitCode {
    ExitCode::from(env::var(key).ok().map(|code| code.parse::<u8>().unwrap()).unwrap_or(0))
}
