use std::io;
use std::process::{Command, ExitCode, Stdio};
use std::time::Instant;

fn main() -> io::Result<ExitCode> {
    let mut args = std::env::args_os().skip(1);
    let case = args.next().expect("case label");
    let index = args.next().expect("sample index");
    let program = args.next().expect("command");
    let start = Instant::now();
    let result = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    let ns = start.elapsed().as_nanos();
    println!(
        "{}\t{}\t{}\t{}",
        case.to_string_lossy(),
        index.to_string_lossy(),
        result.code().unwrap_or(-1),
        ns,
    );
    Ok(ExitCode::SUCCESS)
}
