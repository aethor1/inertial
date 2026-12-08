#![cfg(any(windows, target_os = "macos"))]

use clap::Parser;
use inertial_cli::{execute, protocol, Cli, Config, NOT_RUNNING};
use serde_json::{json, Value};
use std::fs;
#[cfg(windows)]
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX};
#[cfg(windows)]
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};

static NEXT: AtomicU64 = AtomicU64::new(0);

const COMMANDS: &[&[&str]] = &[
    &["see"],
    &["tabs"],
    &["bookmarks"],
    &["history", "rust"],
    &["downloads"],
    &["open", "about:blank"],
    &["click", "1"],
    &["type", "1", "hello"],
    &["key", "Enter"],
    &["scroll", "-400"],
    &["goto", "about:blank"],
    &["eval", "document.title"],
    &["wait-for", "#ready"],
    &["shot"],
    &["cdp", "Page.enable", "{}"],
    &["close"],
    &["close", "--all-agent"],
];

struct Fixture {
    config: Config,
    dir: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let id = format!(
            "{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(format!("inertial-cli-{id}"));
        fs::create_dir_all(&dir).unwrap();
        let token_file = dir.join("agent.token");
        fs::write(&token_file, "test-token\n").unwrap();
        Self {
            config: Config {
                #[cfg(windows)]
                pipe: format!(r"\\.\pipe\inertial-cli-test-{id}"),
                #[cfg(not(windows))]
                pipe: dir.join("agent.sock").to_string_lossy().into_owned(),
                token_file,
            },
            dir,
        }
    }

    #[cfg(not(windows))]
    fn server(&self, response: protocol::Response) -> JoinHandle<Value> {
        let _ = fs::remove_file(&self.config.pipe);
        let listener = std::os::unix::net::UnixListener::bind(&self.config.pipe).unwrap();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let request = serde_json::from_str(&line).unwrap();
            serde_json::to_writer(&mut stream, &response).unwrap();
            stream.write_all(b"\n").unwrap();
            request
        })
    }

    #[cfg(windows)]
    fn server(&self, response: protocol::Response) -> JoinHandle<Value> {
        let name: Vec<u16> = self.config.pipe.encode_utf16().chain(Some(0)).collect();
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                1,
                65536,
                65536,
                0,
                std::ptr::null(),
            )
        };
        assert_ne!(
            handle,
            INVALID_HANDLE_VALUE,
            "{}",
            std::io::Error::last_os_error()
        );
        let file = unsafe { File::from_raw_handle(handle.cast()) };
        thread::spawn(move || {
            let mut file = file;
            let connected =
                unsafe { ConnectNamedPipe(file.as_raw_handle().cast(), std::ptr::null_mut()) };
            assert!(
                connected != 0
                    || std::io::Error::last_os_error().raw_os_error()
                        == Some(ERROR_PIPE_CONNECTED as i32)
            );
            let mut line = String::new();
            BufReader::new(&file).read_line(&mut line).unwrap();
            let request = serde_json::from_str(&line).unwrap();
            serde_json::to_writer(&mut file, &response).unwrap();
            file.write_all(b"\n").unwrap();
            unsafe {
                FlushFileBuffers(file.as_raw_handle().cast());
            }
            request
        })
    }

    fn run(&self, args: &[&str], response: Value) -> (String, Value) {
        let cli =
            Cli::try_parse_from(std::iter::once("inertial").chain(args.iter().copied())).unwrap();
        let server = self.server(protocol::Response::success(response));
        let output = execute(&cli, &self.config).unwrap();
        (output, server.join().unwrap())
    }

    fn binary(&self, args: &[&str]) -> std::process::Output {
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_inertial"))
            .args(args)
            .env("INERTIAL_AGENT_PIPE", &self.config.pipe)
            .env("INERTIAL_AGENT_TOKEN_FILE", &self.config.token_file)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(3) {
                child.kill().unwrap();
                child.wait().unwrap();
                panic!("command failed to exit within three seconds: {args:?}");
            }
            thread::sleep(Duration::from_millis(10));
        }
        child.wait_with_output().unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn every_command_uses_the_shared_wire_protocol() {
    let cases: &[(&[&str], Value)] = &[
        (
            &["see"],
            json!({"token":"test-token","cmd":"see","maxChars":6000,"interactive":false}),
        ),
        (
            &["--tab", "a", "see", "--max-chars", "31", "--interactive"],
            json!({"token":"test-token","cmd":"see","maxChars":31,"interactive":true,"tab":"a"}),
        ),
        (
            &["bookmarks"],
            json!({"token":"test-token","cmd":"bookmarks"}),
        ),
        (
            &["history"],
            json!({"token":"test-token","cmd":"history","query":"","limit":50}),
        ),
        (
            &["history", "rust lang", "--limit", "5"],
            json!({"token":"test-token","cmd":"history","query":"rust lang","limit":5}),
        ),
        (
            &["downloads"],
            json!({"token":"test-token","cmd":"downloads"}),
        ),
        (
            &["open", "https://example.test", "--new-window"],
            json!({"token":"test-token","cmd":"open","url":"https://example.test","newWindow":true}),
        ),
        (
            &["click", "7", "--tab", "a"],
            json!({"token":"test-token","cmd":"click","index":7,"tab":"a"}),
        ),
        (
            &["type", "2", "hello world"],
            json!({"token":"test-token","cmd":"type","index":2,"text":"hello world"}),
        ),
        (
            &["key", "Enter"],
            json!({"token":"test-token","cmd":"key","key":"Enter"}),
        ),
        (
            &["scroll", "-400"],
            json!({"token":"test-token","cmd":"scroll","dy":-400}),
        ),
        (
            &["goto", "https://example.test"],
            json!({"token":"test-token","cmd":"goto","url":"https://example.test"}),
        ),
        (
            &["eval", "document.title"],
            json!({"token":"test-token","cmd":"eval","js":"document.title"}),
        ),
        (
            &["wait-for", "#ready", "--timeout-ms", "300"],
            json!({"token":"test-token","cmd":"waitFor","selector":"#ready","timeoutMs":300}),
        ),
        (
            &["cdp", "Page.enable", "{}"],
            json!({"token":"test-token","cmd":"cdp","method":"Page.enable","params":{}}),
        ),
        (
            &["close", "--all-agent"],
            json!({"token":"test-token","cmd":"close","allAgent":true}),
        ),
        (
            &["close", "--tab", "a"],
            json!({"token":"test-token","cmd":"close","allAgent":false,"tab":"a"}),
        ),
    ];
    for (args, expected) in cases {
        let fixture = Fixture::new();
        let (_, request) = fixture.run(args, json!({}));
        assert_eq!(&request, expected, "{args:?}");
    }
}

