use clap::{Parser, Subcommand};
use serde_json::{json, Map, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};

pub mod protocol {
    use serde::{Deserialize, Serialize};
    use serde_json::{Map, Value};

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct Request {
        #[serde(default)]
        pub token: String,
        pub cmd: String,
        #[serde(flatten)]
        pub args: Map<String, Value>,
    }

    #[derive(Debug, Clone, Serialize, Deserialize)]
    pub struct Response {
        pub ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub result: Option<Value>,
        #[serde(skip_serializing_if = "Option::is_none")]
        pub error: Option<String>,
    }

    impl Response {
        pub fn success(result: Value) -> Self {
            Self {
                ok: true,
                result: Some(result),
                error: None,
            }
        }

        pub fn failure(error: impl Into<String>) -> Self {
            Self {
                ok: false,
                result: None,
                error: Some(error.into()),
            }
        }
    }
}

pub const NOT_RUNNING: &str = "Inertial is not running or agent control is off";

#[derive(Debug, Parser)]
#[command(name = "inertial", version)]
pub struct Cli {
    #[arg(long, global = true)]
    pub tab: Option<String>,
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    See {
        #[arg(long, default_value_t = 6000)]
        max_chars: usize,
        #[arg(long)]
        interactive: bool,
    },
    Tabs,
    Open {
        url: String,
        #[arg(long)]
        new_window: bool,
    },
    Click {
        index: u64,
    },
    Type {
        index: u64,
        text: String,
    },
    Key {
        key: String,
    },
    Scroll {
        #[arg(allow_hyphen_values = true)]
        dy: i64,
    },
    Goto {
        url: String,
    },
    Eval {
        js: String,
    },
    WaitFor {
        selector: String,
        #[arg(long, default_value_t = 10000)]
        timeout_ms: u64,
    },
    Shot {
        #[arg(short = 'o', long)]
        output: Option<PathBuf>,
    },
    Cdp {
        method: String,
        params: String,
    },
    Close {
        #[arg(long, conflicts_with = "tab")]
        all_agent: bool,
    },
}

#[derive(Debug, Clone)]
pub struct Config {
    pub pipe: String,
    pub token_file: PathBuf,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            pipe: std::env::var("INERTIAL_AGENT_PIPE")
                .map(Ok)
                .unwrap_or_else(|_| default_pipe_path())
                .map_err(|error| error.to_string())?,
            token_file: std::env::var_os("INERTIAL_AGENT_TOKEN_FILE")
                .map(PathBuf::from)
                .map(Ok)
                .unwrap_or_else(default_token_file)
                .map_err(|error| error.to_string())?,
        })
    }
}

pub fn default_token_file() -> io::Result<PathBuf> {
    Ok(data_dir().join("agent.token"))
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("INERTIAL_DATA_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(home) = std::env::var_os("INERTIAL_HOME").filter(|home| !home.is_empty()) {
        return PathBuf::from(home);
    }
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Inertial")
}

pub fn profile_key(data: &Path) -> io::Result<String> {
    fs::create_dir_all(data)?;
    let canonical = fs::canonicalize(data)?;
    let normalized = canonical
        .to_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid profile path"))?
        .trim_end_matches(['\\', '/'])
        .to_lowercase();
    let hash = normalized
        .bytes()
        .fold(0xcbf29ce484222325u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
        });
    Ok(format!("{hash:016x}"))
}

pub fn default_pipe_path() -> io::Result<String> {
    Ok(format!(
        r"\\.\pipe\inertial-agent-{}-{}",
        current_user_sid()?,
        profile_key(&data_dir())?
    ))
}

#[cfg(windows)]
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

#[cfg(not(windows))]
pub fn current_user_sid() -> io::Result<String> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Inertial requires Windows",
    ))
}

