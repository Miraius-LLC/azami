use std::{net::SocketAddrV4, num::NonZeroU64};

use azami_plugin::unix_process::process_info;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct Process {
    pub(super) pid: u32,
    pub(super) generation: NonZeroU64,
}

impl Process {
    pub(super) fn read(pid: u32, uid: u32) -> Option<Self> {
        let info = process_info(pid)?;
        (info.uid == uid && !info.exited).then_some(Self {
            pid,
            generation: info.generation,
        })
    }
}

type Connection = (SocketAddrV4, SocketAddrV4);

/// A socket name is evidence only when the receiver and daemon both own
/// the matching endpoints in their expected process generations.
pub(super) fn live_peer(receiver: Process, daemon: Process, uid: u32) -> Option<SocketAddrV4> {
    if receiver.pid == daemon.pid {
        return None;
    }
    let current = |process: Process| Process::read(process.pid, uid) == Some(process);
    if !current(receiver) || !current(daemon) {
        return None;
    }
    let (outgoing, incoming) = sample(receiver.pid, daemon.pid)?;
    let mut peers = outgoing.into_iter().filter_map(|(local, remote)| {
        (local.ip().is_loopback()
            && remote.ip().is_loopback()
            && incoming.contains(&(remote, local)))
        .then_some(remote)
    });
    let peer = peers.next()?;
    (peers.all(|candidate| candidate == peer) && current(receiver) && current(daemon))
        .then_some(peer)
}

#[cfg(target_os = "macos")]
fn sample(receiver: u32, daemon: u32) -> Option<(Vec<Connection>, Vec<Connection>)> {
    use std::process::Command;

    let output = Command::new("/usr/sbin/lsof")
        .args([
            "-b",
            "-w",
            "-nP",
            "-a",
            "-p",
            &format!("{receiver},{daemon}"),
            "-i4TCP",
            "-sTCP:ESTABLISHED",
            "-Fpn",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut outgoing = Vec::new();
    let mut incoming = Vec::new();
    let mut owner = None;
    for field in std::str::from_utf8(&output.stdout).ok()?.lines() {
        if let Some(pid) = field.strip_prefix('p') {
            owner = pid.parse::<u32>().ok();
        } else if let Some((local, remote)) = field
            .strip_prefix('n')
            .and_then(|name| name.split_once("->"))
            .and_then(|(local, remote)| Some((local.parse().ok()?, remote.parse().ok()?)))
        {
            match owner {
                Some(pid) if pid == receiver => outgoing.push((local, remote)),
                Some(pid) if pid == daemon => incoming.push((local, remote)),
                _ => {}
            }
        }
    }
    Some((outgoing, incoming))
}

#[cfg(target_os = "linux")]
fn sample(receiver: u32, daemon: u32) -> Option<(Vec<Connection>, Vec<Connection>)> {
    use std::{collections::HashSet, fs, net::Ipv4Addr};

    fn socket_inodes(pid: u32) -> Option<HashSet<u64>> {
        let mut sockets = HashSet::new();
        for fd in fs::read_dir(format!("/proc/{pid}/fd")).ok()? {
            let Ok(path) = fs::read_link(fd.ok()?.path()) else {
                continue;
            };
            if let Some(inode) = path
                .to_str()
                .and_then(|path| path.strip_prefix("socket:["))
                .and_then(|path| path.strip_suffix(']'))
                .and_then(|inode| inode.parse().ok())
            {
                sockets.insert(inode);
            }
        }
        Some(sockets)
    }

    fn address(encoded: &str) -> Option<SocketAddrV4> {
        let (ip, port) = encoded.split_once(':')?;
        let ip = Ipv4Addr::from(u32::from_str_radix(ip, 16).ok()?.to_ne_bytes());
        Some(SocketAddrV4::new(ip, u16::from_str_radix(port, 16).ok()?))
    }

    let receiver_namespace = fs::read_link(format!("/proc/{receiver}/ns/net")).ok()?;
    if receiver_namespace != fs::read_link(format!("/proc/{daemon}/ns/net")).ok()? {
        return None;
    }
    let owned_outgoing = socket_inodes(receiver)?;
    let owned_incoming = socket_inodes(daemon)?;
    let mut outgoing = Vec::new();
    let mut incoming = Vec::new();
    for line in fs::read_to_string(format!("/proc/{receiver}/net/tcp"))
        .ok()?
        .lines()
    {
        let mut fields = line.split_ascii_whitespace().skip(1);
        let (Some(local), Some(remote), Some("01")) = (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let Some(inode) = fields.nth(5).and_then(|inode| inode.parse::<u64>().ok()) else {
            continue;
        };
        let Some(endpoints) = address(local).zip(address(remote)) else {
            continue;
        };
        if owned_outgoing.contains(&inode) {
            outgoing.push(endpoints);
        }
        if owned_incoming.contains(&inode) {
            incoming.push(endpoints);
        }
    }
    Some((outgoing, incoming))
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::{Ipv4Addr, TcpListener, TcpStream},
        process::{Command, Stdio},
    };

    use super::*;

    #[test]
    fn loopback_connection_fixture() {
        let Ok(port) = std::env::var("AZAMI_TEST_SHARED_SERVER_PORT") else {
            return;
        };
        let socket =
            TcpStream::connect((Ipv4Addr::LOCALHOST, port.parse::<u16>().unwrap())).unwrap();
        println!("connected");
        std::io::stdout().flush().unwrap();
        let mut message = String::new();
        std::io::stdin().read_line(&mut message).unwrap();
        drop(socket);
        println!("closed");
        std::io::stdout().flush().unwrap();
        std::io::stdin().read_line(&mut message).unwrap();
    }

    #[test]
    fn requires_the_same_live_connection_on_both_processes() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let endpoint = match listener.local_addr().unwrap() {
            std::net::SocketAddr::V4(endpoint) => endpoint,
            _ => unreachable!(),
        };
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "foreground::shared::tests::loopback_connection_fixture",
                "--nocapture",
            ])
            .env("AZAMI_TEST_SHARED_SERVER_PORT", endpoint.port().to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (accepted, _) = listener.accept().unwrap();
        let wait_for = |output: &mut BufReader<_>, marker: &str| {
            assert!(output.lines().any(|line| line.unwrap() == marker));
        };
        wait_for(&mut output, "connected");
        let receiver = child.id();
        let server = std::process::id();
        let uid = azami_plugin::unix_process::worker_effective_uid().unwrap();
        let receiver = Process::read(receiver, uid).unwrap();
        let server = Process::read(server, uid).unwrap();
        let established = live_peer(receiver, server, uid);
        let wrong_process = live_peer(receiver, receiver, uid);
        writeln!(input, "disconnect").unwrap();
        wait_for(&mut output, "closed");
        let disconnected = live_peer(receiver, server, uid);
        drop(accepted);
        writeln!(input, "exit").unwrap();
        assert!(child.wait().unwrap().success());

        assert_eq!(established, Some(endpoint));
        assert_eq!(wrong_process, None);
        assert_eq!(disconnected, None);
        assert_eq!(live_peer(receiver, server, uid), None);
    }
}
