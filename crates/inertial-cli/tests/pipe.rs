#![cfg(windows)]

use clap::Parser;
use inertial_cli::{execute, protocol, Cli, Config, NOT_RUNNING};
use serde_json::{json, Value};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FlushFileBuffers, PIPE_ACCESS_DUPLEX};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT,
};

static NEXT: AtomicU64 = AtomicU64::new(0);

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
                pipe: format!(r"\\.\pipe\inertial-cli-test-{id}"),
                token_file,
            },
            dir,
        }
    }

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
    assert_eq!(execute(&cli, &fixture.config), Err("unauthorized".into()));
    assert_eq!(server.join().unwrap()["token"], "test-token");
    let server = fixture.server(protocol::Response::failure("unauthorized"));
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_inertial"))
        .arg("tabs")
        .env("INERTIAL_AGENT_PIPE", &fixture.config.pipe)
        .env("INERTIAL_AGENT_TOKEN_FILE", &fixture.config.token_file)
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap().trim(),
        "unauthorized"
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