#[test]
fn compact_tabs_and_json_output() {
    let fixture = Fixture::new();
    let tabs = json!([{"id":"a","workspace":"Home","sleep":"live","title":"Example","url":"https://example.test"}]);
    let (text, request) = fixture.run(&["tabs"], tabs.clone());
    assert_eq!(request, json!({"token":"test-token","cmd":"tabs"}));
    assert_eq!(text, "a  Home  live  Example  https://example.test");
    let (text, _) = fixture.run(&["tabs", "--json"], tabs.clone());
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), tabs);
    let (text, _) = fixture.run(&["open", "about:blank"], json!({"tab":"agent-1"}));
    assert_eq!(text, "agent-1");
}

#[test]
fn library_commands_print_one_line_per_entry() {
    let fixture = Fixture::new();
    let (text, _) = fixture.run(
        &["bookmarks"],
        json!([{"id":"b1","title":"Example","url":"https://example.test","favicon":""}]),
    );
    assert_eq!(text, "Example  https://example.test");
    let (text, _) = fixture.run(
        &["history"],
        json!([{"title":"New\nline","url":"https://a.test","time":2},{"title":"","url":"https://b.test","time":1}]),
    );
    assert_eq!(text, "New line  https://a.test\n  https://b.test");
    let (text, _) = fixture.run(
        &["downloads"],
        json!([{"id":"d1","url":"https://a.test/f.zip","path":"/tmp/f.zip","name":"f.zip","received":3,"total":3,"state":"complete","time":1}]),
    );
    assert_eq!(text, "complete  f.zip  /tmp/f.zip");
    let (text, _) = fixture.run(&["downloads"], json!([]));
    assert_eq!(text, "");
}

#[test]
fn see_prints_readable_text_and_interactive_elements() {
    let fixture = Fixture::new();
    let (text, _) = fixture.run(&["see","--interactive"],json!({"url":"https://example.test","title":"Example","text":"Readable text","elements":[{"index":1,"role":"button","label":"Say \"hello\""}]}));
    assert_eq!(
        text,
        "https://example.test\nExample\n\nReadable text\n[1] button \"Say \\\"hello\\\"\""
    );
}

