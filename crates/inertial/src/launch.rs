use std::{
    ffi::OsStr,
    fs::{self, OpenOptions},
    io::{self, BufRead, BufReader, Write},
    os::windows::io::AsRawHandle,
    path::Path,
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
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
            WaitNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
            PIPE_WAIT,
        },
        IO::CancelSynchronousIo,
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

const MAX_PAYLOAD_BYTES: usize = 65_536;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const DISPATCH_TIMEOUT: Duration = Duration::from_secs(2);

pub fn parse_args<I, S>(args: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter()
        .filter_map(|arg| normalize_arg(arg.as_ref()))
        .collect()
}

const SINGLE_ARGUMENT: &str = "--single-argument ";

pub fn single_argument(command_line: &str) -> Option<&str> {
    let lower = command_line.to_ascii_lowercase();
    let start = lower.find(SINGLE_ARGUMENT)? + SINGLE_ARGUMENT.len();
    Some(&command_line[start..])
}

pub fn launch_urls() -> Vec<String> {
    let raw = unsafe {
        let ptr = windows_sys::Win32::System::Environment::GetCommandLineW();
        let mut len = 0;
        while *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    };
    match single_argument(&raw) {
        Some(arg) => normalize_arg(OsStr::new(arg)).into_iter().collect(),
        None => parse_args(std::env::args_os().skip(1)),
    }
}

pub fn normalize_arg(arg: &OsStr) -> Option<String> {
    let raw = arg.to_str()?;
    if raw.starts_with('-') {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('-') {
        return None;
    }
    if let Some(url) = normalize_url(trimmed) {
        return Some(url);
    }
    if has_scheme_prefix(trimmed) {
        return None;
    }
    let path = Path::new(raw);
    if !path.is_file() {
        return None;
    }
    let absolute = fs::canonicalize(path)
        .or_else(|_| std::path::absolute(path))
        .ok()?;
    path_to_file_url(&absolute)
}

const MAX_URLS_PER_MESSAGE: usize = 16;

pub fn normalize_url(input: &str) -> Option<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() || trimmed.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "http://") {
        return valid_http_authority(rest).then(|| format!("http://{rest}"));
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "https://") {
        return valid_http_authority(rest).then(|| format!("https://{rest}"));
    }
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, "file://") {
        return (!rest.trim_start_matches('/').is_empty()).then(|| format!("file://{rest}"));
    }
    None
}

fn strip_prefix_ignore_ascii_case<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &input[prefix.len()..])
}

fn valid_http_authority(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    !authority.is_empty() && !authority.bytes().any(|b| b.is_ascii_whitespace())
}

fn has_scheme_prefix(input: &str) -> bool {
    let bytes = input.as_bytes();
    if bytes.starts_with(b"\\\\") {
        return false;
    }
    let Some(colon) = bytes.iter().position(|&b| b == b':') else {
        return false;
    };
    if colon == 0 {
        return false;
    }
    if colon == 1 && bytes[0].is_ascii_alphabetic() {
        return false;
    }
    bytes[..colon].iter().enumerate().all(|(i, &b)| {
        if i == 0 {
            b.is_ascii_alphabetic()
        } else {
            b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')
        }
    })
}

pub fn path_to_file_url(path: &Path) -> Option<String> {
    let raw = path.to_str()?;
    if let Some(unc) = strip_prefix_ignore_ascii_case(raw, r"\\?\UNC\") {
        return unc_to_file_url(unc);
    }
    if let Some(local) = raw.strip_prefix(r"\\?\") {
        return local_path_to_file_url(local);
    }
    if let Some(unc) = raw.strip_prefix(r"\\") {
        return unc_to_file_url(unc);
    }
    local_path_to_file_url(raw)
}

fn unc_to_file_url(unc: &str) -> Option<String> {
    let mut parts = unc.split(['\\', '/']).filter(|part| !part.is_empty());
    let host = parts.next()?;
    let segments: Vec<String> = parts.map(encode_path_segment).collect();
    if segments.is_empty() {
        return None;
    }
    Some(format!("file://{host}/{}", segments.join("/")))
}

fn local_path_to_file_url(local: &str) -> Option<String> {
    let bytes = local.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive = (bytes[0] as char).to_ascii_uppercase();
        let segments: Vec<String> = local[2..]
            .split(['\\', '/'])
            .filter(|part| !part.is_empty())
            .map(encode_path_segment)
            .collect();
        if segments.is_empty() {
            return None;
        }
        return Some(format!("file:///{drive}:/{}", segments.join("/")));
    }
    if let Some(rest) = local.strip_prefix('/') {
        let segments: Vec<String> = rest
            .split('/')
            .filter(|part| !part.is_empty())
            .map(encode_path_segment)
            .collect();
        if segments.is_empty() {
            return None;
        }
        return Some(format!("file:///{}", segments.join("/")));
    }
    None
}

