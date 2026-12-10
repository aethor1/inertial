use crate::{data_dir, profile_key};
use std::fs::{self, OpenOptions};
use std::io;

pub fn default_pipe_path() -> io::Result<String> {
    Ok(format!(
        r"\\.\pipe\inertial-agent-{}-{}",
        current_user_sid()?,
        profile_key(&data_dir())?
    ))
}

pub fn current_user_sid() -> io::Result<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let result = (|| {
            let mut size = 0;
            GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut size);
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut buffer = vec![0usize; (size as usize).div_ceil(std::mem::size_of::<usize>())];
            if GetTokenInformation(
                token,
                TokenUser,
                buffer.as_mut_ptr().cast(),
                size,
                &mut size,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
            let mut sid = std::ptr::null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut sid) == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut length = 0;
            while *sid.add(length) != 0 {
                length += 1;
            }
            let value = String::from_utf16_lossy(std::slice::from_raw_parts(sid, length));
            LocalFree(sid.cast());
            Ok(value)
        })();
        CloseHandle(token);
        result
    }
}

pub fn pipe_options() -> OpenOptions {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .security_qos_flags(windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION);
    options
}

fn process_user_sid(process: windows_sys::Win32::Foundation::HANDLE) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        GetLengthSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::System::Threading::OpenProcessToken;
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u8; len as usize];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len);
        CloseHandle(token);
        if ok == 0 {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let sid = user.User.Sid;
        let sid_len = GetLengthSid(sid) as usize;
        Some(std::slice::from_raw_parts(sid as *const u8, sid_len).to_vec())
    }
}

pub fn verify_pipe_server(file: &fs::File) -> io::Result<u32> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let denied = || {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "pipe server is not owned by the current user",
        )
    };
    unsafe {
        let mut pid = 0u32;
        if GetNamedPipeServerProcessId(file.as_raw_handle(), &mut pid) == 0 || pid == 0 {
            return Err(denied());
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return Err(denied());
        }
        let server = process_user_sid(process);
        CloseHandle(process);
        let me = process_user_sid(GetCurrentProcess());
        match (server, me) {
            (Some(server), Some(me)) if server == me => Ok(pid),
            _ => Err(denied()),
        }
    }
}

pub(crate) fn open_pipe(pipe: &str) -> io::Result<fs::File> {
    let file = open_pipe_unchecked(pipe)?;
    verify_pipe_server(&file)?;
    Ok(file)
}

fn open_pipe_unchecked(pipe: &str) -> io::Result<fs::File> {
    match pipe_options().open(pipe) {
        Ok(file) => Ok(file),
        Err(error) if error.raw_os_error() == Some(231) => {
            let pipe: Vec<u16> = pipe.encode_utf16().chain(Some(0)).collect();
            if unsafe { windows_sys::Win32::System::Pipes::WaitNamedPipeW(pipe.as_ptr(), 5000) }
                == 0
            {
                return Err(io::Error::last_os_error());
            }
            pipe_options().open(String::from_utf16_lossy(&pipe[..pipe.len() - 1]))
        }
        Err(error) => Err(error),
    }
}
