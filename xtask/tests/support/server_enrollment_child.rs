use std::{
    env, fs::{self, OpenOptions}, io::{self, Read, Write}, path::PathBuf, process::{self, Command, Stdio},
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let state = PathBuf::from(env::var_os("ENROLLMENT_FIXTURE").unwrap());
    let mark = |step: &str| {
        let mut trace = OpenOptions::new().create(true).append(true).open(&state).unwrap();
        writeln!(trace, "{step}").unwrap();
    };
    if args == ["restart", "--timeout", "12", "fixture"] {
        mark("restarted");
        return;
    }
    assert_eq!(args[0], "exec");
    let cli = args.iter().position(|arg| arg == "azami").unwrap();
    assert_eq!(args[cli - 1], "fixture");
    assert_eq!(args[cli + 1..cli + 3], ["--lang", "en"]);
    let command = args[cli + 3..].iter().map(String::as_str).collect::<Vec<_>>();
    match command.as_slice() {
        ["node", "add", "https://localhost:8320"] => {
            assert_eq!(args[1], "-it");
            let history = fs::read_to_string(&state).unwrap_or_default();
            if history.contains("ready\n") {
                mark("resumed");
            } else {
                mark("registered");
                println!("Approval code ABCDE-FGHIJ\nVerification phrase KLMNO-PQRST");
                // Approval runs in a separate PTY. The fixture simulates the
                // real requester's long-poll until the approver marks success.
                let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while !fs::read_to_string(&state).unwrap().contains("approved\n") {
                    assert!(std::time::Instant::now() < deadline, "approval missing");
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            }
            println!("Registration is ready on https://localhost:8320.\nRegister Worker Node fixture-node.\nservice_manager_unavailable");
            process::exit(5);
        }
        ["server", "node", "add", "--config", "/fixture/server.toml"] => {
            assert_eq!(args[1], "-it");
            if env::var("ENROLLMENT_REFUSAL").as_deref() == Ok("enrollment_terminal_required") {
                eprintln!("enrollment_terminal_required: An interactive terminal is required.");
                process::exit(2);
            }
            prompt("Approval code:", "ABCDE-FGHIJ");
            prompt("Leave it blank to exit:", "KLMNO-PQRST");
            mark("approved");
            println!("Approved. The requester can finish registration.");
        }
        ["server", "show", "--config", "/fixture/server.toml"] => mark("ready"),
        ["worker", "start"] => {
            assert_eq!(args[1], "-it");
            assert!(Command::new("/bin/stty").args(["-icanon", "-isig", "-echo"])
                .stdin(Stdio::inherit()).status().unwrap().success());
            println!("Worker connected and running.");
            let mut byte = [0];
            io::stdin().read_exact(&mut byte).unwrap();
            assert_eq!(byte, [3]);
            mark("connected");
        }
        ["server", "node", "delete", "fixture-node", "--config", "/fixture/server.toml"] => mark("revoked"),
        ["--json", "worker", "start"] => {
            assert_eq!(args[1], "-i");
            mark("refused");
            let reason = env::var("ENROLLMENT_REFUSAL").unwrap();
            eprintln!(r#"{{"diagnostic":{{"reason":"{reason}"}}}}"#);
            process::exit(12);
        }
        _ => panic!("unexpected image command: {command:?}"),
    }
}

fn prompt(label: &str, expected: &str) {
    println!("{label}");
    let mut value = String::new();
    io::stdin().read_line(&mut value).unwrap();
    assert_eq!(value.trim(), expected);
}
