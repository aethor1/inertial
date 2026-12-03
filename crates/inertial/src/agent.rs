use inertial_cli::protocol::{Request, Response};
use std::{
    fs, io, ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_NO_DATA, ERROR_PIPE_CONNECTED,
        ERROR_PIPE_LISTENING, HANDLE, INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
        Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG},
        SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX},
    System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_NOWAIT, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    },
};

pub struct AgentServer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

struct Pipe(HANDLE);

impl Drop for Pipe {
    fn drop(&mut self) {
        unsafe {
            DisconnectNamedPipe(self.0);
            CloseHandle(self.0);
        }
    }
}

pub fn start(
    enabled: Arc<AtomicBool>,
    handler: impl Fn(Request, &AtomicBool) -> Response + Send + Sync + 'static,
) -> Result<AgentServer, String> {
    start_config(enabled, handler, inertial_cli::Config::from_env()?)
}

fn start_config(
    enabled: Arc<AtomicBool>,
    handler: impl Fn(Request, &AtomicBool) -> Response + Send + Sync + 'static,
    config: inertial_cli::Config,
) -> Result<AgentServer, String> {
    let sid = inertial_cli::current_user_sid().map_err(|e| e.to_string())?;
    let path = config.pipe;
    let token_file = config.token_file;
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
    if let Some(parent) = token_file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(token_file, &token).map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = stop.clone();
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
    let thread = thread::spawn(move || {
        let security = format!("D:P(A;;GA;;;{sid})")
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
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
            let _ = ready_tx.send(Err(io::Error::last_os_error().to_string()));
            return;
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let path = path.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let create_pipe = || {
            let handle = unsafe {
                CreateNamedPipeW(
                    path.as_ptr(),
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    1,
                    65536,
                    65536,
                    0,
                    &attributes,
                )
            };
            if handle == INVALID_HANDLE_VALUE {
                Err(io::Error::last_os_error().to_string())
            } else {
                Ok(Pipe(handle))
            }
        };
        let mut initial = if enabled.load(Ordering::Acquire) {
            match create_pipe() {
                Ok(pipe) => Some(pipe),
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    unsafe {
                        LocalFree(descriptor);
                    }
                    return;
                }
            }
        } else {
            None
        };
        let _ = ready_tx.send(Ok(()));
        while !stopping.load(Ordering::Acquire) {
            if !enabled.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            let pipe = match initial.take().map(Ok).unwrap_or_else(create_pipe) {
                Ok(pipe) => pipe,
                Err(error) => {
                    eprintln!("Agent pipe: {error}");
                    thread::sleep(Duration::from_millis(250));
                    continue;
                }
            };
            while enabled.load(Ordering::Acquire) && !stopping.load(Ordering::Acquire) {
                let connected = unsafe { ConnectNamedPipe(pipe.0, ptr::null_mut()) } != 0;
                let status = unsafe { GetLastError() };
                if connected || status == ERROR_PIPE_CONNECTED {
                    serve(pipe.0, &token, &enabled, &stopping, &handler);
                    break;
                }
                if status != ERROR_PIPE_LISTENING {
                    break;
                }
                thread::sleep(Duration::from_millis(10));
            }
        }
        unsafe {
            LocalFree(descriptor);
        }
    });
    ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(AgentServer {
        stop,
        thread: Some(thread),
    })
}

fn authorized(received: &str, expected: &str) -> bool {
    received.len() == expected.len()
        && received
            .bytes()
            .zip(expected.bytes())
            .fold(0u8, |difference, (a, b)| difference | (a ^ b))
            == 0
}

