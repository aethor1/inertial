use inertial_cli::protocol::{Request, Response};
use std::{
    fs, io,
    os::windows::io::AsRawHandle,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, GENERIC_READ,
        GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
        Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL,
        FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
    },
    System::{
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        IO::CancelSynchronousIo,
    },
};

pub struct Credentials {
    config: inertial_cli::Config,
    token: String,
}

impl Credentials {
    pub fn new() -> Result<Self, String> {
        Self::with_config(inertial_cli::Config::from_env()?)
    }

    pub fn remove(self) {
        if fs::read_to_string(&self.config.token_file).is_ok_and(|t| t.trim() == self.token) {
            let _ = fs::remove_file(&self.config.token_file);
        }
    }

    pub fn pipe_name(&self) -> &str {
        &self.config.pipe
    }

    fn with_config(config: inertial_cli::Config) -> Result<Self, String> {
        let mut bytes = [0u8; 32];
        if unsafe {
            BCryptGenRandom(
                ptr::null_mut(),
                bytes.as_mut_ptr(),
                bytes.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        } < 0
        {
            return Err("Could not generate agent token".into());
        }
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        if let Some(parent) = config.token_file.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        write_private(&config.token_file, token.as_bytes()).map_err(|error| error.to_string())?;
        Ok(Self { config, token })
    }
}

pub struct AgentServer {
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<Sender<Response>>>>,
    thread: Option<JoinHandle<()>>,
    pipe: Pipe,
    path: Vec<u16>,
}

struct Pipe(HANDLE);

unsafe impl Send for Pipe {}

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn owner_only_descriptor(rights: &str) -> io::Result<*mut std::ffi::c_void> {
    let sid = inertial_cli::current_user_sid()?;
    let security: Vec<u16> = format!("D:P(A;;{rights};;;{sid})")
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut descriptor = ptr::null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            security.as_ptr(),
            1,
            &mut descriptor,
            ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(descriptor)
}

fn write_private(path: &std::path::Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OPEN_REPARSE_POINT,
    };
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 || !meta.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "token path is not a regular file",
                ));
            }
            fs::remove_file(path)?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let descriptor = owner_only_descriptor("FA")?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_WRITE,
            0,
            &attributes,
            CREATE_NEW,
            FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OPEN_REPARSE_POINT,
            ptr::null_mut(),
        )
    };
    let error = io::Error::last_os_error();
    unsafe {
        LocalFree(descriptor);
    }
    if handle == INVALID_HANDLE_VALUE {
        return Err(error);
    }
    let mut file = unsafe { fs::File::from_raw_handle(handle) };
    file.write_all(data)
}

pub fn start(
    credentials: &Credentials,
    dispatch: impl Fn(Request, Sender<Response>) + Send + Sync + 'static,
) -> Result<AgentServer, String> {
    let descriptor = owner_only_descriptor("GA").map_err(|error| error.to_string())?;
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let path: Vec<u16> = credentials
        .config
        .pipe
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let handle = unsafe {
        CreateNamedPipeW(
            path.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            65536,
            65536,
            0,
            &attributes,
        )
    };
    let error = io::Error::last_os_error();
    unsafe {
        LocalFree(descriptor);
    }
    if handle == INVALID_HANDLE_VALUE {
        return Err(error.to_string());
    }
    let pipe = Pipe(handle);
    let stop = Arc::new(AtomicBool::new(false));
    let active = Arc::new(Mutex::new(None));
    let stopping = stop.clone();
    let current = active.clone();
    let token = credentials.token.clone();
    let raw_pipe = handle as usize;
    let thread = thread::Builder::new()
        .name("inertial-agent".into())
        .spawn(move || {
            let pipe = raw_pipe as HANDLE;
            while !stopping.load(Ordering::Acquire) {
                let connected = unsafe { ConnectNamedPipe(pipe, ptr::null_mut()) } != 0;
                let status = unsafe { GetLastError() };
                if !connected && status != ERROR_PIPE_CONNECTED {
                    unsafe {
                        DisconnectNamedPipe(pipe);
                    }
                    if status == ERROR_NO_DATA && !stopping.load(Ordering::Acquire) {
                        continue;
                    }
                    break;
                }
                if !stopping.load(Ordering::Acquire) {
                    serve(pipe, &token, &stopping, &current, &dispatch);
                }
                unsafe {
                    DisconnectNamedPipe(pipe);
                }
            }
        })
        .map_err(|error| error.to_string())?;
    Ok(AgentServer {
        stop,
        active,
        thread: Some(thread),
        pipe,
        path,
    })
}