impl Cli {
    pub fn request(&self, token: String) -> Result<protocol::Request, String> {
        let (cmd, mut args) = match &self.command {
            Command::See {
                max_chars,
                interactive,
            } => (
                "see",
                json!({"maxChars":max_chars,"interactive":interactive}),
            ),
            Command::Tabs => ("tabs", json!({})),
            Command::Open { url, new_window } => {
                ("open", json!({"url":url,"newWindow":new_window}))
            }
            Command::Click { index } => ("click", json!({"index":index})),
            Command::Type { index, text } => ("type", json!({"index":index,"text":text})),
            Command::Key { key } => ("key", json!({"key":key})),
            Command::Scroll { dy } => ("scroll", json!({"dy":dy})),
            Command::Goto { url } => ("goto", json!({"url":url})),
            Command::Eval { js } => ("eval", json!({"js":js})),
            Command::WaitFor {
                selector,
                timeout_ms,
            } => (
                "waitFor",
                json!({"selector":selector,"timeoutMs":timeout_ms}),
            ),
            Command::Shot { .. } => ("shot", json!({})),
            Command::Cdp { method, params } => {
                let params: Value = serde_json::from_str(params)
                    .map_err(|error| format!("Invalid CDP JSON: {error}"))?;
                if !params.is_object() {
                    return Err("CDP params must be a JSON object".into());
                }
                ("cdp", json!({"method":method,"params":params}))
            }
            Command::Close { all_agent } => ("close", json!({"allAgent":all_agent})),
        };
        let mut args: Map<String, Value> = args.as_object_mut().unwrap().clone();
        if let Some(tab) = &self.tab {
            args.insert("tab".into(), json!(tab));
        }
        Ok(protocol::Request {
            token,
            cmd: cmd.into(),
            args,
        })
    }
}

pub fn execute(cli: &Cli, config: &Config) -> Result<String, String> {
    let token = fs::read_to_string(&config.token_file).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            NOT_RUNNING.to_owned()
        } else {
            format!("Cannot read agent token: {error}")
        }
    })?;
    let request = cli.request(token.trim().to_owned())?;
    let response = exchange(&config.pipe, &request)?;
    if !response.ok {
        let error = response
            .error
            .unwrap_or_else(|| "Agent request failed".into());
        return Err(if error.trim().eq_ignore_ascii_case("unauthorized") {
            "Agent authentication failed: token rejected".into()
        } else {
            error
        });
    }
    let mut result = response.result.unwrap_or(Value::Null);
    if let Command::Shot { output } = &cli.command {
        let data = result
            .get("data")
            .and_then(Value::as_str)
            .or_else(|| result.get("base64").and_then(Value::as_str))
            .or_else(|| result.as_str())
            .ok_or_else(|| "Screenshot response is missing PNG data".to_owned())?;
        let bytes = decode_base64(data)?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            return Err("Screenshot response is not a PNG".into());
        }
        let tab = result
            .get("tab")
            .or_else(|| result.get("tabId"))
            .and_then(Value::as_str)
            .or(cli.tab.as_deref())
            .unwrap_or("active");
        let safe_tab: String = tab
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let path = output
            .clone()
            .unwrap_or_else(|| PathBuf::from(format!("shot-{safe_tab}.png")));
        fs::write(&path, bytes)
            .map_err(|error| format!("Cannot write {}: {error}", path.display()))?;
        return if cli.json {
            Ok(json!({"path":path}).to_string())
        } else {
            Ok(path.display().to_string())
        };
    }
    if cli.json {
        result.sort_all_objects();
        return Ok(result.to_string());
    }
    render(&request.cmd, &result)
}

fn exchange(pipe: &str, request: &protocol::Request) -> Result<protocol::Response, String> {
    let mut file = open_pipe(pipe).map_err(|error| {
        if matches!(
            error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
        ) {
            NOT_RUNNING.to_owned()
        } else {
            format!("{NOT_RUNNING}: {error}")
        }
    })?;
    serde_json::to_writer(&mut file, request)
        .map_err(|error| format!("Cannot send agent request: {error}"))?;
    file.write_all(b"\n")
        .map_err(|error| format!("Cannot send agent request: {error}"))?;
    file.flush().map_err(|error| error.to_string())?;
    let mut line = String::new();
    BufReader::new(file)
        .take(64 * 1024 * 1024)
        .read_line(&mut line)
        .map_err(|error| format!("Cannot read agent response: {error}"))?;
    serde_json::from_str(&line).map_err(|error| format!("Invalid agent response: {error}"))
}

