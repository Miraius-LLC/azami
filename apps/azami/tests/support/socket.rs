use std::{os::fd::OwnedFd, path::Path};

use rustix::net::{AddressFamily, SocketAddrUnix, SocketType, bind, socket};

pub(super) fn bind_without_listening(path: &Path) -> OwnedFd {
    // A retained descriptor must not let connections succeed during an outage.
    let endpoint = socket(AddressFamily::UNIX, SocketType::STREAM, None).unwrap();
    bind(&endpoint, &SocketAddrUnix::new(path).unwrap()).unwrap();
    endpoint
}