pub fn read_guard(timeout: Duration) -> Sender<()> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetCurrentThreadId, OpenThread, THREAD_TERMINATE};
    let (tx, rx) = mpsc::channel::<()>();
    let handle = unsafe { OpenThread(THREAD_TERMINATE, 0, GetCurrentThreadId()) } as usize;
    if handle != 0 {
        let _ = thread::Builder::new()
            .name("inertial-pipe-guard".into())
            .spawn(move || {
                if let Err(mpsc::RecvTimeoutError::Timeout) = rx.recv_timeout(timeout) {
                    unsafe {
                        CancelSynchronousIo(handle as HANDLE);
                    }
                }
                unsafe {
                    CloseHandle(handle as HANDLE);
                }
            });
    }
    tx
}

fn authorized(received: &str, expected: &str) -> bool {
    let mut difference = received.len() ^ expected.len();
    for (index, byte) in expected.bytes().enumerate() {
        difference |= (received.as_bytes().get(index).copied().unwrap_or(0) ^ byte) as usize;
    }
    difference == 0
}

fn serve(
    pipe: HANDLE,
    token: &str,
    stop: &AtomicBool,
    active: &Mutex<Option<Sender<Response>>>,
    dispatch: &impl Fn(Request, Sender<Response>),
) {
    let mut input = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut guard = Some(read_guard(Duration::from_secs(5)));
    while !stop.load(Ordering::Acquire) {
        let mut read = 0;
        if unsafe {
            ReadFile(
                pipe,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut read,
                ptr::null_mut(),
            )
        } == 0
            || read == 0
        {
            return;
        }
        input.extend_from_slice(&buffer[..read as usize]);
        while let Some(end) = input.iter().position(|byte| *byte == b'\n') {
            if end > 1_048_576 {
                if write_response(pipe, Response::failure("request too large"), stop) {
                    unsafe {
                        FlushFileBuffers(pipe);
                    }
                }
                return;
            }
            let line = input.drain(..=end).collect::<Vec<_>>();
            if let Some(guard) = guard.take() {
                let _ = guard.send(());
            }
            let response = match serde_json::from_slice::<serde_json::Value>(&line) {
                Ok(value)
                    if !authorized(
                        value.get("token").and_then(|v| v.as_str()).unwrap_or(""),
                        token,
                    ) =>
                {
                    return;
                }
                Ok(value) => match serde_json::from_value::<Request>(value) {
                    Ok(request) => {
                        let timeout = if request.cmd == "waitFor" {
                            request
                                .args
                                .get("timeoutMs")
                                .and_then(|value| value.as_u64())
                                .unwrap_or(10000)
                                .saturating_add(5000)
                        } else {
                            15000
                        };
                        let (tx, rx) = mpsc::channel();
                        {
                            let mut current =
                                active.lock().unwrap_or_else(|error| error.into_inner());
                            if stop.load(Ordering::Acquire) {
                                return;
                            }
                            *current = Some(tx.clone());
                        }
                        dispatch(request, tx);
                        let response = rx
                            .recv_timeout(Duration::from_millis(timeout))
                            .unwrap_or_else(|_| Response::failure("agent request timed out"));
                        active
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .take();
                        response
                    }
                    Err(error) => Response::failure(format!("invalid request: {error}")),
                },
                Err(error) => {
                    write_response(
                        pipe,
                        Response::failure(format!("invalid JSON: {error}")),
                        stop,
                    );
                    return;
                }
            };
            if !write_response(pipe, response, stop) {
                return;
            }
        }
        if input.len() > 1_048_576 {
            if write_response(pipe, Response::failure("request too large"), stop) {
                unsafe {
                    FlushFileBuffers(pipe);
                }
            }
            return;
        }
    }
}

fn write_response(pipe: HANDLE, response: Response, stop: &AtomicBool) -> bool {
    let Ok(mut bytes) = serde_json::to_vec(&response) else {
        return false;
    };
    bytes.push(b'\n');
    let mut offset = 0;
    while offset < bytes.len() && !stop.load(Ordering::Acquire) {
        let mut written = 0;
        let end = (offset + 65536).min(bytes.len());
        if unsafe {
            WriteFile(
                pipe,
                bytes[offset..end].as_ptr(),
                (end - offset) as u32,
                &mut written,
                ptr::null_mut(),
            )
        } == 0
            || written == 0
        {
            return false;
        }
        offset += written as usize;
    }
    offset == bytes.len()
}

