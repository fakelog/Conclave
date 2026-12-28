//! Strict local-only Unix socket capability; no addresses from audio content.
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
    net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType, sockopt},
    process::geteuid,
};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    os::{
        fd::OwnedFd,
        unix::{
            ffi::OsStrExt,
            fs::{FileTypeExt, MetadataExt},
        },
    },
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerPin {
    pub uid: u32,
    pub pid: i32,
    pub socket_dev: u64,
    pub socket_ino: u64,
}
pub struct VerifiedSocket {
    pub fd: OwnedFd,
    pub peer: PeerPin,
}
fn err() -> io::Error {
    io::Error::other("Local PipeWire socket unavailable or changed")
}
fn path_for(runtime: &Path) -> io::Result<PathBuf> {
    if !runtime.is_absolute()
        || runtime.as_os_str().as_bytes().len() > 95
        || runtime.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir | std::path::Component::CurDir
            )
        })
        || fs::canonicalize(runtime)? != runtime
    {
        return Err(err());
    }
    let m = fs::symlink_metadata(runtime)?;
    if m.file_type().is_symlink()
        || !m.is_dir()
        || m.uid() != geteuid().as_raw()
        || m.mode() & 0o777 != 0o700
    {
        return Err(err());
    }
    Ok(runtime.join("pipewire-0"))
}
fn socket_metadata(path: &Path) -> io::Result<fs::Metadata> {
    let m = fs::symlink_metadata(path)?;
    if !m.file_type().is_socket() || m.uid() != geteuid().as_raw() {
        return Err(err());
    }
    Ok(m)
}
/// Connect exactly once, verify credentials on the same descriptor handed to
/// PipeWire. A full backlog, wrong peer, replaced endpoint or timeout fails;
/// no fallback, abstract sockets, DNS, remote names or reconnect.
pub fn connect(runtime: &Path) -> io::Result<VerifiedSocket> {
    let path = path_for(runtime)?;
    let before = socket_metadata(&path)?;
    let addr = SocketAddrUnix::new(&path)?;
    let fd = net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?;
    match net::connect(&fd, &addr) {
        Ok(()) => {}
        Err(Errno::INPROGRESS) => {
            let mut fds = [PollFd::new(&fd, PollFlags::OUT)];
            let timeout = Timespec {
                tv_sec: 1,
                tv_nsec: 0,
            };
            if poll(&mut fds, Some(&timeout))? != 1 || !fds[0].revents().contains(PollFlags::OUT) {
                return Err(err());
            }
            sockopt::socket_error(&fd)??;
        }
        Err(e) => return Err(e.into()),
    }
    let peer = sockopt::socket_peercred(&fd)?;
    if peer.uid != geteuid() {
        return Err(err());
    }
    let endpoint =
        SocketAddrUnix::try_from(net::getpeername(&fd)?.ok_or_else(err)?).map_err(|_| err())?;
    if endpoint.path().as_ref().map(|p| p.to_bytes()) != Some(path.as_os_str().as_bytes()) {
        return Err(err());
    }
    let after = socket_metadata(&path)?;
    if before.dev() != after.dev() || before.ino() != after.ino() {
        return Err(err());
    }
    Ok(VerifiedSocket {
        fd,
        peer: PeerPin {
            uid: peer.uid.as_raw(),
            pid: peer.pid.as_raw_nonzero().get(),
            socket_dev: after.dev(),
            socket_ino: after.ino(),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::{
        fs::{PermissionsExt, symlink},
        net::UnixListener,
    };
    fn runtime() -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o700)).unwrap();
        d
    }
    #[test]
    fn exact_same_uid_unix_peer() {
        let d = runtime();
        let l = UnixListener::bind(d.path().join("pipewire-0")).unwrap();
        let c = connect(d.path()).unwrap();
        let (_accepted, _) = l.accept().unwrap();
        assert_eq!(c.peer.uid, geteuid().as_raw());
        assert_eq!(c.peer.pid, std::process::id() as i32);
    }
    #[test]
    fn rejects_missing_insecure_alias_regular_and_symlink_endpoint() {
        let d = runtime();
        assert!(connect(d.path()).is_err());
        fs::write(d.path().join("pipewire-0"), b"fixture").unwrap();
        assert!(connect(d.path()).is_err());
        fs::remove_file(d.path().join("pipewire-0")).unwrap();
        let other = runtime();
        let _l = UnixListener::bind(other.path().join("pipewire-0")).unwrap();
        symlink(other.path().join("pipewire-0"), d.path().join("pipewire-0")).unwrap();
        assert!(connect(d.path()).is_err());
        fs::remove_file(d.path().join("pipewire-0")).unwrap();
        fs::set_permissions(d.path(), fs::Permissions::from_mode(0o755)).unwrap();
        let _l = UnixListener::bind(d.path().join("pipewire-0")).unwrap();
        assert!(connect(d.path()).is_err());
        let alias = other.path().join("alias");
        symlink(d.path(), &alias).unwrap();
        assert!(connect(&alias).is_err());
    }
}