#[cfg(windows)]
pub fn pipe_options() -> OpenOptions {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .security_qos_flags(windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION);
    options
}

#[cfg(windows)]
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

#[cfg(windows)]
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

fn open_pipe(pipe: &str) -> io::Result<fs::File> {
    let file = open_pipe_unchecked(pipe)?;
    #[cfg(windows)]
    verify_pipe_server(&file)?;
    Ok(file)
}

fn open_pipe_unchecked(pipe: &str) -> io::Result<fs::File> {
    match pipe_options().open(pipe) {
        Ok(file) => Ok(file),
        #[cfg(windows)]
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

fn field(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(value)) => value.clone(),
        Some(Value::Null) | None => String::new(),
        Some(value) => value.to_string(),
    }
}

fn render(cmd: &str, result: &Value) -> Result<String, String> {
    match cmd {
        "tabs" => {
            let tabs = result
                .as_array()
                .or_else(|| result.get("tabs").and_then(Value::as_array))
                .ok_or_else(|| "Invalid tabs response".to_owned())?;
            Ok(tabs
                .iter()
                .map(|tab| {
                    ["id", "workspace", "sleep", "title", "url"]
                        .map(|key| field(tab, key).replace(['\r', '\n'], " "))
                        .join("  ")
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        "see" => {
            let mut output = format!(
                "{}\n{}\n\n{}",
                field(result, "url"),
                field(result, "title"),
                field(result, "text")
            );
            if let Some(elements) = result
                .get("elements")
                .or_else(|| result.get("interactive"))
                .and_then(Value::as_array)
            {
                for element in elements {
                    let index = element
                        .get("index")
                        .or_else(|| element.get("n"))
                        .cloned()
                        .unwrap_or(Value::Null);
                    output.push_str(&format!(
                        "\n[{index}] {} {}",
                        field(element, "role"),
                        json!(field(element, "label"))
                    ));
                }
            }
            Ok(output)
        }
        "open" => Ok(result.as_str().map(str::to_owned).unwrap_or_else(|| {
            result
                .get("tab")
                .or_else(|| result.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| result.to_string())
        })),
        _ => Ok(match result {
            Value::Null => String::new(),
            Value::String(text) => text.clone(),
            _ => result.to_string(),
        }),
    }
}

fn decode_base64(value: &str) -> Result<Vec<u8>, String> {
    let value = value
        .strip_prefix("data:image/png;base64,")
        .unwrap_or(value);
    let input: Vec<u8> = value
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !input.len().is_multiple_of(4) {
        return Err("Invalid screenshot base64".into());
    }
    let mut result = Vec::with_capacity(input.len() / 4 * 3);
    for (index, block) in input.as_chunks::<4>().0.iter().enumerate() {
        let mut word = 0u32;
        let padding = block.iter().rev().take_while(|&&byte| byte == b'=').count();
        if padding > 2 || (padding > 0 && index + 1 != input.len() / 4) {
            return Err("Invalid screenshot base64".into());
        }
        for (offset, &byte) in block.iter().enumerate() {
            let digit = match byte {
                b'A'..=b'Z' => byte - b'A',
                b'a'..=b'z' => byte - b'a' + 26,
                b'0'..=b'9' => byte - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' if offset >= 4 - padding => 0,
                _ => return Err("Invalid screenshot base64".into()),
            };
            word = (word << 6) | digit as u32;
        }
        let bytes = word.to_be_bytes();
        result.extend_from_slice(&bytes[1..4 - padding]);
    }
    Ok(result)
}
