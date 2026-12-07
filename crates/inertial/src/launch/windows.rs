use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    os::windows::io::AsRawHandle,
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
        Arc, Mutex,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, LocalFree, ERROR_FILE_NOT_FOUND, ERROR_NO_DATA, ERROR_PIPE_BUSY,
        ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    },
    Security::{
        Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW, SECURITY_ATTRIBUTES,
    },
    Storage::FileSystem::{
        CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL,
        FILE_FLAG_FIRST_PIPE_INSTANCE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
    },
    System::{
        Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW,
            PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
        },
        IO::CancelSynchronousIo,
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

use super::normalize_url;

const MAX_PAYLOAD_BYTES: usize = 65_536;
const MAX_URLS_PER_MESSAGE: usize = 16;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const DISPATCH_TIMEOUT: Duration = Duration::from_secs(2);

pub fn command_line() -> String {
    unsafe {
        let ptr = windows_sys::Win32::System::Environment::GetCommandLineW();
        let mut len = 0;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

pub fn default_pipe_path() -> Result<String, String> {
    let sid = inertial_cli::current_user_sid().map_err(|e| e.to_string())?;
    let key = inertial_cli::profile_key(&crate::platform::data_dir()).map_err(|e| e.to_string())?;
    Ok(format!(r"\\.\pipe\inertial-open-{sid}-{key}"))
}

pub fn forward(urls: &[String]) -> Result<(), String> {
    let pipe = default_pipe_path()?;
    forward_to(&pipe, urls)
}

pub fn forward_to(pipe: &str, urls: &[String]) -> Result<(), String> {
    let mut file = open_pipe(pipe).map_err(|e| e.to_string())?;
    let pid = inertial_cli::verify_pipe_server(&file).map_err(|e| e.to_string())?;
    unsafe {
        AllowSetForegroundWindow(pid);
    }
    let mut payload = serde_json::to_vec(urls).map_err(|e| e.to_string())?;
    payload.push(b'\n');
    file.write_all(&payload).map_err(|e| e.to_string())?;
    file.flush().map_err(|e| e.to_string())?;
    let mut reply = String::new();
    let _ = BufReader::new(file).read_line(&mut reply);
    Ok(())
}

fn open_pipe(pipe: &str) -> io::Result<fs::File> {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    let wide: Vec<u16> = pipe.encode_utf16().chain(Some(0)).collect();
    loop {
        match inertial_cli::pipe_options().open(pipe) {
            Ok(file) => return Ok(file),
            Err(error) if Instant::now() < deadline => match error.raw_os_error() {
                Some(code) if code == ERROR_PIPE_BUSY as i32 => {
                    let remaining = deadline
                        .saturating_duration_since(Instant::now())
                        .as_millis()
                        .min(500) as u32;
                    unsafe {
                        WaitNamedPipeW(wide.as_ptr(), remaining.max(1));
                    }
                }
                Some(code) if code == ERROR_FILE_NOT_FOUND as i32 => {
                    thread::sleep(Duration::from_millis(20));
                }
                _ => return Err(error),
            },
            Err(error) => return Err(error),
        }
    }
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

pub struct LaunchServer {
    stop: Arc<AtomicBool>,
    active: Arc<Mutex<Option<Sender<()>>>>,
    thread: Option<JoinHandle<()>>,
    pipe: Pipe,
    path: Vec<u16>,
}

pub fn start(
    dispatch: impl Fn(Vec<String>, Sender<()>) + Send + Sync + 'static,
) -> Result<LaunchServer, String> {
    let pipe = default_pipe_path()?;
    start_at(&pipe, dispatch)
}

pub fn start_at(
    pipe_name: &str,
    dispatch: impl Fn(Vec<String>, Sender<()>) + Send + Sync + 'static,
) -> Result<LaunchServer, String> {
    let sid = inertial_cli::current_user_sid().map_err(|e| e.to_string())?;
    let security: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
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
        return Err(io::Error::last_os_error().to_string());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let path: Vec<u16> = pipe_name.encode_utf16().chain(Some(0)).collect();
    let handle = unsafe {
        CreateNamedPipeW(
            path.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            MAX_PAYLOAD_BYTES as u32,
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
    let raw_pipe = handle as usize;
    let thread = thread::Builder::new()
        .name("inertial-launch".into())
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
                    serve(pipe, &stopping, &current, &dispatch);
                }
                unsafe {
                    DisconnectNamedPipe(pipe);
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(LaunchServer {
        stop,
        active,
        thread: Some(thread),
        pipe,
        path,
    })
}

fn serve(
    pipe: HANDLE,
    stop: &AtomicBool,
    active: &Mutex<Option<Sender<()>>>,
    dispatch: &impl Fn(Vec<String>, Sender<()>),
) {
    let mut input = Vec::new();
    let mut buffer = [0u8; 4096];
    let guard = crate::agent::read_guard(Duration::from_secs(5));
    let line = loop {
        if stop.load(Ordering::Acquire) {
            return;
        }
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
        if let Some(end) = input.iter().position(|&b| b == b'\n') {
            if end > MAX_PAYLOAD_BYTES {
                return;
            }
            let _ = guard.send(());
            break input.drain(..end).collect::<Vec<_>>();
        }
        if input.len() > MAX_PAYLOAD_BYTES {
            return;
        }
    };
    let Ok(raw_urls) = serde_json::from_slice::<Vec<String>>(&line) else {
        return;
    };
    let urls: Vec<String> = raw_urls
        .into_iter()
        .filter_map(|u| normalize_url(&u))
        .take(MAX_URLS_PER_MESSAGE)
        .collect();
    let (tx, rx) = mpsc::channel();
    {
        let mut slot = active.lock().unwrap_or_else(|e| e.into_inner());
        if stop.load(Ordering::Acquire) {
            return;
        }
        *slot = Some(tx.clone());
    }
    dispatch(urls, tx);
    let _ = rx.recv_timeout(DISPATCH_TIMEOUT);
    active.lock().unwrap_or_else(|e| e.into_inner()).take();
    if !stop.load(Ordering::Acquire) {
        let mut written = 0;
        let reply = b"ok\n";
        unsafe {
            WriteFile(
                pipe,
                reply.as_ptr(),
                reply.len() as u32,
                &mut written,
                ptr::null_mut(),
            );
            FlushFileBuffers(pipe);
        }
    }
}

impl Drop for LaunchServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(done) = self.active.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = done.send(());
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
    use std::sync::atomic::AtomicU64;

    fn test_pipe() -> String {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        format!(
            r"\\.\pipe\inertial-launch-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )
    }

    fn stop_promptly(server: LaunchServer) {
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            drop(server);
            tx.send(()).unwrap();
        });
        rx.recv_timeout(Duration::from_secs(2))
            .expect("launch thread did not stop");
    }

    #[test]
    fn launch_pipe_forwards_urls_filters_disallowed_and_stops_promptly() {
        let pipe = test_pipe();
        let (tx, rx) = mpsc::channel();
        let server = start_at(&pipe, move |urls, done| {
            tx.send(urls).unwrap();
            let _ = done.send(());
        })
        .unwrap();

        forward_to(
            &pipe,
            &[
                "https://one.example".to_owned(),
                "https://two.example".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            vec![
                "https://one.example".to_owned(),
                "https://two.example".to_owned()
            ]
        );

        forward_to(&pipe, &[]).unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            Vec::<String>::new()
        );

        forward_to(
            &pipe,
            &[
                "https://good.example".to_owned(),
                "javascript:alert(1)".to_owned(),
                "inertial://ui/index.html".to_owned(),
                "file:///C:/ok.html".to_owned(),
            ],
        )
        .unwrap();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            vec![
                "https://good.example".to_owned(),
                "file:///C:/ok.html".to_owned()
            ]
        );

        let idle_client = open_pipe(&pipe).unwrap();
        stop_promptly(server);
        drop(idle_client);
    }
}
