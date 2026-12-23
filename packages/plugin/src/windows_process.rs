//! Local Windows process and named-pipe facts shared by native and adapter callers.

use std::{io, path::Path, sync::Mutex};

use interprocess::os::windows::named_pipe::{pipe_mode::Bytes, tokio::PipeStream};
use winsafe::{ConvertSidToStringSid, HFILE, HPROCESS, TokenInfo, co, guard::CloseHandleGuard};

/// A local duplex byte stream before use by the caller's protocol.
pub type LocalPipe = PipeStream<Bytes, Bytes>;

/// Windows authentication and SID facts for the current logon.
pub struct Logon {
    /// The token's authentication ID.
    pub authentication: winsafe::LUID,
    /// The logon group's SID in string form.
    pub sid: String,
}

fn denied() -> io::Error {
    io::ErrorKind::PermissionDenied.into()
}

fn logon(process: &HPROCESS) -> io::Result<Logon> {
    let token = process
        .OpenProcessToken(co::TOKEN::QUERY)
        .map_err(|_| denied())?;
    let TokenInfo::Statistics(statistics) = token
        .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::Statistics)
        .map_err(|_| denied())?
    else {
        return Err(denied());
    };
    let TokenInfo::LogonSid(groups) = token
        .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::LogonSid)
        .map_err(|_| denied())?
    else {
        return Err(denied());
    };
    let [group] = groups.Groups() else {
        return Err(denied());
    };
    Ok(Logon {
        authentication: statistics.AuthenticationId,
        sid: ConvertSidToStringSid(group.Sid().ok_or_else(denied)?).map_err(|_| denied())?,
    })
}

/// Read the current process's logon.
pub fn current_logon() -> io::Result<Logon> {
    logon(&HPROCESS::GetCurrentProcess())
}

/// Read the current process's account SID, which stays the same across logons.
pub fn current_user_sid() -> io::Result<String> {
    let token = HPROCESS::GetCurrentProcess()
        .OpenProcessToken(co::TOKEN::QUERY)
        .map_err(|_| denied())?;
    let TokenInfo::User(user) = token
        .GetTokenInformation(co::TOKEN_INFORMATION_CLASS::User)
        .map_err(|_| denied())?
    else {
        return Err(denied());
    };
    ConvertSidToStringSid(user.User.Sid().ok_or_else(denied)?).map_err(|_| denied())
}

/// Accept a local Windows named-pipe path.
pub fn local_pipe(path: &Path) -> io::Result<&str> {
    let name = path.to_str().ok_or_else(denied)?;
    if !name.starts_with(r"\\.\pipe\") {
        return Err(denied());
    }
    Ok(name)
}

/// Pin the identity of a verified peer with a process handle.
pub struct Process {
    pub pid: u32,
    pub birth: u64,
    handle: Mutex<CloseHandleGuard<HPROCESS>>,
}

impl Process {
    pub fn open(pid: u32) -> io::Result<Self> {
        let handle = HPROCESS::OpenProcess(
            co::PROCESS::QUERY_LIMITED_INFORMATION | co::PROCESS::SYNCHRONIZE,
            false,
            pid,
        )
        .map_err(|_| denied())?;
        let actual = logon(&handle)?;
        let local = current_logon()?;
        if actual.authentication != local.authentication || actual.sid != local.sid {
            return Err(denied());
        }
        let (creation, _, _, _) = handle.GetProcessTimes().map_err(|_| denied())?;
        let process = Self {
            pid,
            birth: creation.into(),
            handle: Mutex::new(handle),
        };
        if !process.running() {
            return Err(denied());
        }
        Ok(process)
    }

    pub fn peer(pipe: &LocalPipe) -> io::Result<Self> {
        let pid = pipe.peer_process_id()?;
        let process = Self::open(pid)?;
        if pipe.peer_process_id()? != pid {
            return Err(denied());
        }
        Ok(process)
    }

    pub fn running(&self) -> bool {
        self.handle
            .lock()
            .expect("process handle")
            .WaitForSingleObject(Some(0))
            == Ok(co::WAIT::TIMEOUT)
    }

    /// Wait on the pinned process handle for a bounded time.
    pub fn wait_for_exit(&self, milliseconds: u32) -> io::Result<bool> {
        self.handle
            .lock()
            .expect("process handle")
            .WaitForSingleObject(Some(milliseconds))
            .map(|result| result == co::WAIT::OBJECT_0)
            .map_err(|_| denied())
    }

    pub fn image(&self) -> io::Result<(u64, u64)> {
        if !self.running() {
            return Err(denied());
        }
        let executable = self
            .handle
            .lock()
            .expect("process handle")
            .QueryFullProcessImageName(co::PROCESS_NAME::WIN32)
            .map_err(|_| denied())?;
        image(Path::new(&executable))
    }
}

/// Identify an opened image by volume and file index.
pub fn image(path: &Path) -> io::Result<(u64, u64)> {
    let (file, _) = HFILE::CreateFile(
        path.to_str().ok_or_else(denied)?,
        co::GENERIC::READ,
        Some(co::FILE_SHARE::READ | co::FILE_SHARE::WRITE | co::FILE_SHARE::DELETE),
        None,
        co::DISPOSITION::OPEN_EXISTING,
        co::FILE_ATTRIBUTE::NORMAL,
        None,
        None,
        None,
    )
    .map_err(|_| denied())?;
    let entry = file.GetFileInformationByHandle().map_err(|_| denied())?;
    Ok((u64::from(entry.dwVolumeSerialNumber), entry.nFileIndex()))
}

/// Connect to a pipe on this machine and verify its server before use.
pub fn connect_peer(path: &Path, expected_image: (u64, u64)) -> io::Result<(LocalPipe, Process)> {
    use std::os::windows::{fs::OpenOptionsExt as _, io::OwnedHandle};

    const OVERLAPPED: u32 = 0x4000_0000;
    const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
    // A listening pipe cannot act as the client even before peer verification.
    let handle = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(OVERLAPPED)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(local_pipe(path)?)?;
    let pipe = LocalPipe::try_from(OwnedHandle::from(handle)).map_err(|error| {
        error
            .cause
            .unwrap_or_else(|| io::ErrorKind::InvalidData.into())
    })?;
    let peer = Process::peer(&pipe)?;
    if peer.image()? != expected_image {
        return Err(denied());
    }
    Ok((pipe, peer))
}
