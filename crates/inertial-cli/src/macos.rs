use crate::{data_dir, profile_key};
use std::{
    fs, io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
};

pub fn default_pipe_path() -> io::Result<String> {
    let data = data_dir();
    let path = data.join("agent.sock");
    let path = if path.as_os_str().len() < 100 {
        path
    } else {
        std::env::temp_dir().join(format!("inertial-{}.sock", profile_key(&data)?))
    };
    Ok(path.to_string_lossy().into_owned())
}

pub(crate) fn open_pipe(pipe: &str) -> io::Result<fs::File> {
    let stream = UnixStream::connect(pipe)?;
    if !peer_is_current_user(&stream) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "agent socket is not owned by the current user",
        ));
    }
    Ok(fs::File::from(OwnedFd::from(stream)))
}

fn peer_is_current_user(stream: &UnixStream) -> bool {
    unsafe extern "C" {
        fn getpeereid(fd: i32, uid: *mut u32, gid: *mut u32) -> i32;
        fn getuid() -> u32;
    }
    let (mut uid, mut gid) = (u32::MAX, u32::MAX);
    unsafe { getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) == 0 && uid == getuid() }
}