fn serve(
    pipe: HANDLE,
    token: &str,
    enabled: &AtomicBool,
    stop: &AtomicBool,
    handler: &impl Fn(Request, &AtomicBool) -> Response,
) {
    let mut input = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut deadline = Instant::now() + Duration::from_secs(30);
    while enabled.load(Ordering::Acquire)
        && !stop.load(Ordering::Acquire)
        && Instant::now() < deadline
    {
        let mut read = 0;
        let success = unsafe {
            ReadFile(
                pipe,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                &mut read,
                ptr::null_mut(),
            )
        } != 0;
        if !success {
            if unsafe { GetLastError() } != ERROR_NO_DATA {
                break;
            }
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        if read == 0 {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        input.extend_from_slice(&buffer[..read as usize]);
        if input.len() > 1_048_576 {
            let _ = write_response(pipe, Response::failure("request too large"), enabled, stop);
            break;
        }
        while let Some(end) = input.iter().position(|byte| *byte == b'\n') {
            let line = input.drain(..=end).collect::<Vec<_>>();
            let value = serde_json::from_slice::<serde_json::Value>(&line);
            let response = match value {
                Ok(value)
                    if !authorized(
                        value.get("token").and_then(|v| v.as_str()).unwrap_or(""),
                        token,
                    ) =>
                {
                    Response::failure("unauthorized")
                }
                Ok(value) => match serde_json::from_value::<Request>(value) {
                    Ok(request) => handler(request, stop),
                    Err(error) => Response::failure(format!("invalid request: {error}")),
                },
                Err(error) => Response::failure(format!("invalid JSON: {error}")),
            };
            if !write_response(pipe, response, enabled, stop) {
                return;
            }
            deadline = Instant::now() + Duration::from_secs(30);
        }
    }
}

fn write_response(
    pipe: HANDLE,
    response: Response,
    enabled: &AtomicBool,
    stop: &AtomicBool,
) -> bool {
    let Ok(mut bytes) = serde_json::to_vec(&response) else {
        return false;
    };
    bytes.push(b'\n');
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut offset = 0;
    while offset < bytes.len()
        && enabled.load(Ordering::Acquire)
        && !stop.load(Ordering::Acquire)
        && Instant::now() < deadline
    {
        let mut written = 0;
        let end = (offset + 8192).min(bytes.len());
        let success = unsafe {
            WriteFile(
                pipe,
                bytes[offset..end].as_ptr(),
                (end - offset) as u32,
                &mut written,
                ptr::null_mut(),
            )
        } != 0;
        if !success {
            return false;
        }
        offset += written as usize;
        if written == 0 {
            thread::sleep(Duration::from_millis(5));
        }
    }
    offset == bytes.len()
}

impl Drop for AgentServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    fn config() -> inertial_cli::Config {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let name = format!("inertial-server-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        inertial_cli::Config { pipe: format!(r"\\.\pipe\{name}"), token_file: std::env::temp_dir().join(name).join("agent.token") }
    }

    fn cleanup(config: &inertial_cli::Config) {
        fs::remove_file(&config.token_file).unwrap();
        fs::remove_dir(config.token_file.parent().unwrap()).unwrap();
    }

    fn exchange(config: &inertial_cli::Config, request: serde_json::Value) -> Response {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut file = loop {
            match fs::OpenOptions::new().read(true).write(true).open(&config.pipe) {
                Ok(file) => break file,
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Err(error) => panic!("connect pipe: {error}"),
            }
        };
        writeln!(file, "{request}").unwrap();
        let mut response = String::new();
        BufReader::new(file).read_line(&mut response).unwrap();
        serde_json::from_str(&response).unwrap()
    }

    #[test]
    fn tokens_require_exact_match() {
        assert!(authorized("abcd", "abcd"));
        assert!(!authorized("abce", "abcd"));
        assert!(!authorized("abc", "abcd"));
        assert!(!authorized("", "abcd"));
    }

    #[test]
    fn real_server_authenticates_each_request_and_stops_when_disabled() {
        let config = config();
        let enabled = Arc::new(AtomicBool::new(true));
        let server = start_config(enabled.clone(), |request, _| Response::success(serde_json::json!({"cmd":request.cmd})), config.clone()).unwrap();
        let token = fs::read_to_string(&config.token_file).unwrap();
        assert_eq!(token.len(), 64);
        assert!(token.bytes().all(|byte| byte.is_ascii_hexdigit()));
        let response = exchange(&config, serde_json::json!({"cmd":"tabs"}));
        assert!(!response.ok);
        assert_eq!(response.error.as_deref(), Some("unauthorized"));
        let response = exchange(&config, serde_json::json!({"token":"wrong","cmd":"tabs"}));
        assert_eq!(response.error.as_deref(), Some("unauthorized"));
        let response = exchange(&config, serde_json::json!({"token":token,"cmd":"tabs"}));
        assert!(response.ok);
        assert_eq!(response.result.unwrap()["cmd"], "tabs");
        enabled.store(false, Ordering::Release);
        drop(server);
        assert!(fs::OpenOptions::new().read(true).write(true).open(&config.pipe).is_err());
        cleanup(&config);
    }

    #[test]
    fn dropping_server_cancels_inflight_dispatch() {
        let config = config();
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let server = start_config(Arc::new(AtomicBool::new(true)), move |_, stop| {
            entered_tx.send(()).unwrap();
            while !stop.load(Ordering::Acquire) { thread::sleep(Duration::from_millis(5)); }
            Response::failure("stopped")
        }, config.clone()).unwrap();
        let token = fs::read_to_string(&config.token_file).unwrap();
        let mut file = fs::OpenOptions::new().read(true).write(true).open(&config.pipe).unwrap();
        writeln!(file, "{}", serde_json::json!({"token":token,"cmd":"tabs"})).unwrap();
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let start = Instant::now();
        drop(server);
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(file);
        cleanup(&config);
    }
}
