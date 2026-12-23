use std::env;
use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    let home = PathBuf::from(env::var_os("HOME").unwrap());
    let args: Vec<_> = env::args().skip(1).collect();
    let mut calls = OpenOptions::new()
        .create(true)
        .append(true)
        .open(home.join("codex-children"))
        .unwrap();
    if args == ["queue", "--help"] {
        writeln!(calls, "help").unwrap();
        println!("--thread --message");
        return;
    }
    assert_eq!(args, ["app-server", "--stdio"]);
    writeln!(calls, "app-server").unwrap();

    let mut input = io::stdin().lock().lines();
    read_method(&mut input, "initialize");
    println!(r#"{{"id":1,"result":{{}}}}"#);
    read_method(&mut input, "initialized");
    read_method(&mut input, "thread/turns/list");
    println!(r#"{{"id":3,"result":{{"data":[{{"id":"busy-turn","status":"inProgress"}}]}}}}"#);
    let steer = read_method(&mut input, "turn/steer");
    assert!(steer.contains(r#""expectedTurnId":"busy-turn""#));
    assert!(steer.contains(r#""threadId":"6e688cde-8d18-440c-9a85-b77809b99a24""#));
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_micros();
    let received = format!("{micros}\n{steer}");
    let socket = UnixDatagram::unbound().unwrap();
    socket
        .send_to(received.as_bytes(), home.join("input.sock"))
        .unwrap();
    println!(r#"{{"id":4,"result":{{"turnId":"busy-turn"}}}}"#);
}

fn read_method(lines: &mut impl Iterator<Item = io::Result<String>>, method: &str) -> String {
    let line = lines.next().unwrap().unwrap();
    assert!(line.contains(&format!(r#""method":"{method}""#)), "{line}");
    line
}
