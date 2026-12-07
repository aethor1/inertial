use inertial_cli::protocol::{Request, Response};
use std::sync::mpsc::Sender;

const UNAVAILABLE: &str = "agent control is not available on macOS yet";

pub struct Credentials;

impl Credentials {
    // shortcut: agent control is off on macOS, serve a 0600 Unix socket with a getpeereid check in M4
    pub fn new() -> Result<Self, String> {
        Err(UNAVAILABLE.into())
    }

    pub fn remove(self) {}

    pub fn pipe_name(&self) -> &str {
        ""
    }
}

pub struct AgentServer;

pub fn start(
    _credentials: &Credentials,
    _dispatch: impl Fn(Request, Sender<Response>) + Send + Sync + 'static,
) -> Result<AgentServer, String> {
    Err(UNAVAILABLE.into())
}
