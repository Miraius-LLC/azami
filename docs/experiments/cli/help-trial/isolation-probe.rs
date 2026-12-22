//! Fixed Linux entrypoint for the offline help-trial image.
#![forbid(unsafe_code)]

use std::{
    env, fs,
    io::{self, BufRead as _, BufReader, Write as _},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::Path,
    time::{Duration, Instant},
};

const INPUTS: [&str; 3] = ["help.txt", "prompt.txt", "scenarios.txt"];
const VERIFIED: &str = "Isolation probe passed: three readable inputs, hidden canary, read-only mount, loopback only, endpoint unreachable";

fn json_string(text: &str) -> String {
    use std::fmt::Write as _;
    let mut result = String::from("\"");
    for unit in text.encode_utf16() {
        match unit {
            34 => result.push_str("\\\""),
            92 => result.push_str("\\\\"),
            8 => result.push_str("\\b"),
            9 => result.push_str("\\t"),
            10 => result.push_str("\\n"),
            12 => result.push_str("\\f"),
            13 => result.push_str("\\r"),
            32..=126 => result.push(char::from_u32(u32::from(unit)).unwrap()),
            _ => write!(result, "\\u{unit:04x}").unwrap(),
        }
    }
    result.push('"');
    result
}

fn sandbox(mode: &str, forbidden: &str, endpoint: &str, port: &str) -> io::Result<()> {
    let root = Path::new("/input");
    let names = |path| -> io::Result<Vec<String>> {
        let mut files = fs::read_dir(path)?
            .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
            .collect::<io::Result<Vec<_>>>()?;
        files.sort();
        Ok(files)
    };
    assert_eq!(names(root)?, INPUTS);
    assert_eq!(names(Path::new("/sys/class/net"))?, ["lo"]);
    if !endpoint.is_empty() {
        let address = format!("{endpoint}:{port}")
            .parse::<SocketAddr>()
            .expect("synthetic IPv4 endpoint");
        let error = TcpStream::connect_timeout(&address, Duration::from_secs(1))
            .expect_err("synthetic endpoint reachable with networking disabled");
        assert!(
            matches!(
                error.kind(),
                io::ErrorKind::NetworkUnreachable | io::ErrorKind::HostUnreachable
            ),
            "{error}"
        );
    }
    assert_eq!(
        fs::read(forbidden)
            .expect_err("unmounted fixture file readable")
            .kind(),
        io::ErrorKind::NotFound
    );
    assert_eq!(
        fs::File::create(root.join("write-probe"))
            .expect_err("input mount writable")
            .kind(),
        io::ErrorKind::ReadOnlyFilesystem
    );
    let mut fields = Vec::new();
    for name in INPUTS {
        let path = root.join(name);
        assert!(fs::symlink_metadata(&path)?.is_file());
        fields.push(format!(
            "{}: {}",
            json_string(name),
            json_string(&fs::read_to_string(path)?)
        ));
    }
    if mode == "verify" {
        println!("{VERIFIED}");
    } else {
        println!("{{{}}}", fields.join(", "));
    }
    Ok(())
}

fn peer(port: &str, token: &str) -> io::Result<()> {
    let listener = TcpListener::bind((
        Ipv4Addr::UNSPECIFIED,
        port.parse::<u16>().expect("fixture port"),
    ))?;
    println!("listening");
    for connection in listener.incoming() {
        writeln!(connection?, "{token}")?;
    }
    Ok(())
}

fn control(endpoint: &str, port: &str, token: &str) -> io::Result<()> {
    let address = format!("{endpoint}:{port}")
        .parse::<SocketAddr>()
        .expect("synthetic IPv4 endpoint");
    let limit = Instant::now() + Duration::from_secs(5);
    loop {
        match TcpStream::connect_timeout(&address, Duration::from_secs(1)) {
            Ok(peer) => {
                peer.set_read_timeout(Some(Duration::from_secs(1)))?;
                let mut line = String::new();
                BufReader::new(peer).read_line(&mut line)?;
                assert_eq!(line, format!("{token}\n"));
                break;
            }
            Err(error)
                if error.kind() == io::ErrorKind::ConnectionRefused && Instant::now() < limit =>
            {
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(error) => return Err(error),
        }
    }
    println!("Bridge control passed: synthetic endpoint reachable");
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [mode, forbidden, endpoint, port] if mode == "verify" || mode == "packet" => {
            sandbox(mode, forbidden, endpoint, port)
        }
        [mode, port, token] if mode == "peer" => peer(port, token),
        [mode, endpoint, port, token] if mode == "control" => control(endpoint, port, token),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid fixture probe arguments",
        )),
    }
}