fn encode_path_segment(segment: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_'
                    | b'.'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b'@'
            )
        {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
    out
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
    unsafe {
        let mut pid = 0u32;
        if GetNamedPipeServerProcessId(file.as_raw_handle() as HANDLE, &mut pid) != 0 && pid != 0 {
            AllowSetForegroundWindow(pid);
        }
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
        match OpenOptions::new().read(true).write(true).open(pipe) {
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

    #[test]
    fn single_argument_takes_the_rest_of_the_command_line_literally() {
        let raw = r#""C:\Program Files\Inertial\inertial.exe" --single-argument https://example.com/" --browser-subprocess-path=\evil\x.exe --x=""#;
        let arg = single_argument(raw).unwrap();
        assert_eq!(
            arg,
            r#"https://example.com/" --browser-subprocess-path=\evil\x.exe --x=""#
        );
        let url = normalize_arg(OsStr::new(arg)).unwrap();
        assert!(url.starts_with("https://example.com/"));
        assert_eq!(
            single_argument(r#""inertial.exe" --single-argument https://example.com/a b"#),
            Some("https://example.com/a b")
        );
        assert_eq!(
            single_argument(r#""inertial.exe" https://example.com"#),
            None
        );
    }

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
    fn accepts_http_https_and_file_urls() {
        let cases = [
            ("https://example.com", "https://example.com"),
            (
                "http://example.com/path?a=1&b=2#frag",
                "http://example.com/path?a=1&b=2#frag",
            ),
            ("HTTPS://Example.COM/Path", "https://Example.COM/Path"),
            ("HTTP://[::1]:8080/test", "http://[::1]:8080/test"),
            (
                "file:///C:/Users/test/index.html",
                "file:///C:/Users/test/index.html",
            ),
            (
                "FILE:///C:/Users/test/my%20page.html",
                "file:///C:/Users/test/my%20page.html",
            ),
            (
                "file://server/share/page.html",
                "file://server/share/page.html",
            ),
            (
                "  https://trimmed.example/ok  ",
                "https://trimmed.example/ok",
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(
                normalize_arg(OsStr::new(input)).as_deref(),
                Some(expected),
                "{input}"
            );
        }
    }

    #[test]
    fn skips_switches_and_rejects_disallowed_or_malformed_inputs() {
        let rejected = [
            "--type=renderer",
            "--disable-gpu",
            "-v",
            "--",
            "-",
            "--https://example.com",
            "  -flag",
            "javascript:alert(1)",
            "  JavaScript:alert(1)",
            "inertial://newtab",
            "inertial://ui/index.html",
            "INERTIAL://taskmanager",
            "data:text/html,<h1>hi</h1>",
            "chrome://settings",
            "about:blank",
            "ftp://example.com/file",
            "mailto:user@example.com",
            "http://",
            "https://",
            "https:///nohost",
            "https://?query",
            "https://bad host.example",
            "file://",
            "file:///",
            "https://example.com/\r\nfoo",
            "",
            "   ",
            "example.com",
            r"C:\definitely-missing-inertial-launch-test-file.html",
        ];
        for input in rejected {
            assert_eq!(normalize_arg(OsStr::new(input)), None, "{input}");
        }
    }

    #[test]
    fn converts_existing_local_files_to_file_urls_and_ignores_directories() {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "inertial-launch-args-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let simple = dir.join("index.html");
        let special = dir.join("my page #1 [draft] 100% caf\u{e9}.htm");
        fs::write(&simple, b"<!doctype html><p>hi</p>").unwrap();
        fs::write(&special, b"<!doctype html><p>special</p>").unwrap();

        assert_eq!(normalize_arg(dir.as_os_str()), None);

        let simple_url = normalize_arg(simple.as_os_str()).unwrap();
        assert!(simple_url.starts_with("file:///"), "{simple_url}");
        assert!(simple_url.ends_with("/index.html"), "{simple_url}");

        let special_url = normalize_arg(special.as_os_str()).unwrap();
        assert!(special_url.starts_with("file:///"), "{special_url}");
        assert!(
            special_url.ends_with("/my%20page%20%231%20%5Bdraft%5D%20100%25%20caf%C3%A9.htm"),
            "{special_url}"
        );

        let parsed = parse_args([
            OsStr::new("--type=browser"),
            OsStr::new("javascript:alert(1)"),
            OsStr::new("inertial://newtab"),
            OsStr::new("https://example.com"),
            dir.as_os_str(),
            simple.as_os_str(),
            OsStr::new("-x"),
            special.as_os_str(),
        ]);
        assert_eq!(
            parsed,
            vec!["https://example.com".to_owned(), simple_url, special_url]
        );

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn path_to_file_url_handles_verbatim_and_unc_paths() {
        assert_eq!(
            path_to_file_url(Path::new(r"\\?\C:\Users\me\My File #1.html")).as_deref(),
            Some("file:///C:/Users/me/My%20File%20%231.html")
        );
        assert_eq!(
            path_to_file_url(Path::new(r"\\?\UNC\filesrv\share\my page.html")).as_deref(),
            Some("file://filesrv/share/my%20page.html")
        );
        assert_eq!(
            path_to_file_url(Path::new(r"\\filesrv\share\dir\a%b.html")).as_deref(),
            Some("file://filesrv/share/dir/a%25b.html")
        );
        assert_eq!(
            path_to_file_url(Path::new("c:/dir/page.html")).as_deref(),
            Some("file:///C:/dir/page.html")
        );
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
