use std::process::{Command, ExitCode};

pub fn run(suite: Option<&str>) -> ExitCode {
    match check(suite) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("Could not run end-to-end checks: {error}");
            ExitCode::FAILURE
        }
    }
}

fn check(suite: Option<&str>) -> std::io::Result<bool> {
    let cargo = |args: &[&str]| {
        Command::new("cargo")
            .current_dir(super::workspace_root())
            .args(args)
            .status()
    };
    if !cargo(&[
        "build",
        "--locked",
        "-p",
        "azami",
        "-p",
        "azami-e2e",
        "--bins",
    ])?
    .success()
    {
        return Ok(false);
    }
    let dir = std::env::current_exe()?
        .parent()
        .ok_or_else(|| std::io::Error::other("Cannot locate the end-to-end executables"))?
        .to_owned();
    let executable = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    if suite != Some("herdr")
        && !Command::new(executable("azami-e2e"))
            .arg(executable("azami"))
            .status()?
            .success()
    {
        return Ok(false);
    }
    if suite != Some("plain") {
        return Ok(Command::new("cargo")
            .current_dir(super::workspace_root())
            .args([
                "run",
                "--locked",
                "-p",
                "azami-plugin-herdr",
                "--example",
                "e2e",
                "--",
            ])
            .arg(executable("azami"))
            .status()?
            .success());
    }
    Ok(true)
}