#[test]
fn screenshot_writes_png_and_prints_path() {
    let fixture = Fixture::new();
    let path = fixture.dir.join("capture.png");
    let (text, request) = fixture.run(
        &["shot", "--tab", "a", "-o", path.to_str().unwrap()],
        json!({"tab":"a","data":"iVBORw0KGgo="}),
    );
    assert_eq!(
        request,
        json!({"token":"test-token","cmd":"shot","tab":"a"})
    );
    assert_eq!(text, path.display().to_string());
    assert_eq!(fs::read(path).unwrap(), b"\x89PNG\r\n\x1a\n");
}

#[test]
fn unauthorized_is_an_error_and_binary_exits_nonzero() {
    let fixture = Fixture::new();
    let cli = Cli::try_parse_from(["inertial", "tabs"]).unwrap();
    let server = fixture.server(protocol::Response::failure("unauthorized"));
    assert_eq!(
        execute(&cli, &fixture.config),
        Err("Agent authentication failed: token rejected".into())
    );
    assert_eq!(server.join().unwrap()["token"], "test-token");
    let server = fixture.server(protocol::Response::failure("unauthorized"));
    let output = fixture.binary(&["tabs"]);
    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim(),
        "Agent authentication failed: token rejected"
    );
    server.join().unwrap();
}

#[test]
fn missing_pipe_and_missing_token_report_not_running() {
    let fixture = Fixture::new();
    let cli = Cli::try_parse_from(["inertial", "tabs"]).unwrap();
    assert_eq!(execute(&cli, &fixture.config), Err(NOT_RUNNING.into()));
    fs::remove_file(&fixture.config.token_file).unwrap();
    assert_eq!(execute(&cli, &fixture.config), Err(NOT_RUNNING.into()));
}

#[test]
fn conflicting_close_options_and_invalid_cdp_are_rejected() {
    assert!(Cli::try_parse_from(["inertial", "close", "--tab", "a", "--all-agent"]).is_err());
    let cli = Cli::try_parse_from(["inertial", "cdp", "Page.enable", "[]"]).unwrap();
    assert_eq!(
        cli.request("token".into()).unwrap_err(),
        "CDP params must be a JSON object"
    );
}

#[test]
fn every_command_fails_fast_for_missing_pipe_or_rejected_token() {
    for &args in COMMANDS {
        for json in [false, true] {
            let fixture = Fixture::new();
            let mut args = args.to_vec();
            if json {
                args.push("--json");
            }
            for missing_token in [false, true] {
                if missing_token {
                    fs::remove_file(&fixture.config.token_file).unwrap();
                }
                let output = fixture.binary(&args);
                assert_eq!(output.status.code(), Some(1), "{args:?}");
                assert!(output.stdout.is_empty());
                assert_eq!(
                    String::from_utf8(output.stderr).unwrap(),
                    format!("{NOT_RUNNING}\n")
                );
            }
            fs::write(&fixture.config.token_file, "wrong-token\n").unwrap();
            let server = fixture.server(protocol::Response::failure("unauthorized"));
            let output = fixture.binary(&args);
            assert_eq!(server.join().unwrap()["token"], "wrong-token");
            assert_eq!(output.status.code(), Some(1), "{args:?}");
            assert!(output.stdout.is_empty());
            assert_eq!(
                String::from_utf8(output.stderr).unwrap(),
                "Agent authentication failed: token rejected\n"
            );
        }
    }
}

#[test]
fn every_command_has_exact_compact_json_output() {
    let fixture = Fixture::new();
    for &args in COMMANDS {
        let mut args = args.to_vec();
        args.push("--json");
        let path = fixture.dir.join("json-shot.png");
        let (response, expected) = if args[0] == "shot" {
            args.extend(["-o", path.to_str().unwrap()]);
            (
                json!({"data":"iVBORw0KGgo="}),
                json!({"path":path}).to_string(),
            )
        } else {
            (
                serde_json::from_str(r#"{"z":"line\nbreak","a":[{"z":2,"a":1}],"null":null}"#)
                    .unwrap(),
                r#"{"a":[{"a":1,"z":2}],"null":null,"z":"line\nbreak"}"#.to_owned(),
            )
        };
        let server = fixture.server(protocol::Response::success(response));
        let output = fixture.binary(&args);
        server.join().unwrap();
        assert!(output.status.success(), "{args:?}");
        assert!(output.stderr.is_empty());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            format!("{expected}\n"),
            "{args:?}"
        );
        if args[0] == "shot" {
            assert_eq!(fs::read(&path).unwrap(), b"\x89PNG\r\n\x1a\n");
        }
    }
}

#[test]
fn server_errors_stay_on_one_line() {
    let fixture = Fixture::new();
    let server = fixture.server(protocol::Response::failure("first line\r\nsecond line"));
    let output = fixture.binary(&["tabs"]);
    server.join().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "first line second line\n"
    );
}