impl Drop for AgentServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(reply) = self
            .active
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take()
        {
            let _ = reply.send(Response::failure("agent control is off"));
        }
        if let Some(thread) = self.thread.take() {
            while !thread.is_finished() {
                unsafe {
                    CancelSynchronousIo(thread.as_raw_handle().cast());
                    DisconnectNamedPipe(self.pipe.0);
                    let wake = CreateFileW(
                        self.path.as_ptr(),
                        GENERIC_READ | GENERIC_WRITE,
                        0,
                        ptr::null(),
                        OPEN_EXISTING,
                        FILE_ATTRIBUTE_NORMAL,
                        ptr::null_mut(),
                    );
                    if wake != INVALID_HANDLE_VALUE {
                        CloseHandle(wake);
                    }
                }
                thread::sleep(Duration::from_millis(1));
            }
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    #[test]
    fn silent_clients_are_dropped_so_others_can_connect() {
        let credentials = credentials();
        let server = start(&credentials, |_, reply| {
            let _ = reply.send(Response::success(serde_json::json!("ok")));
        })
        .unwrap();
        let _silent = connect(&credentials);
        let started = std::time::Instant::now();
        let mut client = loop {
            match fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&credentials.config.pipe)
            {
                Ok(file) => break file,
                Err(_) if started.elapsed() < Duration::from_secs(9) => {
                    thread::sleep(Duration::from_millis(20));
                }
                Err(error) => panic!("{error}"),
            }
        };
        writeln!(
            client,
            "{}",
            serde_json::json!({"token":credentials.token,"cmd":"state"})
        )
        .unwrap();
        let mut line = String::new();
        BufReader::new(client).read_line(&mut line).unwrap();
        assert!(line.contains("ok"), "{line}");
        assert!(started.elapsed() < Duration::from_secs(9));
        drop(server);
        cleanup(&credentials);
    }

    #[test]
    fn token_file_is_owner_only_and_refuses_links() {
        let credentials = credentials();
        let path = credentials.config.token_file.clone();
        let out = std::process::Command::new("icacls")
            .arg(&path)
            .output()
            .unwrap();
        let acl = String::from_utf8_lossy(&out.stdout).to_lowercase();
        assert!(
            !acl.contains("users:")
                && !acl.contains("everyone:")
                && !acl.contains("authenticated users:"),
            "{acl}"
        );
        let link = path.with_file_name("link.token");
        if std::os::windows::fs::symlink_file(&path, &link).is_ok() {
            assert!(write_private(&link, b"x").is_err());
            fs::remove_file(&link).unwrap();
        }
        cleanup(&credentials);
    }

    #[test]
    fn tokens_rotate_and_are_removed() {
        let first = credentials();
        let path = first.config.token_file.clone();
        let second = Credentials::with_config(inertial_cli::Config {
            pipe: first.config.pipe.clone(),
            token_file: path.clone(),
        })
        .unwrap();
        assert_ne!(first.token, second.token);
        assert_eq!(fs::read_to_string(&path).unwrap(), second.token);
        first.remove();
        assert!(path.exists());
        second.remove();
        assert!(!path.exists());
        fs::remove_dir(path.parent().unwrap()).unwrap();
    }

    fn credentials() -> Credentials {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let name = format!(
            "inertial-server-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        Credentials::with_config(inertial_cli::Config {
            pipe: format!(r"\\.\pipe\{name}"),
            token_file: std::env::temp_dir().join(name).join("agent.token"),
        })
        .unwrap()
    }

    fn cleanup(credentials: &Credentials) {
        fs::remove_file(&credentials.config.token_file).unwrap();
        fs::remove_dir(credentials.config.token_file.parent().unwrap()).unwrap();
    }

    fn connect(credentials: &Credentials) -> fs::File {
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            match fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&credentials.config.pipe)
            {
                Ok(file) => return file,
                Err(error)
                    if error.raw_os_error() == Some(231)
                        && std::time::Instant::now() < deadline =>
                {
                    thread::sleep(Duration::from_millis(1));
                }
                Err(error) => panic!("{error}"),
            }
        }
    }

    fn request(file: &mut fs::File, value: serde_json::Value) -> Response {
        writeln!(file, "{value}").unwrap();
        let mut response = String::new();
        BufReader::new(file).read_line(&mut response).unwrap();
        serde_json::from_str(&response).unwrap()
    }

    fn stop_promptly(server: AgentServer) {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            drop(server);
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(2))
            .expect("agent thread did not stop");
    }

    #[test]
    fn tokens_require_exact_match() {
        assert!(authorized("abcd", "abcd"));
        assert!(!authorized("abce", "abcd"));
        assert!(!authorized("abc", "abcd"));
        assert!(!authorized("", "abcd"));
        assert!(!authorized("abcdx", "abcd"));
        assert!(!authorized("abcd\0", "abcd"));
        assert!(!authorized("ab\0d", "abcd"));
        assert!(!authorized("\u{e9}", "ab"));
    }

    #[test]
    fn authenticates_every_line_and_keeps_token_across_restart() {
        let credentials = credentials();
        let token = fs::read_to_string(&credentials.config.token_file).unwrap();
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let dispatched = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = dispatched.clone();
        let server = start(&credentials, move |request, reply| {
            count.fetch_add(1, Ordering::SeqCst);
            reply
                .send(Response::success(serde_json::json!({"cmd":request.cmd})))
                .unwrap();
        })
        .unwrap();
        for (index, value) in [
            serde_json::json!({"cmd":"tabs"}),
            serde_json::json!({"token":"wrong","cmd":"tabs"}),
        ]
        .into_iter()
        .enumerate()
        {
            let mut file = connect(&credentials);
            assert!(request(&mut file, serde_json::json!({"token":token,"cmd":"tabs"})).ok);
            writeln!(file, "{value}").unwrap();
            let mut bytes = Vec::new();
            let result = file.read_to_end(&mut bytes);
            assert!(
                result.is_ok()
                    || result.as_ref().is_err_and(|error| {
                        error.kind() == io::ErrorKind::BrokenPipe
                            || error.raw_os_error()
                                == Some(
                                    windows_sys::Win32::Foundation::ERROR_PIPE_NOT_CONNECTED as i32,
                                )
                    }),
                "disconnect result: {result:?}"
            );
            assert_eq!(dispatched.load(Ordering::SeqCst), index + 1);
            assert!(bytes.is_empty());
        }
        let mut file = connect(&credentials);
        let response = request(&mut file, serde_json::json!({"token":token,"cmd":"tabs"}));
        assert!(response.ok);
        assert_eq!(response.result.unwrap()["cmd"], "tabs");
        assert_eq!(dispatched.load(Ordering::SeqCst), 3);
        stop_promptly(server);
        drop(file);
        assert!(fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&credentials.config.pipe)
            .is_err());
        let server = start(&credentials, |_, reply| {
            reply
                .send(Response::success(serde_json::Value::Null))
                .unwrap();
        })
        .unwrap();
        assert_eq!(
            fs::read_to_string(&credentials.config.token_file).unwrap(),
            token
        );
        let mut file = connect(&credentials);
        assert!(request(&mut file, serde_json::json!({"token":token,"cmd":"tabs"})).ok);
        stop_promptly(server);
        drop(file);
        let next = Credentials::with_config(credentials.config.clone()).unwrap();
        assert_ne!(next.token, token);
        cleanup(&credentials);
    }

    #[test]
    fn stops_without_client_and_when_client_has_not_sent_data() {
        let credentials = credentials();
        for _ in 0..16 {
            let server = start(&credentials, |_, _| {}).unwrap();
            stop_promptly(server);
        }
        let server = start(&credentials, |_, _| {}).unwrap();
        let file = connect(&credentials);
        stop_promptly(server);
        drop(file);
        cleanup(&credentials);
    }

    #[test]
    fn dropping_server_cancels_a_single_waiting_reply() {
        let credentials = credentials();
        let (entered_tx, entered_rx) = mpsc::channel();
        let server = start(&credentials, move |_, _| {
            entered_tx.send(()).unwrap();
        })
        .unwrap();
        let mut file = connect(&credentials);
        writeln!(
            file,
            "{}",
            serde_json::json!({"token":credentials.token,"cmd":"waitFor","timeoutMs":60000})
        )
        .unwrap();
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        stop_promptly(server);
        drop(file);
        cleanup(&credentials);
    }

    #[test]
    fn dropping_server_cancels_large_blocked_write() {
        let credentials = credentials();
        let server = start(&credentials, |_, reply| {
            reply
                .send(Response::success(
                    serde_json::json!({"data":"x".repeat(4 * 1024 * 1024)}),
                ))
                .unwrap();
        })
        .unwrap();
        let mut file = connect(&credentials);
        writeln!(
            file,
            "{}",
            serde_json::json!({"token":credentials.token,"cmd":"shot"})
        )
        .unwrap();
        let mut byte = [0];
        file.read_exact(&mut byte).unwrap();
        stop_promptly(server);
        drop(file);
        cleanup(&credentials);
    }

    #[test]
    fn rejects_oversized_line_without_dispatch() {
        let credentials = credentials();
        let server = start(&credentials, |_, _| {
            panic!("oversized request was dispatched")
        })
        .unwrap();
        let mut file = connect(&credentials);
        file.write_all(&vec![b'x'; 1_048_577]).unwrap();
        let mut response = String::new();
        BufReader::new(&mut file).read_line(&mut response).unwrap();
        let response: Response = serde_json::from_str(&response).unwrap();
        assert_eq!(response.error.as_deref(), Some("request too large"));
        stop_promptly(server);
        drop(file);
        cleanup(&credentials);
    }
}
